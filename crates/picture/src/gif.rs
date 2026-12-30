//! GIF, the only format here whose pictures move.
//!
//! A GIF is a sheet with a size and a palette, and pictures that are laid onto it
//! one after the other, each anywhere on it, with a time to stay. Every pixel is
//! one of up to 256 colours or nothing at all.

use alloc::vec::Vec;
use core::ops::Range;

use weezl::decode::Decoder;
use weezl::{BitOrder, LzwStatus};

use crate::watch::Watch;
use crate::{Picture, PictureError, Size, memory};

/// How far the name of the format goes; the version is behind it.
pub const SIGNATURE: &[u8] = b"GIF8";
/// The signature, the size of the sheet, what is said about its palette, a colour
/// for its ground that nobody uses any more, and the shape of a pixel.
const HEAD_BYTES: usize = 13;
/// How long a picture stays that says less than 20 thousandths of a second. That
/// much is what every program shows such pictures for, and pictures have been
/// drawn to look right with it.
const SHORTEST_MS: u32 = 100;
/// What unpacking takes: for each of 4096 codes what it ends with, how long it is and
/// a byte of the longest run there can be.
const UNPACKING_BYTES: u64 = 32 * 1024;

/// Where in the file a palette is, and how many colours it has.
#[derive(Clone, Copy)]
struct Palette {
    at: usize,
    colors: usize,
}

impl Palette {
    /// The palette that a byte with flags announces, if it does, and what is
    /// behind it.
    fn announced(flags: u8, at: usize) -> (Option<Self>, usize) {
        if flags & 0x80 == 0 {
            return (None, at);
        }
        let colors = 2 << (flags & 7);
        (Some(Self { at, colors }), at + 3 * colors)
    }

    /// The colours. One that is not in the palette is black.
    fn read(self, bytes: &[u8]) -> [u32; 256] {
        let mut palette = [0xFF00_0000; 256];
        let stored = bytes.get(self.at..).unwrap_or_default().as_chunks::<3>().0;
        for (color, &[red, green, blue]) in palette.iter_mut().zip(stored.iter().take(self.colors)) {
            *color = memory::opaque(red, green, blue);
        }
        palette
    }
}

/// What happens to a picture before the next one is laid onto the sheet.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Afterwards {
    #[default]
    Stays,
    /// Where it was the sheet is empty again.
    Goes,
    /// What was there before it comes back; for the first one that is nothing.
    Undone,
}

/// A picture that is laid onto the sheet.
#[derive(Clone, Copy)]
struct Frame {
    left: u32,
    top: u32,
    size: Size,
    palette: Option<Palette>,
    interlaced: bool,
    /// The colour that is none.
    transparent: Option<u8>,
    afterwards: Afterwards,
    /// How long it stays.
    ms: u32,
    /// Where its pixels are: the bits the first of their codes have, and the codes.
    data: usize,
}

/// The way through the file.
#[derive(Clone, Copy)]
struct Walk {
    at: usize,
    /// How often the pictures are shown again after the first time, as far as
    /// the file has said it by now. Nothing means without an end.
    again: Option<u32>,
}

/// The pieces that data comes in here: a length and as many bytes, until a length
/// of zero, at which it stays.
struct Pieces<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Pieces<'a> {
    fn next(&mut self) -> Result<Option<&'a [u8]>, PictureError> {
        let &length = self.bytes.get(self.at).ok_or(PictureError::ENDS)?;
        if length == 0 {
            return Ok(None);
        }
        let from = self.at + 1;
        self.at = from + usize::from(length);
        self.bytes.get(from..self.at).map(Some).ok_or(PictureError::ENDS)
    }

    /// Goes past all of them, and says what comes behind.
    fn skip(mut self) -> Result<usize, PictureError> {
        while self.next()?.is_some() {}
        Ok(self.at + 1)
    }
}

