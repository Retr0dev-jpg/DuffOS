//! JPEG.
//!
//! A JPEG consists of segments: a marker of two bytes, a length and the data.
//! Behind the segments that open a scan stands the picture, or one pass of it,
//! packed in bits that belong to no segment. The way through the segments in
//! front of the picture is ours; the picture is worked out by `zune-jpeg`, which
//! gets to see those that have to do with it:
//!
//! * It keeps what else is in front of the picture, as profiles of colours and
//!   descriptions, and puts together again after every segment what was spread
//!   over several. A file of a few megabytes can keep it busy for hours that way.
//! * It says nothing when a file ends too early, and makes the rest grey. Whether
//!   there is an end is looked at here.
//!
//! How a photograph has to be turned stands in front of the picture as well
//! ([`Turn`]).

use alloc::vec::Vec;

use duffos_lang::t;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;
use zune_jpeg::errors::DecodeErrors;

use crate::chain::Chain;
use crate::turn::Turn;
use crate::{Picture, PictureError, Size, memory};

pub const SIGNATURE: &[u8] = &[0xFF, START, 0xFF];

// The markers that mean something here, by their second byte.
const HUFFMAN_TABLES: u8 = 0xC4;
const FIRST_RESTART: u8 = 0xD0;
const LAST_RESTART: u8 = 0xD7;
const START: u8 = 0xD8;
const END: u8 = 0xD9;
const SCAN: u8 = 0xDA;
const DIVISORS: u8 = 0xDB;
const RESTART_INTERVAL: u8 = 0xDD;
const JFIF: u8 = 0xE0;
const EXIF: u8 = 0xE1;
const ADOBE: u8 = 0xEE;
/// A marker for the use of a program while it works, without a length.
const TEMPORARY: u8 = 0x01;

/// The segments in front of the picture, one after the other.
struct Segments<'a> {
    bytes: &'a [u8],
    at: usize,
}

struct Segment<'a> {
    marker: u8,
    data: &'a [u8],
    /// All of it, with the marker and the length.
    whole: &'a [u8],
}

impl<'a> Segments<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 2 }
    }

    /// The next one. What stands between two segments is passed over, as other
    /// programs do it: some cameras leave a few bytes there.
    fn next(&mut self) -> Result<Segment<'a>, PictureError> {
        loop {
            let rest = &self.bytes[self.at..];
            let from = rest.windows(2).position(|two| two[0] == 0xFF && !matches!(two[1], 0 | 0xFF)).ok_or(PictureError::ENDS)?;
            let marker = rest[from + 1];
            if matches!(marker, FIRST_RESTART..=LAST_RESTART | START | TEMPORARY) {
                self.at += from + 2;
                continue;
            }
            if marker == END {
                return Err(PictureError::ENDS);
            }
            let length = rest[from + 2..].first_chunk().ok_or(PictureError::ENDS)?;
            let to = from + 2 + usize::from(u16::from_be_bytes(*length));
            let data = rest.get(from + 4..to);
            let whole = rest.get(from..to).ok_or(PictureError::ENDS)?;
            self.at += to;
            return Ok(Segment { marker, data: data.ok_or(PictureError::CONTRADICTS)?, whole });
        }
    }
}

/// What is in front of a picture that can be read here.
struct Head {
    /// As it is stored.
    size: Size,
    turn: Turn,
    /// The picture comes in passes, each of which makes it clearer.
    progressive: bool,
    /// How many samples each colour has across and down where the coarsest one has
    /// a single one.
    colors: Vec<(u64, u64)>,
}

impl Head {
    fn read(bytes: &[u8]) -> Result<Self, PictureError> {
        let mut segments = Segments::new(bytes);
        let mut turn = None;
        loop {
            let Segment { marker, data, .. } = segments.next()?;
            match marker {
                EXIF if turn.is_none() => turn = data.strip_prefix(b"Exif\0\0").map(Turn::from_exif),
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                    return Self::from_frame(marker, data, turn.unwrap_or_default());
                }
                // A scan of nothing.
                SCAN => return Err(PictureError::CONTRADICTS),
                _ => {}
            }
        }
    }

    fn from_frame(marker: u8, data: &[u8], turn: Turn) -> Result<Self, PictureError> {
        let (&[bits, h0, h1, w0, w1, count], colors) = data.split_first_chunk().ok_or(PictureError::CONTRADICTS)?;
        match marker {
            0xC0..=0xC3 => {}
            0xC5..=0xC7 => return Err(PictureError::NotSupported(t!("a JPEG with several sizes in one"))),
            _ => return Err(PictureError::NotSupported(t!("a JPEG with arithmetic coding"))),
        }
        if bits != 8 {
            return Err(PictureError::NotSupported(t!("a JPEG with more than 8 bits for a colour")));
        }
        if colors.len() != 3 * usize::from(count) || !(1..=4).contains(&count) {
            return Err(PictureError::CONTRADICTS);
        }
        if count == 2 {
            return Err(PictureError::NotSupported(t!("a JPEG with two colours")));
        }
        let grid = |&[_, grid, _]: &[u8; 3]| (u64::from(grid >> 4), u64::from(grid & 15));
        let colors: Vec<(u64, u64)> = colors.as_chunks().0.iter().map(grid).collect();
        if colors.iter().any(|(across, down)| !(1..=4).contains(across) || !(1..=4).contains(down)) {
            return Err(PictureError::CONTRADICTS);
        }
        // Allowed, and hardly ever seen: a colour with two samples where another
        // one has three.
        if colors.iter().any(|&(across, down)| across == 3 || down == 3) {
            return Err(PictureError::NotSupported(t!("a JPEG with three samples side by side")));
        }
        let size = Size { width: u16::from_be_bytes([w0, w1]).into(), height: u16::from_be_bytes([h0, h1]).into() };
        if size.height == 0 {
            return Err(PictureError::NotSupported(t!("a JPEG that says its height at the end")));
        }
        size.check()?;
        Ok(Self { size, turn, progressive: marker == 0xC2, colors })
    }

    /// What the decoder needs beside the picture. While a picture comes in several
    /// scans, all that was read of it is in memory.
    fn work_bytes(&self, several_scans: bool) -> u64 {
        let most = |of: fn(&(u64, u64)) -> u64| self.colors.iter().map(of).max().unwrap_or(1);
        let (across, down) = (most(|color| color.0), most(|color| color.1));
        let units = u64::from(self.size.width).div_ceil(8 * across) * u64::from(self.size.height).div_ceil(8 * down);
        let samples: u64 = self.colors.iter().map(|(across, down)| 64 * across * down * units).sum();
        let bytes = match (self.progressive, several_scans) {
            (true, _) => 2 * samples,
            (false, true) => 4 * samples,
            (false, false) => 0,
        };
        // Some rows of each colour in full, before and after they are stretched.
        64 * 1024 + 1024 * u64::from(self.size.width) + bytes
    }
}

