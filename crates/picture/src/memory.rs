//! The memory pictures are in.
//!
//! A program ends when it asks for memory in the ordinary way and there is
//! none. A picture is the largest thing most programs ever hold, so it is asked
//! for in the other way, which can be answered with no.

use alloc::vec::Vec;
use core::hint::black_box;

use crate::{PictureError, Size};

/// The pixels of a picture of that size, all of them transparent.
pub fn pixels(size: Size) -> Result<Vec<u32>, PictureError> {
    pixels_beside(size, 0)
}

/// The same if so many bytes are to be had besides ([`room`]). If they are not, no pixel
/// was touched.
pub fn pixels_beside(size: Size, bytes: u64) -> Result<Vec<u32>, PictureError> {
    let count = usize::try_from(size.pixels()).map_err(|_| PictureError::NoMemory)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(count).map_err(|_| PictureError::NoMemory)?;
    room(bytes)?;
    pixels.resize(count, 0);
    Ok(pixels)
}

/// Whether so many bytes are to be had. The crates from outside ask in the
/// ordinary way, so what they will need is asked for in front of them, and given
/// back at once.
pub fn room(bytes: u64) -> Result<(), PictureError> {
    let count = usize::try_from(bytes).map_err(|_| PictureError::NoMemory)?;
    let mut room = Vec::<u8>::new();
    room.try_reserve_exact(count).map_err(|_| PictureError::NoMemory)?;
    // Memory that nobody touches need not be asked for at all, as far as the compiler
    // is concerned, and then there would always be enough of it.
    black_box(room.as_ptr());
    Ok(())
}

/// The pixels as bytes, which is what decoders write. They write into the
/// memory the picture stays in: a second one of the same size would be the
/// difference between a photograph that can be shown and one that cannot.
pub fn as_bytes(pixels: &mut [u32]) -> &mut [u8] {
    // SAFETY: the bytes are those of the slice, all of them and no others, and
    // they are borrowed as long as it is. Every byte of a `u32` has a value, every
    // value of its bytes makes a `u32`, and a byte can stand at any address.
    unsafe { core::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), size_of_val(pixels)) }
}

/// Makes pixels of what a decoder has written: `N` bytes for each, together at
/// the end of the memory. Going from the front to the back, no pixel is written
/// over bytes that have yet to be read.
pub fn settle<const N: usize>(pixels: &mut [u32], color: impl Fn([u8; N]) -> u32) {
    let count = pixels.len();
    let bytes = as_bytes(pixels);
    let from = (4 - N) * count;
    for index in 0..count {
        let mut sample = [0; N];
        sample.copy_from_slice(&bytes[from + N * index..][..N]);
        bytes[4 * index..][..4].copy_from_slice(&color(sample).to_ne_bytes());
    }
}

/// A pixel nothing shines through.
pub fn opaque(red: u8, green: u8, blue: u8) -> u32 {
    u32::from_be_bytes([0xFF, red, green, blue])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_are_settled_in_their_own_memory() {
        let mut pixels = vec![0; 5];
        as_bytes(&mut pixels)[10..].copy_from_slice(&[1, 255, 2, 254, 3, 253, 4, 252, 5, 251]);
        settle::<2>(&mut pixels, |[grey, alpha]| u32::from(alpha) << 24 | u32::from(grey));
        assert_eq!(pixels, [0xFF00_0001, 0xFE00_0002, 0xFD00_0003, 0xFC00_0004, 0xFB00_0005]);

        let mut pixels = vec![0; 3];
        as_bytes(&mut pixels)[3..].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        settle::<3>(&mut pixels, |[red, green, blue]| opaque(red, green, blue));
        assert_eq!(pixels, [0xFF01_0203, 0xFF04_0506, 0xFF07_0809]);
    }

    #[test]
    fn a_picture_no_computer_has_room_for_is_an_error() {
        let size = Size { width: u32::MAX, height: u32::MAX };
        assert_eq!(pixels(size), Err(PictureError::NoMemory));
        assert_eq!(room(u64::MAX), Err(PictureError::NoMemory));
        assert_eq!(room(1000), Ok(()));
    }
}