impl Walk {
    /// The next picture, or nothing when the file says that there is no other. Its
    /// pixels are next, and they may or may not be there.
    fn next(&mut self, bytes: &[u8]) -> Result<Option<Frame>, PictureError> {
        let mut transparent = None;
        let mut afterwards = Afterwards::default();
        let mut ms = SHORTEST_MS;
        loop {
            let rest = bytes.get(self.at..).unwrap_or_default();
            match rest {
                // Something that is said about the next picture, or about all.
                [0x21, label, ..] => {
                    let mut pieces = Pieces { bytes, at: self.at + 2 };
                    let first = pieces.next()?;
                    let second = pieces.next()?;
                    self.at = pieces.skip()?;
                    match (label, first, second) {
                        (0xF9, Some(&[flags, low, high, color, ..]), _) => {
                            transparent = (flags & 1 != 0).then_some(color);
                            afterwards = match flags >> 2 & 7 {
                                2 => Afterwards::Goes,
                                // Some programs have taken the 3 of the
                                // description for the third bit.
                                3 | 4 => Afterwards::Undone,
                                _ => Afterwards::Stays,
                            };
                            ms = match u16::from_le_bytes([low, high]) {
                                0 | 1 => SHORTEST_MS,
                                hundredths => 10 * u32::from(hundredths),
                            };
                        }
                        (0xFF, Some(b"NETSCAPE2.0" | b"ANIMEXTS1.0"), Some(&[1, low, high])) => {
                            let times = u16::from_le_bytes([low, high]);
                            self.again = (times != 0).then_some(times.into());
                        }
                        _ => {}
                    }
                }
                [0x2C, l0, l1, t0, t1, w0, w1, h0, h1, flags, ..] => {
                    let number = |low: &u8, high: &u8| u32::from(u16::from_le_bytes([*low, *high]));
                    let (palette, data) = Palette::announced(*flags, self.at + 10);
                    self.at = data;
                    return Ok(Some(Frame {
                        left: number(l0, l1),
                        top: number(t0, t1),
                        size: Size { width: number(w0, w1), height: number(h0, h1) },
                        palette,
                        interlaced: flags & 0x40 != 0,
                        transparent,
                        afterwards,
                        ms,
                        data,
                    }));
                }
                [0x3B, ..] => return Ok(None),
                [] | [0x21] | [0x2C, ..] => return Err(PictureError::ENDS),
                _ => return Err(PictureError::CONTRADICTS),
            }
        }
    }
}

/// What is in front of the pictures, and the first of them.
struct Head {
    size: Size,
    palette: Option<Palette>,
    start: Walk,
}

impl Head {
    fn read(bytes: &[u8]) -> Result<Self, PictureError> {
        let Some(&[_, _, _, _, b'7' | b'9', b'a', w0, w1, h0, h1, flags, _, _]) = bytes.first_chunk::<HEAD_BYTES>() else {
            return Err(if bytes.len() < HEAD_BYTES { PictureError::ENDS } else { PictureError::Unknown });
        };
        let (palette, at) = Palette::announced(flags, HEAD_BYTES);
        let start = Walk { at, again: Some(0) };
        // The sheet is as large as it says, and at least as large as the first
        // picture needs it: there are files that say something else, or nothing.
        let mut size = Size { width: u16::from_le_bytes([w0, w1]).into(), height: u16::from_le_bytes([h0, h1]).into() };
        if let Ok(Some(first)) = { start }.next(bytes) {
            size.width = size.width.max(first.left + first.size.width);
            size.height = size.height.max(first.top + first.size.height);
        }
        size.check()?;
        Ok(Self { size, palette, start })
    }
}

pub fn size(bytes: &[u8]) -> Result<Size, PictureError> {
    Head::read(bytes).map(|head| head.size)
}

pub fn decode(bytes: &[u8], limit: Size, watch: &Watch<'_>) -> Result<Picture, PictureError> {
    Animation::watched(bytes, limit, watch).map(|animation| animation.sheet)
}