pub fn size(bytes: &[u8]) -> Result<Size, PictureError> {
    Head::read(bytes).map(|head| head.turn.size(head.size))
}

/// The segments in front of the picture that have to do with it, and all that
/// comes behind them. The number is that of the colours in the first scan.
fn parts(bytes: &[u8]) -> Result<(Vec<u8>, &[u8], usize), PictureError> {
    let mut shown = Vec::new();
    let mut segments = Segments::new(bytes);
    let mut add = |bytes: &[u8]| {
        shown.try_reserve(bytes.len()).map_err(|_| PictureError::NoMemory)?;
        shown.extend_from_slice(bytes);
        Ok(())
    };
    add(&bytes[..2])?;
    let colors = loop {
        let segment = segments.next()?;
        let needed = match segment.marker {
            0xC0..=0xC3 | HUFFMAN_TABLES | DIVISORS | RESTART_INTERVAL | SCAN => true,
            // Which colours the three or four are. The second name is that of
            // the pictures in a film, which leave out tables everybody knows.
            JFIF => segment.data.starts_with(b"JFIF\0") || segment.data.starts_with(b"AVI1\0"),
            ADOBE => segment.data.starts_with(b"Adobe"),
            _ => false,
        };
        if needed {
            add(segment.whole)?;
        }
        if segment.marker == SCAN {
            break segment.data.first().copied().unwrap_or_default();
        }
    };
    Ok((shown, &bytes[segments.at..], usize::from(colors)))
}

/// Whether what stands behind the first scan goes on to the marker that ends a
/// JPEG. Within the packed bits a byte of ones has a zero behind it, so that it
/// is no marker.
fn goes_to_the_end(mut data: &[u8]) -> bool {
    loop {
        let Some(at) = data.iter().position(|&byte| byte == 0xFF) else { return false };
        data = &data[at + 1..];
        let skipped = match data.first().copied() {
            None => return false,
            Some(END) => return true,
            Some(0xFF) => 0,
            Some(0 | FIRST_RESTART..=LAST_RESTART | TEMPORARY) => 1,
            Some(_) => match data[1..].first_chunk() {
                Some(length) => 1 + usize::from(u16::from_be_bytes(*length)),
                None => return false,
            },
        };
        let Some(rest) = data.get(skipped..) else { return false };
        data = rest;
    }
}

fn reason(error: DecodeErrors) -> PictureError {
    match error {
        DecodeErrors::Unsupported(_) => PictureError::NotSupported(t!("a JPEG without loss")),
        error if error.is_recoverable_eof() => PictureError::ENDS,
        _ => PictureError::CONTRADICTS,
    }
}

pub fn decode(bytes: &[u8], limit: Size) -> Result<Picture, PictureError> {
    let head = Head::read(bytes)?;
    head.turn.size(head.size).check_limit(limit)?;
    let (shown, data, colors) = parts(bytes)?;
    let whole = goes_to_the_end(data);
    let mut pixels = memory::pixels(head.size)?;
    let work = head.work_bytes(colors < head.colors.len());
    memory::room(if whole { work } else { 2 * work })?;

    let options = DecoderOptions::default()
        .set_max_width(head.size.width as usize)
        .set_max_height(head.size.height as usize)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(Chain::new([&shown, data, &[]]), options);
    decoder.decode_headers().map_err(reason)?;
    // Without the marker at the end the decoder is told that more may come, and
    // then says so when it wants more. With it, it is not: it would keep a copy
    // of all it has read, to go on from there.
    decoder.set_incremental_mode(!whole);
    // Of three colours that are red, green and blue already it makes nothing else.
    if decoder.input_colorspace() == Some(ColorSpace::RGB) {
        decoder.set_options(options.jpeg_set_out_colorspace(ColorSpace::RGB));
        let from = pixels.len();
        decoder.decode_into(&mut memory::as_bytes(&mut pixels)[from..]).map_err(reason)?;
        drop(decoder);
        memory::settle::<3>(&mut pixels, |[red, green, blue]| memory::opaque(red, green, blue));
    } else {
        decoder.decode_into(memory::as_bytes(&mut pixels)).map_err(reason)?;
        drop(decoder);
        memory::settle::<4>(&mut pixels, |[red, green, blue, _]| memory::opaque(red, green, blue));
    }
    head.turn.apply(Picture { width: head.size.width, height: head.size.height, pixels })
}
