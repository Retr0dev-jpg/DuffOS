//! A PNG out of a picture. It is the one kind that is written: nothing of the picture gets
//! lost, and everybody can read it.
//!
//! Before a row is packed it is filtered: from each byte what stands to its left, above it, or
//! something between the two is taken away. What is left of a sky is mostly zeros. Which of the five
//! ways is the best is tried out for each row, by a rule of thumb that the specification of PNG
//! gives: the one whose bytes are closest to zero together.

use alloc::boxed::Box;
use alloc::vec::Vec;

use duffos_fs::crc::Crc32;
use miniz_oxide::deflate::core::{CompressorOxide, TDEFLFlush, compress_to_output, create_comp_flags_from_zip_params};

use crate::png::{END, SIGNATURE};
use crate::watch::Watch;
use crate::{Picture, PictureError, memory};

/// How hard packing tries, from 1 to 10: as most others do.
const LEVEL: i32 = 6;
/// The number by which `miniz_oxide` knows deflate with the few bytes of zlib around it.
const ZLIB: i32 = 15;
/// What the tables for that take, and a little more.
const TABLES_BYTES: u64 = 1024 * 1024;
/// So many bytes of the packed picture go into one chunk.
const CHUNK_BYTES: usize = 32 * 1024;
/// The kinds of a picture without and with something that shines through.
const COLOUR: u8 = 2;
const COLOUR_ALPHA: u8 = 6;
/// The ways of filtering, by their numbers: nothing, left, above, their average, and whichever of
/// left, above and above left is the closest to what one would expect.
const FILTERS: [u8; 5] = [0, 1, 2, 3, 4];

/// Writes a picture as a PNG. `go_on` is called after at most 64 K pixels and what is left of a
/// row; if it says no, that is the end, with [`PictureError::Stopped`]. Beside the file and a few
/// rows it takes less than a megabyte.
pub fn to_png(picture: &Picture, go_on: &mut dyn FnMut() -> bool) -> Result<Vec<u8>, PictureError> {
    let size = picture.size();
    size.check()?;
    if size.pixels() != picture.pixels.len() as u64 {
        return Err(PictureError::CONTRADICTS);
    }
    let watch = &Watch::new(go_on);
    // A picture that covers everything takes a quarter less without saying so for each pixel.
    let has_holes = picture.pixels.iter().any(|&pixel| pixel < 0xFF00_0000);
    let (kind, step) = if has_holes { (COLOUR_ALPHA, 4) } else { (COLOUR, 3) };

    let mut file = File { bytes: Vec::new(), packed: Vec::new() };
    file.add(SIGNATURE)?;
    let mut head = [0; 13];
    head[..4].copy_from_slice(&size.width.to_be_bytes());
    head[4..8].copy_from_slice(&size.height.to_be_bytes());
    (head[8], head[9]) = (8, kind);
    file.chunk(b"IHDR", &head)?;

    let across = size.width as usize;
    let mut row = room_for(across * step)?;
    let mut above = room_for(across * step)?;
    let mut filtered = room_for(across * step + 1)?;
    let mut best = room_for(across * step + 1)?;
    memory::room(TABLES_BYTES)?;
    let mut packer = Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(LEVEL, ZLIB, 0)));
    for pixels in picture.pixels.chunks_exact(across) {
        watch.worked(across)?;
        for (bytes, pixel) in row.chunks_exact_mut(step).zip(pixels) {
            let [cover, red, green, blue] = pixel.to_be_bytes();
            bytes.copy_from_slice(&[red, green, blue, cover][..step]);
        }
        let mut least = u64::MAX;
        for filter in FILTERS {
            let weight = apply(filter, &row, &above, step, &mut filtered);
            if weight < least {
                least = weight;
                core::mem::swap(&mut filtered, &mut best);
            }
        }
        file.pack(&mut packer, &best, TDEFLFlush::None)?;
        core::mem::swap(&mut row, &mut above);
    }
    file.pack(&mut packer, &[], TDEFLFlush::Finish)?;
    let rest = core::mem::take(&mut file.packed);
    if !rest.is_empty() {
        file.chunk(b"IDAT", &rest)?;
    }
    file.add(END)?;
    Ok(file.bytes)
}

fn room_for(bytes: usize) -> Result<Vec<u8>, PictureError> {
    let mut room = Vec::new();
    room.try_reserve_exact(bytes).map_err(|_| PictureError::NoMemory)?;
    room.resize(bytes, 0);
    Ok(room)
}

/// Filters a row, with the number of the filter in front, and returns how far its bytes are from zero
/// together. `step` is how many bytes a pixel has, and `out` has room for one more than the row.
fn apply(filter: u8, row: &[u8], above: &[u8], step: usize, out: &mut [u8]) -> u64 {
    out[0] = filter;
    let mut weight = 0;
    for (at, byte) in out[1..].iter_mut().enumerate() {
        let (left, corner) = if at < step { (0, 0) } else { (row[at - step], above[at - step]) };
        let expected = match filter {
            0 => 0,
            1 => left,
            2 => above[at],
            3 => ((u16::from(left) + u16::from(above[at])) / 2) as u8,
            _ => closest(left, above[at], corner),
        };
        *byte = row[at].wrapping_sub(expected);
        weight += u64::from((*byte as i8).unsigned_abs());
    }
    weight
}

/// Which of the three is the closest to `left + above - corner`; the first of them if several are.
fn closest(left: u8, above: u8, corner: u8) -> u8 {
    let [a, b, c] = [left, above, corner].map(i16::from);
    let expected = a + b - c;
    let [by_left, by_above, by_corner] = [a, b, c].map(|value| (expected - value).abs());
    if by_left <= by_above && by_left <= by_corner {
        left
    } else if by_above <= by_corner {
        above
    } else {
        corner
    }
}

/// The file in the making.
struct File {
    bytes: Vec<u8>,
    /// What is packed and in no chunk yet.
    packed: Vec<u8>,
}

impl File {
    fn add(&mut self, bytes: &[u8]) -> Result<(), PictureError> {
        self.bytes.try_reserve(bytes.len()).map_err(|_| PictureError::NoMemory)?;
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn chunk(&mut self, name: &[u8; 4], data: &[u8]) -> Result<(), PictureError> {
        let mut crc = Crc32::new();
        crc.add(name);
        crc.add(data);
        self.add(&(data.len() as u32).to_be_bytes())?;
        self.add(name)?;
        self.add(data)?;
        self.add(&crc.value().to_be_bytes())
    }

    /// Packs more of the picture, and writes what has come together.
    fn pack(&mut self, packer: &mut CompressorOxide, data: &[u8], flush: TDEFLFlush) -> Result<(), PictureError> {
        let mut has_room = true;
        let packed = &mut self.packed;
        compress_to_output(packer, data, flush, |piece| {
            has_room = packed.try_reserve(piece.len()).is_ok();
            if has_room {
                packed.extend_from_slice(piece);
            }
            has_room
        });
        if !has_room {
            return Err(PictureError::NoMemory);
        }
        if self.packed.len() >= CHUNK_BYTES {
            let mut packed = core::mem::take(&mut self.packed);
            self.chunk(b"IDAT", &packed)?;
            packed.clear();
            self.packed = packed;
        }
        Ok(())
    }
}