/// The pictures of a GIF, one after the other, as they are to be shown.
///
/// Only the one that is shown is in memory, and at most as much again for what
/// comes back when it goes. The file has to be there as long as the animation: it
/// is lent (`&[u8]`) or handed over (`Vec<u8>`).
pub struct Animation<B> {
    bytes: B,
    palette: Option<Palette>,
    start: Walk,
    walk: Walk,
    /// The sheet with all that lies on it.
    sheet: Picture,
    /// The picture that was laid onto it last.
    last: Option<Frame>,
    /// What was under that picture, if it comes back.
    under: Vec<u32>,
    /// How long the picture stays that nobody has fetched yet.
    waiting: Option<u32>,
    /// How many pictures were shown since the last beginning.
    shown: usize,
    /// How often all were shown again.
    rounds: u32,
    /// Nothing comes any more.
    over: bool,
    /// There is another picture behind the first one.
    moves: bool,
}

impl<B: AsRef<[u8]>> Animation<B> {
    /// Opens a GIF. Its first picture has to be whole. A later one that is not
    /// ends the row as if there was nothing behind it, so that what can be
    /// shown is shown.
    pub fn open(bytes: B, limit: Size) -> Result<Self, PictureError> {
        Self::open_while(bytes, limit, &mut || true)
    }

    /// The same, as long as whoever waits for it wants it: see
    /// [`decode_while`](crate::decode_while).
    pub fn open_while(bytes: B, limit: Size, go_on: &mut dyn FnMut() -> bool) -> Result<Self, PictureError> {
        Self::watched(bytes, limit, &Watch::new(go_on))
    }

    fn watched(bytes: B, limit: Size, watch: &Watch<'_>) -> Result<Self, PictureError> {
        if !bytes.as_ref().starts_with(SIGNATURE) {
            return Err(PictureError::Unknown);
        }
        let head = Head::read(bytes.as_ref())?;
        head.size.check_limit(limit)?;
        let sheet = Picture { width: head.size.width, height: head.size.height, pixels: memory::pixels(head.size)? };
        let mut animation = Self {
            bytes,
            palette: head.palette,
            start: head.start,
            walk: head.start,
            sheet,
            last: None,
            under: Vec::new(),
            waiting: None,
            shown: 0,
            rounds: 0,
            over: false,
            moves: false,
        };
        animation.waiting = animation.step(watch)?;
        animation.moves = matches!({ animation.walk }.next(animation.bytes.as_ref()), Ok(Some(_)));
        if animation.waiting.is_none() { Err(PictureError::ENDS) } else { Ok(animation) }
    }

    /// Whether there is more than one picture. Whoever shows one that does not move
    /// needs nothing but that picture ([`Self::into_picture`]), and no memory for
    /// what is under a second one.
    pub fn moves(&self) -> bool {
        self.moves
    }

    /// The picture that was fetched last, or the first one, without the file.
    pub fn into_picture(self) -> Picture {
        self.sheet
    }

    /// The next picture and how many thousandths of a second it stays. Nothing
    /// comes when all were shown as often as the file wants it, and then the last
    /// one stays; a file can also want them without an end. A GIF with a single
    /// picture does not move, whatever it says.
    pub fn next_picture(&mut self) -> Option<(&Picture, u32)> {
        self.next_picture_while(&mut || true)
    }

    /// The same, as long as whoever waits for it wants it: see
    /// [`decode_while`](crate::decode_while). If it was stopped nothing comes any
    /// more, and what is there is half of two pictures.
    pub fn next_picture_while(&mut self, go_on: &mut dyn FnMut() -> bool) -> Option<(&Picture, u32)> {
        let watch = &Watch::new(go_on);
        if self.over {
            return None;
        }
        let ms = match self.waiting.take() {
            Some(ms) => Some(ms),
            None => match self.step(watch) {
                Ok(Some(ms)) => Some(ms),
                Err(PictureError::Stopped) => None,
                Ok(None) | Err(_) => self.start_again(watch),
            },
        };
        self.over = ms.is_none();
        Some((&self.sheet, ms?))
    }

    /// The picture that was fetched last, or the first one.
    pub fn picture(&self) -> &Picture {
        &self.sheet
    }

