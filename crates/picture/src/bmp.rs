//! BMP.
//!
//! The pixels stand in the file nearly as they stand in memory, the lowest row
//! first. What makes it long are thirty years of heads: each version of Windows
//! and OS/2 had one of its own.

use duffos_lang::t;

use crate::watch::Watch;
use crate::{Picture, PictureError, Size, memory};

pub const SIGNATURE: &[u8] = b"BM";
/// The head of the file, in front of that of the picture. All places in this
/// module are counted from its beginning.
const FILE_HEAD_BYTES: usize = 14;
/// The head of the first version, whose sizes have 16 bits and whose palette has
/// three bytes for a colour.
const OLDEST_HEAD_BYTES: usize = 12;
/// The head everybody writes.
const USUAL_HEAD_BYTES: usize = 40;
/// The one of OS/2 2.0, for which two of the ways of packing mean something else.
const OS2_HEAD_BYTES: usize = 64;

const BLACK: u32 = 0xFF00_0000;

enum Packing {
    /// Not at all: every row, filled up to four bytes.
    None,
    /// Runs of pixels of one colour, and runs of different ones.
    Runs,
}

struct Head {
    size: Size,
    /// The rows go from the top to the bottom.
    downwards: bool,
    bits: u16,
    packing: Packing,
    /// Which bits of a pixel are red, green, blue and what covers the ground.
    masks: [u32; 4],
    /// Where the palette is, and how many bytes a colour has there.
    palette: usize,
    color_bytes: usize,
    colors: usize,
    /// Where the pixels are.
    data: usize,
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, PictureError> {
    bytes.get(at..).and_then(<[u8]>::first_chunk).map(|two| u16::from_le_bytes(*two)).ok_or(PictureError::ENDS)
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, PictureError> {
    bytes.get(at..).and_then(<[u8]>::first_chunk).map(|four| u32::from_le_bytes(*four)).ok_or(PictureError::ENDS)
}

impl Head {
    fn read(bytes: &[u8]) -> Result<Self, PictureError> {
        let data = u32_at(bytes, 10)? as usize;
        let head_bytes = u32_at(bytes, FILE_HEAD_BYTES)? as usize;
        // Two letters are not much of a signature: a text can begin with them. The
        // length of the head settles it.
        if !matches!(head_bytes, OLDEST_HEAD_BYTES | 16 | USUAL_HEAD_BYTES | 52 | 56 | OS2_HEAD_BYTES | 108 | 124) {
            return Err(PictureError::Unknown);
        }
        let mut end = FILE_HEAD_BYTES + head_bytes;
        if bytes.len() < end {
            return Err(PictureError::ENDS);
        }

        let oldest = head_bytes == OLDEST_HEAD_BYTES;
        let (width, height, downwards, bits) = if oldest {
            (u16_at(bytes, 18)?.into(), u16_at(bytes, 20)?.into(), false, u16_at(bytes, 24)?)
        } else {
            let height = u32_at(bytes, 22)?.cast_signed();
            (u32_at(bytes, 18)?, height.unsigned_abs(), height < 0, u16_at(bytes, 28)?)
        };
        let size = Size { width, height };
        // The width has a sign as well, and no use for it.
        if width > i32::MAX as u32 {
            return Err(PictureError::CONTRADICTS);
        }
        size.check()?;

        let has = |field_end: usize| head_bytes >= field_end - FILE_HEAD_BYTES;
        let packing = if has(34) { u32_at(bytes, 30)? } else { 0 };
        let colors = if has(50) { u32_at(bytes, 46)? as usize } else { 0 };
        let mut masks = match bits {
            16 => [0x7C00, 0x03E0, 0x001F, 0],
            _ => [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0],
        };
        let packing = match (packing, bits) {
            (3 | 4, _) if head_bytes == OS2_HEAD_BYTES => {
                return Err(PictureError::NotSupported(t!("a BMP that is packed as OS/2 did it")));
            }
            (0, 1 | 2 | 4 | 8 | 16 | 24 | 32) => Packing::None,
            (1, 8) | (2, 4) => Packing::Runs,
            (3 | 6, 16 | 32) => {
                // The masks are in the later heads, and behind the usual one.
                let count = if packing == 6 || has(70) { 4 } else { 3 };
                for (index, mask) in masks.iter_mut().take(count).enumerate() {
                    *mask = u32_at(bytes, 54 + 4 * index)?;
                }
                if head_bytes == USUAL_HEAD_BYTES {
                    end += 4 * count;
                }
                Packing::None
            }
            (4 | 5, _) => return Err(PictureError::NotSupported(t!("a BMP with a JPEG or PNG in it"))),
            _ => return Err(PictureError::CONTRADICTS),
        };

        let color_bytes = if oldest { 3 } else { 4 };
        let most = if bits <= 8 { 1 << bits } else { 0 };
        let mut colors = if colors == 0 { most } else { colors.min(most) };
        // Some write a wrong place for the pixels, or none. They are not in front of
        // the palette, and not in its place; and where they begin it ends.
        let data = if data <= end { end + color_bytes * colors } else { data };
        colors = colors.min((data - end) / color_bytes);
        Ok(Self { size, downwards, bits, packing, masks, palette: end, color_bytes, colors, data })
    }

    /// The colours pixels of up to eight bits stand for. A colour that is missing
    /// is black.
    fn palette(&self, bytes: &[u8]) -> [u32; 256] {
        let mut palette = [BLACK; 256];
        let colors = bytes.get(self.palette..).unwrap_or_default().chunks_exact(self.color_bytes);
        for (color, stored) in palette.iter_mut().zip(colors.take(self.colors)) {
            *color = memory::opaque(stored[2], stored[1], stored[0]);
        }
        palette
    }

    /// The bytes of a row, and how many of them have pixels in them.
    fn row_bytes(&self) -> (u64, u64) {
        let bits = u64::from(self.size.width) * u64::from(self.bits);
        (bits.div_ceil(32) * 4, bits.div_ceil(8))
    }

    /// Where the pixels of a row have to go, by its number in the file.
    fn place(&self, row: usize) -> usize {
        let row = if self.downwards { row } else { self.size.height as usize - 1 - row };
        row * self.size.width as usize
    }

    fn read_plain(&self, bytes: &[u8], watch: &Watch<'_>) -> Result<Picture, PictureError> {
        let Size { width, height } = self.size;
        let (row_bytes, used) = self.row_bytes();
        // Before any memory is asked for: a file of a hundred bytes can say that it
        // has a million rows. The last row may be without what fills it up.
        let needed = (u64::from(height) - 1).checked_mul(row_bytes).and_then(|bytes| bytes.checked_add(used));
        let data = bytes.get(self.data..).unwrap_or_default();
        if needed.is_none_or(|needed| needed > data.len() as u64) {
            return Err(PictureError::ENDS);
        }

        let palette = self.palette(bytes);
        let mut pixels = memory::pixels(self.size)?;
        for (row, stored) in data.chunks(row_bytes as usize).take(height as usize).enumerate() {
            watch.worked(width as usize)?;
            let pixels = &mut pixels[self.place(row)..][..width as usize];
            match self.bits {
                1..=8 => {
                    let (bits, each) = (usize::from(self.bits), 8 / usize::from(self.bits));
                    for (pixels, &byte) in pixels.chunks_mut(each).zip(stored) {
                        for (index, pixel) in pixels.iter_mut().enumerate() {
                            let color = usize::from(byte) >> (8 - bits * (index + 1)) & ((1 << bits) - 1);
                            *pixel = palette[color];
                        }
                    }
                }
                24 => {
                    for (pixel, bytes) in pixels.iter_mut().zip(stored.as_chunks::<3>().0) {
                        *pixel = memory::opaque(bytes[2], bytes[1], bytes[0]);
                    }
                }
                16 => {
                    for (pixel, bytes) in pixels.iter_mut().zip(stored.as_chunks().0) {
                        *pixel = self.unmask(u16::from_le_bytes(*bytes).into());
                    }
                }
                _ => {
                    for (pixel, bytes) in pixels.iter_mut().zip(stored.as_chunks().0) {
                        *pixel = self.unmask(u32::from_le_bytes(*bytes));
                    }
                }
            }
        }
        // Many programs leave the bits for what shines through at zero, and mean
        // a picture nothing shines through.
        if self.masks[3] != 0 && pixels.iter().all(|pixel| pixel >> 24 == 0) {
            pixels.iter_mut().for_each(|pixel| *pixel |= BLACK);
        }
        Ok(Picture { width, height, pixels })
    }

    /// A pixel whose colours are certain bits of a number.
    fn unmask(&self, stored: u32) -> u32 {
        let part = |mask: u32| match mask {
            0 => 0,
            mask => {
                let (value, most) = (u64::from((stored & mask) >> mask.trailing_zeros()), u64::from(mask >> mask.trailing_zeros()));
                ((value * 255 + most / 2) / most) as u8
            }
        };
        let [red, green, blue, cover] = self.masks;
        let cover = if cover == 0 { 0xFF } else { part(cover) };
        u32::from_be_bytes([cover, part(red), part(green), part(blue)])
    }

    fn read_runs(&self, bytes: &[u8], watch: &Watch<'_>) -> Result<Picture, PictureError> {
        let Size { width, height } = self.size;
        let (width, height) = (width as usize, height as usize);
        let palette = self.palette(bytes);
        let mut data = bytes.get(self.data..).unwrap_or_default();
        let mut pixels = memory::pixels(self.size)?;
        // What the runs leave out has the first colour.
        pixels.fill(palette[0]);

        let (mut x, mut row) = (0, 0);
        loop {
            // The picture is there, whether the file says so or not.
            if row >= height || (row == height - 1 && x >= width && data.len() < 2) {
                break;
            }
            let Some((&[count, value], rest)) = data.split_first_chunk() else { return Err(PictureError::ENDS) };
            data = rest;
            let (stored, repeated, count) = match (count, value) {
                (0, 0) => {
                    watch.worked(width)?;
                    (x, row) = (0, row + 1);
                    continue;
                }
                (0, 1) => break,
                (0, 2) => {
                    let Some((&[right, up], rest)) = data.split_first_chunk() else { return Err(PictureError::ENDS) };
                    data = rest;
                    // Both only grow, by no more than 255 for four bytes of the file.
                    (x, row) = (x + usize::from(right), row + usize::from(up));
                    continue;
                }
                (0, count) => {
                    // Different pixels, filled up to two bytes.
                    let bytes = if self.bits == 8 { usize::from(count) } else { usize::from(count).div_ceil(2) };
                    let Some((stored, rest)) = data.split_at_checked(bytes.next_multiple_of(2)) else { return Err(PictureError::ENDS) };
                    data = rest;
                    (stored, false, usize::from(count))
                }
                (count, _) => (core::slice::from_ref(&value), true, usize::from(count)),
            };
            // A run that goes past the end of its row ends there.
            let from = self.place(row);
            for index in 0..count.min(width.saturating_sub(x)) {
                let color = if self.bits == 8 {
                    stored[if repeated { 0 } else { index }]
                } else {
                    let byte = stored[if repeated { 0 } else { index / 2 }];
                    if index % 2 == 0 { byte >> 4 } else { byte & 15 }
                };
                pixels[from + x + index] = palette[usize::from(color)];
            }
            x += count;
        }
        Ok(Picture { width: self.size.width, height: self.size.height, pixels })
    }
}

pub fn size(bytes: &[u8]) -> Result<Size, PictureError> {
    Head::read(bytes).map(|head| head.size)
}

pub fn decode(bytes: &[u8], limit: Size, watch: &Watch<'_>) -> Result<Picture, PictureError> {
    let head = Head::read(bytes)?;
    head.size.check_limit(limit)?;
    match head.packing {
        Packing::None => head.read_plain(bytes, watch),
        Packing::Runs => head.read_runs(bytes, watch),
    }
}
