//! PNG.
//!
//! A PNG consists of chunks: a length, a name of four letters, the data and a
//! checksum. The way through them is ours; what is packed in them is unpacked by
//! `zune-png`, which gets to see the four kinds a picture is made of:
//!
//! * It does not look at the checksums. Here a picture with a wrong one is
//!   damaged: a wrong bit would otherwise be anything from one pixel to all that
//!   come behind it.
//! * It keeps what else is in the file, as profiles of colours and texts of any
//!   length, and unpacks some of it. A few hundred bytes there can become a
//!   gigabyte.
//! * The pictures of an animation are something else for it than the picture that
//!   is shown where no animation is; that one is read here.

use alloc::vec::Vec;

use duffos_fs::crc::Crc32;
use duffos_lang::t;
use zune_core::options::DecoderOptions;
use zune_png::PngDecoder;

use crate::chain::Chain;
use crate::watch::Watch;
use crate::{Picture, PictureError, Size, memory};

pub const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1A\n";
/// The head of the picture is always the first chunk and always as long.
const HEAD_BYTES: usize = 13;
/// How a PNG ends, for the decoder.
const END: &[u8] = b"\0\0\0\0IEND\xAE\x42\x60\x82";

/// What the pixels are, by the numbers PNG has for that.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Grey,
    Colour,
    Palette,
    GreyAlpha,
    ColourAlpha,
}

struct Head {
    size: Size,
    bits: u8,
    kind: Kind,
    interlaced: bool,
}

/// One chunk.
struct Chunk<'a> {
    name: [u8; 4],
    data: &'a [u8],
    /// The checksum behind it.
    crc: u32,
}

impl Chunk<'_> {
    /// Whether what is in it is what was written.
    fn check(&self) -> Result<(), PictureError> {
        let mut crc = Crc32::new();
        crc.add(&self.name);
        crc.add(self.data);
        if crc.value() == self.crc { Ok(()) } else { Err(PictureError::Damaged(t!("a checksum is wrong"))) }
    }
}

/// The chunk at `at`, and where the next one is.
fn chunk_at(bytes: &[u8], at: usize) -> Result<(Chunk<'_>, usize), PictureError> {
    let rest = bytes.get(at..).ok_or(PictureError::ENDS)?;
    let (length, rest) = rest.split_first_chunk().ok_or(PictureError::ENDS)?;
    let (name, rest) = rest.split_first_chunk().ok_or(PictureError::ENDS)?;
    let length = u32::from_be_bytes(*length) as usize;
    let data = rest.get(..length).ok_or(PictureError::ENDS)?;
    let crc = rest[length..].first_chunk().ok_or(PictureError::ENDS)?;
    Ok((Chunk { name: *name, data, crc: u32::from_be_bytes(*crc) }, at + 12 + length))
}

impl Head {
    fn read(bytes: &[u8]) -> Result<Self, PictureError> {
        let (chunk, _) = chunk_at(bytes, SIGNATURE.len())?;
        if chunk.name != *b"IHDR" || chunk.data.len() != HEAD_BYTES {
            return Err(PictureError::CONTRADICTS);
        }
        chunk.check()?;
        let &[w0, w1, w2, w3, h0, h1, h2, h3, bits, kind, packing, filter, interlaced] = chunk.data else {
            return Err(PictureError::CONTRADICTS);
        };
        // Each kind has its own numbers of bits; with others the decoder would
        // be asked for something nobody has thought of.
        let kind = match (kind, bits) {
            (0, 1 | 2 | 4 | 8 | 16) => Kind::Grey,
            (2, 8 | 16) => Kind::Colour,
            (3, 1 | 2 | 4 | 8) => Kind::Palette,
            (4, 8 | 16) => Kind::GreyAlpha,
            (6, 8 | 16) => Kind::ColourAlpha,
            _ => return Err(PictureError::CONTRADICTS),
        };
        if packing != 0 || filter != 0 || interlaced > 1 {
            return Err(PictureError::NotSupported(t!("a PNG of a later kind")));
        }
        let size = Size { width: u32::from_be_bytes([w0, w1, w2, w3]), height: u32::from_be_bytes([h0, h1, h2, h3]) };
        size.check()?;
        Ok(Self { size, bits, kind, interlaced: interlaced == 1 })
    }

    /// Which pixel is written last. An interlaced picture comes in seven rounds,
    /// each of which has a part of its rows and columns.
    fn last_pixel(&self) -> usize {
        // Where a round begins, and how far apart its pixels are: x, y.
        const ROUNDS: [((u32, u32), (u32, u32)); 7] = [
            ((0, 0), (8, 8)),
            ((4, 0), (8, 8)),
            ((0, 4), (4, 8)),
            ((2, 0), (4, 4)),
            ((0, 2), (2, 4)),
            ((1, 0), (2, 2)),
            ((0, 1), (1, 2)),
        ];
        let Size { width, height } = self.size;
        let last = |from: u32, step: u32, count: u32| from + (count - 1 - from) / step * step;
        let (x, y) = if self.interlaced {
            let round = ROUNDS.iter().rev().find(|((x, y), _)| *x < width && *y < height);
            let ((left, top), (across, down)) = round.copied().unwrap_or(ROUNDS[0]);
            (last(left, across, width), last(top, down, height))
        } else {
            (width - 1, height - 1)
        };
        y as usize * width as usize + x as usize
    }