    /// Begins again with the first picture, as if none was fetched yet.
    pub fn rewind(&mut self) {
        self.rounds = 0;
        self.over = false;
        self.waiting = None;
        self.begin();
    }

    /// The next one that is laid onto the sheet is the first one.
    fn begin(&mut self) {
        self.walk.at = self.start.at;
        self.shown = 0;
        self.last = None;
        self.sheet.pixels.fill(0);
    }

    /// Goes back to the first picture, if they are to be shown again.
    fn start_again(&mut self, watch: &Watch<'_>) -> Option<u32> {
        if self.shown < 2 || self.walk.again.is_some_and(|times| self.rounds >= times) {
            return None;
        }
        // Without an end there is nothing to count.
        self.rounds = self.rounds.saturating_add(1);
        self.begin();
        self.step(watch).ok().flatten()
    }

    /// Lays the next picture onto the sheet and says how long it stays.
    fn step(&mut self, watch: &Watch<'_>) -> Result<Option<u32>, PictureError> {
        let Some(frame) = self.walk.next(self.bytes.as_ref())? else { return Ok(None) };
        // If the file ends in the middle of the pixels, or only the sign is missing
        // that they are over, there is no other picture. For this one it is clear
        // when it is unpacked.
        let bytes = self.bytes.as_ref();
        self.walk.at = Pieces { bytes, at: frame.data + 1 }.skip().unwrap_or(bytes.len());
        if let Some(last) = self.last.take().filter(|last| last.afterwards != Afterwards::Stays) {
            // Nothing was kept of what was under one that only goes.
            let mut under = self.under.iter().copied();
            rows(&mut self.sheet, &last).flatten().for_each(|pixel| *pixel = under.next().unwrap_or_default());
        }
        self.under.clear();
        // Under the first one is nothing, and that need not be kept.
        if frame.afterwards == Afterwards::Undone && self.shown > 0 {
            let count = rows(&mut self.sheet, &frame).map(|row| row.len()).sum();
            self.under.try_reserve_exact(count).map_err(|_| PictureError::NoMemory)?;
            rows(&mut self.sheet, &frame).for_each(|row| self.under.extend_from_slice(row));
        }
        self.last = Some(frame);
        self.lay(&frame, watch)?;
        self.shown += 1;
        Ok(Some(frame.ms))
    }

    /// Unpacks the pixels of a picture onto the sheet.
    fn lay(&mut self, frame: &Frame, watch: &Watch<'_>) -> Result<(), PictureError> {
        let bytes = self.bytes.as_ref();
        let palette = frame.palette.or(self.palette).ok_or(PictureError::NO_PALETTE)?.read(bytes);
        let &bits = bytes.get(frame.data).ok_or(PictureError::ENDS)?;
        if !(1..=8).contains(&bits) {
            return Err(PictureError::CONTRADICTS);
        }
        let mut row = Vec::new();
        row.try_reserve_exact(frame.size.width as usize).map_err(|_| PictureError::NoMemory)?;
        row.resize(frame.size.width as usize, 0);
        let (mut filled, mut number) = (0, 0);
        memory::room(UNPACKING_BYTES)?;
        let mut decoder = Decoder::new(BitOrder::Lsb, bits);
        let mut pieces = Pieces { bytes, at: frame.data + 1 };
        let mut data: &[u8] = &[];
        let mut stuck = false;
        // What is behind the last pixel that is seen is of no interest.
        let count = rows_until_all_is_seen(&self.sheet, frame);
        while number < count {
            let result = decoder.decode_bytes(data, &mut row[filled..]);
            data = &data[result.consumed_in..];
            filled += result.consumed_out;
            stuck &= result.consumed_out == 0;
            if filled == row.len() {
                lay_row(&mut self.sheet, frame, number, &row, &palette);
                (filled, number) = (0, number + 1);
                watch.worked(row.len())?;
                continue;
            }
            match result.status {
                Err(_) => return Err(PictureError::CONTRADICTS),
                Ok(LzwStatus::Done) => return Err(PictureError::ENDS),
                // It may have used up nothing but a code it had taken in before.
                Ok(LzwStatus::Ok) => {}
                Ok(LzwStatus::NoProgress) if !data.is_empty() => {}
                // It says this as well when it has put aside a run that is longer
                // than the rest of the row. So at the end it is asked again before
                // it is believed.
                Ok(LzwStatus::NoProgress) => match pieces.next()? {
                    Some(piece) => data = piece,
                    None if stuck => return Err(PictureError::ENDS),
                    None => stuck = true,
                },
            }
        }
        Ok(())
    }
}

