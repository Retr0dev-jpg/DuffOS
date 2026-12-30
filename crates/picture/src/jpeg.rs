//! JPEG.
//!
//! A JPEG consists of segments: a marker of two bytes, a length and the data.
//! Behind the segments that open a scan stands the picture, or one pass of it,
//! packed in bits that belong to no segment. The way through the segments is ours,
//! in front of the picture and between its passes; the picture is worked out by
//! `zune-jpeg`, which gets to see those that have to do with it:
//!
//! * It keeps what else is in the file, as profiles of colours and descriptions,
//!   and puts together again after every segment in front of the picture what was
//!   spread over several. A file of a few megabytes can keep it busy for hours that
//!   way, and one of any size takes its size in memory.
//! * It says nothing when a file ends too early, and makes the rest grey. Whether
//!   there is an end is looked at here, before any memory is asked for.
//!
//! How a photograph has to be turned stands in front of the picture as well
//! ([`Turn`]).

use alloc::vec::Vec;
use core::ops::Range;

use duffos_lang::t;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, JpegScale};

use crate::chain::Chain;
use crate::turn::Turn;
use crate::watch::Watch;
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

/// The length of a segment with nothing in it.
const NOTHING: &[u8] = &[0, 2];
/// In how many stretches the decoder can get to see a file. A picture is made of a
/// few hundred at the very most: there are no more than a hundred passes, and three
/// kinds of segments to put in front of one.
const MOST_STRETCHES: usize = 1000;

/// The segments in front of the picture, one after the other.
struct Segments<'a> {
    bytes: &'a [u8],
    at: usize,
}

struct Segment<'a> {
    marker: u8,
    data: &'a [u8],
    /// Where all of it is, with the marker and the length.
    place: Range<usize>,
}

impl Segment<'_> {
    /// Whether the picture cannot be worked out without it.
    fn is_needed(&self) -> bool {
        match self.marker {
            0xC0..=0xC2 | HUFFMAN_TABLES | DIVISORS | RESTART_INTERVAL | SCAN => true,
            // Which colours the three or four are.
            JFIF => self.data.starts_with(b"JFIF\0"),
            ADOBE => self.data.starts_with(b"Adobe"),
            _ => false,
        }
    }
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
            let segment = segment_at(self.bytes, self.at + from)?;
            self.at = segment.place.end;
            return Ok(segment);
        }
    }
}