    /// What the decoder needs beside the picture: rows, the last 64 KiB that were
    /// unpacked and the next ones that are to be.
    fn work_bytes(&self) -> u64 {
        256 * 1024 + 5 * 8 * u64::from(self.size.width)
    }
}

pub fn size(bytes: &[u8]) -> Result<Size, PictureError> {
    Head::read(bytes).map(|head| head.size)
}

/// Adds a chunk to what the decoder gets to see. It takes our word for the
/// checksum.
fn add_chunk(to: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    to.extend_from_slice(&(data.len() as u32).to_be_bytes());
    to.extend_from_slice(name);
    to.extend_from_slice(data);
    to.extend_from_slice(&[0; 4]);
}

/// What the decoder gets to see: the head with the palette, and the chunks with
/// the pixels, which follow each other without anything between them. And whether
/// the file goes on behind them.
fn parts<'a>(bytes: &'a [u8], head: &Head) -> Result<(Vec<u8>, &'a [u8], bool), PictureError> {
    let (first, mut at) = chunk_at(bytes, SIGNATURE.len())?;
    let (mut palette, mut transparent) = (None, None);
    let from = loop {
        let (chunk, next) = chunk_at(bytes, at)?;
        match &chunk.name {
            b"IDAT" => break at,
            b"PLTE" if head.kind == Kind::Palette && palette.is_none() => {
                chunk.check()?;
                if chunk.data.is_empty() || !chunk.data.len().is_multiple_of(3) || chunk.data.len() > 3 * 256 {
                    return Err(PictureError::CONTRADICTS);
                }
                palette = Some(chunk.data);
            }
            // The one colour that is transparent, or how much each colour of the
            // palette is.
            b"tRNS" if transparent.is_none() => {
                chunk.check()?;
                transparent = match head.kind {
                    Kind::Grey => chunk.data.get(..2),
                    Kind::Colour => chunk.data.get(..6),
                    Kind::Palette => chunk.data.get(..chunk.data.len().min(256)),
                    Kind::GreyAlpha | Kind::ColourAlpha => None,
                };
            }
            // There is no picture in it.
            b"IEND" => return Err(PictureError::ENDS),
            b"PLTE" | b"tRNS" => {}
            // A capital letter in front says that the picture cannot be read by
            // whoever does not know the chunk.
            name if name[0].is_ascii_uppercase() => {
                return Err(PictureError::NotSupported(t!("a PNG of a later kind")));
            }
            _ => {}
        }
        at = next;
    };
    // The first chunk that is none of them, or the end of the file, ends the
    // pixels, and nothing behind them is looked at. Whether they are all there
    // is seen when they are unpacked.
    while bytes[at..].get(4..8) == Some(b"IDAT") {
        let (chunk, next) = chunk_at(bytes, at)?;
        chunk.check()?;
        at = next;
    }

    let mut shown = Vec::from(SIGNATURE);
    add_chunk(&mut shown, b"IHDR", first.data);
    match palette {
        Some(palette) => add_chunk(&mut shown, b"PLTE", palette),
        None if head.kind == Kind::Palette => return Err(PictureError::NO_PALETTE),
        None => {}
    }
    if let Some(transparent) = transparent {
        add_chunk(&mut shown, b"tRNS", transparent);
    }
    Ok((shown, &bytes[from..at], chunk_at(bytes, at).is_ok()))
}

pub fn decode(bytes: &[u8], limit: Size, watch: &Watch<'_>) -> Result<Picture, PictureError> {
    let head = Head::read(bytes)?;
    head.size.check_limit(limit)?;
    let (shown, data, goes_on) = parts(bytes, &head)?;
    let shown = [&shown, data, END];
    let mut pixels = memory::pixels(head.size)?;
    memory::room(head.work_bytes())?;

    let grey = matches!(head.kind, Kind::Grey | Kind::GreyAlpha);
    let sample_bytes = if grey { 2 } else { 4 };
    let decode = |pixels: &mut [u32], mark: u8| {
        let out = memory::as_bytes(pixels);
        let from = out.len() - sample_bytes * (out.len() / 4);
        let out = &mut out[from..];
        let last = sample_bytes * head.last_pixel()..sample_bytes * (head.last_pixel() + 1);
        out[last.clone()].fill(mark);
        let options = DecoderOptions::default()
            .set_max_width(head.size.width as usize)
            .set_max_height(head.size.height as usize)
            .png_set_add_alpha_channel(true)
            .png_set_strip_to_8bit(head.bits == 16);
        PngDecoder::new_with_options(Chain::new(&shown, watch), options)
            .decode_into(out)
            .map_err(|_| watch.or(if goes_on { PictureError::CONTRADICTS } else { PictureError::ENDS }))?;
        Ok(out[last].iter().any(|&byte| byte != mark))
    };
    // The decoder says nothing when there are fewer rows in the file than there
    // should be, and leaves the memory of the others as it was. So the pixel that
    // is written last is marked. A picture can have a pixel like the mark; it is
    // read once more with another one, and then it is clear.
    if !decode(&mut pixels, 0x5A)? && !decode(&mut pixels, 0xA5)? {
        return Err(PictureError::ENDS);
    }

    if grey {
        memory::settle::<2>(&mut pixels, |[grey, alpha]| u32::from_be_bytes([alpha, grey, grey, grey]));
    } else {
        memory::settle::<4>(&mut pixels, |[red, green, blue, alpha]| u32::from_be_bytes([alpha, red, green, blue]));
    }
    Ok(Picture { width: head.size.width, height: head.size.height, pixels })
}