/// Which columns or rows of the sheet a picture lies on. What of it is beyond the
/// edge of the sheet is not there.
fn covered(from: u32, length: u32, most: u32) -> Range<usize> {
    from.min(most) as usize..(from + length).min(most) as usize
}

/// The part of each row of the sheet on which a picture lies.
fn rows<'a>(sheet: &'a mut Picture, frame: &Frame) -> impl Iterator<Item = &'a mut [u32]> {
    let columns = covered(frame.left, frame.size.width, sheet.width);
    let rows = covered(frame.top, frame.size.height, sheet.height);
    let width = sheet.width as usize;
    sheet.pixels[rows.start * width..rows.end * width].chunks_exact_mut(width).map(move |row| &mut row[columns.clone()])
}

/// How many rows of a picture have to be unpacked until all of it lies on the sheet
/// that ever will. In a file of a megabyte there is room for a picture with sides of
/// 65,535 pixels, of which nobody has to see more than a corner.
fn rows_until_all_is_seen(sheet: &Picture, frame: &Frame) -> u32 {
    let rows = covered(frame.top, frame.size.height, sheet.height).len() as u32;
    if covered(frame.left, frame.size.width, sheet.width).is_empty() {
        0
    } else if frame.interlaced && rows > 1 {
        // The odd rows come last, behind all of the even ones.
        frame.size.height.div_ceil(2) + rows / 2
    } else {
        rows
    }
}

/// Lays a row of a picture onto the sheet, the one with that number in the file.
fn lay_row(sheet: &mut Picture, frame: &Frame, number: u32, row: &[u8], palette: &[u32; 256]) {
    let y = frame.top + if frame.interlaced { interlaced(number, frame.size.height) } else { number };
    if y >= sheet.height {
        return;
    }
    let from = y as usize * sheet.width as usize;
    let columns = covered(frame.left, frame.size.width, sheet.width);
    for (pixel, &color) in sheet.pixels[from..][columns].iter_mut().zip(row) {
        if frame.transparent != Some(color) {
            *pixel = palette[usize::from(color)];
        }
    }
}

/// Where a row of an interlaced picture is. Every eighth row comes first, then
/// those in the middle between them, and so on.
fn interlaced(mut number: u32, height: u32) -> u32 {
    for (from, step) in [(0, 8), (4, 8), (2, 4)] {
        let rows = height.saturating_sub(from).div_ceil(step);
        if number < rows {
            return from + number * step;
        }
        number -= rows;
    }
    1 + 2 * number
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_row_is_unpacked_that_nobody_sees() {
        let sheet = Picture { width: 3, height: 9, pixels: Vec::new() };
        for (left, top, height, interlaced) in (0..5 * 12 * 20 * 2).map(|number| (number % 5, number / 5 % 12, number / 60 % 20, number / 1200 == 1)) {
            let frame = Frame {
                left,
                top,
                size: Size { width: 2, height },
                palette: None,
                interlaced,
                transparent: None,
                afterwards: Afterwards::Stays,
                ms: 0,
                data: 0,
            };
            let place = |number| if interlaced { super::interlaced(number, height) } else { number };
            let last = (0..height).filter(|&number| left < sheet.width && top + place(number) < sheet.height).max();
            assert_eq!(rows_until_all_is_seen(&sheet, &frame), last.map_or(0, |last| last + 1), "{left}, {top}, {height}, {interlaced}");
        }
    }
}