/// The segment whose marker is at `at`.
fn segment_at(bytes: &[u8], at: usize) -> Result<Segment<'_>, PictureError> {
    let &[_, marker, l0, l1] = bytes.get(at..).and_then(<[u8]>::first_chunk).ok_or(PictureError::ENDS)?;
    // The length counts its own two bytes.
    let length = usize::from(u16::from_be_bytes([l0, l1]));
    let data = at + 4..at + 2 + length;
    if data.is_empty() && length != 2 {
        return Err(PictureError::CONTRADICTS);
    }
    let place = at..data.end;
    Ok(Segment { marker, data: bytes.get(data).ok_or(PictureError::ENDS)?, place })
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
            0xC0..=0xC2 => {}
            0xC3 => return Err(PictureError::NotSupported(t!("a JPEG without loss"))),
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

    /// How many samples a colour has at the most, across and down.
    fn finest(&self) -> (u64, u64) {
        let most = |of: fn(&(u64, u64)) -> u64| self.colors.iter().map(of).max().unwrap_or(1);
        (most(|color| color.0), most(|color| color.1))
    }

    /// What is wrong if the decoder gives up. It reads every picture whose colours
    /// have either all the samples there are or a single one, which is what cameras
    /// and programs write. Of the other grids, such as one colour that is finer
    /// across and another one that is finer down, it refuses many, and then nobody
    /// should be told that the file is damaged.
    fn refusal(&self) -> PictureError {
        let finest = self.finest();
        if self.colors.contains(&finest) && self.colors.iter().all(|&color| color == finest || color == (1, 1)) {
            PictureError::CONTRADICTS
        } else {
            PictureError::NotSupported(t!("a JPEG with an unusual grid"))
        }
    }

    /// What the decoder needs beside the picture with its sides divided by `by`. While a
    /// picture comes in several scans, all that was read of it is in memory.
    fn work_bytes(&self, by: u32, several_scans: bool) -> u64 {
        let (across, down) = self.finest();
        let units = u64::from(self.size.width).div_ceil(8 * across) * u64::from(self.size.height).div_ceil(8 * down);
        let samples: u64 = self.colors.iter().map(|(across, down)| 64 * across * down * units).sum();
        let bytes = match (self.progressive, several_scans) {
            (true, _) => 2 * samples,
            (false, true) => 4 * samples,
            (false, false) => 0,
        };
        // A smaller picture is made colour by colour, with two bytes for a sample. Of each square
        // of 8 by 8 there is a smaller one then, but not one that has to be stretched if another
        // does not.
        let smaller = |&(own_across, own_down): &(u64, u64)| {
            let side = (8 / u64::from(by) * (across / own_across).min(down / own_down)).min(8);
            2 * own_across * own_down * side * side * units
        };
        let smaller: u64 = if by > 1 { self.colors.iter().map(smaller).sum() } else { 0 };
        // One that lies on its side is there twice in the end, when all this is given back.
        let turned = if self.turn.is_to_the_side() { 4 * self.size.divided(by).pixels() } else { 0 };
        // Some rows of each colour, before and after they are stretched. The most
        // that any of the grids wants was measured: 552 bytes for a column.
        64 * 1024 + 640 * u64::from(self.size.width) + (bytes + smaller).max(turned)
    }

    /// The memory for the picture with its sides divided by `by`, if there is as much and what the
    /// decoder needs besides.
    fn pixels(&self, by: u32, several_scans: bool) -> Result<Vec<u32>, PictureError> {
        memory::pixels_beside(self.size.divided(by), self.work_bytes(by, several_scans))
    }
}

pub fn size(bytes: &[u8]) -> Result<Size, PictureError> {
    Head::read(bytes).map(|head| head.turn.size(head.size))
}

/// The stretches of a file the decoder gets to see. They stay where they are: a
/// photograph can be as large as its file.
struct Stretches<'a> {
    bytes: &'a [u8],
    all: Vec<&'a [u8]>,
    /// Where in the file the last one ends; nothing if it is not from the file.
    end: Option<usize>,
}

impl<'a> Stretches<'a> {
    fn push(&mut self, stretch: &'a [u8]) -> Result<(), PictureError> {
        if self.all.len() == MOST_STRETCHES {
            return Err(PictureError::CONTRADICTS);
        }
        self.all.try_reserve(1).map_err(|_| PictureError::NoMemory)?;
        self.all.push(stretch);
        Ok(())
    }

    /// Adds a piece of the file. One that begins where the last one ends makes it
    /// longer.
    fn add(&mut self, place: Range<usize>) -> Result<(), PictureError> {
        let end = self.end.replace(place.end);
        match self.all.last_mut() {
            Some(last) if end == Some(place.start) => {
                *last = &self.bytes[place.start - last.len()..place.end];
                Ok(())
            }
            _ => self.push(&self.bytes[place]),
        }
    }

    /// Makes a segment with nothing in it of the marker at the end.
    fn add_nothing(&mut self) -> Result<(), PictureError> {
        self.end = None;
        self.push(NOTHING)
    }
}

/// What the picture is made of, up to and with the marker that ends a JPEG. The
/// number is that of the colours in the first scan.
fn stretches(bytes: &[u8]) -> Result<(Vec<&[u8]>, usize), PictureError> {
    let mut shown = Stretches { bytes, all: Vec::new(), end: None };
    let mut segments = Segments::new(bytes);
    shown.add(0..segments.at)?;
    let colors = loop {
        let segment = segments.next()?;
        if segment.is_needed() {
            shown.add(segment.place)?;
        }
        if segment.marker == SCAN {
            break segment.data.first().copied().unwrap_or_default();
        }
    };

    // Now the packed bits and what is between two scans. Within the bits a byte of
    // ones has a zero behind it, so that it is no marker. A file without the marker
    // of the end was cut off, and nobody can say how much of the picture is missing.
    let (mut from, mut at) = (segments.at, segments.at);
    loop {
        at += bytes.get(at..).unwrap_or_default().iter().position(|&byte| byte == 0xFF).ok_or(PictureError::ENDS)?;
        match bytes.get(at + 1).copied() {
            Some(END) => {
                shown.add(from..at + 2)?;
                return Ok((shown.all, colors.into()));
            }
            None | Some(0xFF) => at += 1,
            Some(0 | FIRST_RESTART..=LAST_RESTART | TEMPORARY) => at += 2,
            Some(_) => {
                let segment = segment_at(bytes, at)?;
                at = segment.place.end;
                if !segment.is_needed() {
                    // The bits in front of it end there, so its marker stays. Of
                    // several in a row that of the first one is enough.
                    if segment.place.start > from {
                        shown.add(from..segment.place.start + 2)?;
                        shown.add_nothing()?;
                    }
                    from = at;
                }
            }
        }
    }
}

/// Reads a picture. If there is not enough room for it, or not enough memory, its sides are divided
/// by 2, 4 and so on, but not by more than `most`. Says by how much they are.
pub fn decode(bytes: &[u8], limit: Size, most: u32, watch: &Watch<'_>) -> Result<(Picture, u32), PictureError> {
    let head = Head::read(bytes)?;
    let whole = head.turn.size(head.size);
    let check = |by| whole.divided(by).check_limit(limit).map_err(|_| PictureError::TooLarge(whole));
    check(most)?;
    let (shown, colors) = stretches(bytes)?;
    let mut by = 1;
    let mut pixels = loop {
        match check(by).and_then(|()| head.pixels(by, colors < head.colors.len())) {
            Err(_) if by < most => by *= 2,
            pixels => break pixels?,
        }
    };

    let options = DecoderOptions::default()
        .set_max_width(head.size.width as usize)
        .set_max_height(head.size.height as usize)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(Chain::new(&shown, watch), options);
    // SAFETY: the decoder does not leave this function, and starts no thread.
    decoder.set_cancel(unsafe { watch.lend() });
    let refused = |_| watch.or(head.refusal());
    decoder.decode_headers().map_err(refused)?;
    // Of three colours that are red, green and blue already it makes nothing else.
    let is_rgb = decoder.input_colorspace() == Some(ColorSpace::RGB);
    if is_rgb {
        decoder.set_options(options.jpeg_set_out_colorspace(ColorSpace::RGB));
    }
    let mut read = |out: &mut [u8]| match by {
        1 => decoder.decode_into(out),
        2 => decoder.decode_scaled_into(JpegScale::Half, out),
        4 => decoder.decode_scaled_into(JpegScale::Quarter, out),
        _ => decoder.decode_scaled_into(JpegScale::Eighth, out),
    };
    if is_rgb {
        let from = pixels.len();
        read(&mut memory::as_bytes(&mut pixels)[from..]).map_err(refused)?;
        memory::settle::<3>(&mut pixels, |[red, green, blue]| memory::opaque(red, green, blue));
    } else {
        read(memory::as_bytes(&mut pixels)).map_err(refused)?;
        memory::settle::<4>(&mut pixels, |[red, green, blue, _]| memory::opaque(red, green, blue));
    }
    drop(decoder);
    let Size { width, height } = head.size.divided(by);
    Ok((head.turn.apply(Picture { width, height, pixels })?, by))
}
