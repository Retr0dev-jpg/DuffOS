//! Pixels out of what a camera sends.
//!
//! The uncompressed forms give each pixel a brightness, and two or four pixels together a colour: how
//! much bluer and how much redder they are than grey. Whole numbers are enough to make red, green
//! and blue of that (ITU-R BT.601, with 16 for black and 235 for white).

use alloc::vec::Vec;

use duffos_picture::{Picture, PictureError, decode};

use crate::assemble::{PHOTOGRAPH_ENDS, has_end};
use crate::describe::Form;
use crate::Size;

/// A photograph is made of squares of sixteen pixels at the most.
const SQUARE: u32 = 16;

/// What two or four pixels have in common: what is added to their brightness for red, green and blue,
/// in parts of 256.
struct Tint([i32; 3]);

impl Tint {
    fn new(blue: u8, red: u8) -> Self {
        let (blue, red) = (i32::from(blue) - 128, i32::from(red) - 128);
        Self([409 * red, -100 * blue - 208 * red, 516 * blue])
    }

    /// The pixel, 0xAARRGGBB.
    fn pixel(&self, brightness: u8) -> u32 {
        let grey = 298 * (i32::from(brightness) - 16) + 128;
        let [red, green, blue] = self.0.map(|tint| ((grey + tint) >> 8).clamp(0, 0xFF) as u32);
        0xFF00_0000 | red << 16 | green << 8 | blue
    }
}

/// Makes a picture of what an [`crate::Assembler`] has put together. `pixels` is memory that is
/// used again, such as that of the picture before.
///
/// A photograph has the size that it says itself. That is the one that was agreed on, but for a few
/// rows and columns with which some cameras fill up its last squares. Some also leave out the mark at its
/// end. In a file that means that the rest is missing; here everything has come, or the [`crate::Assembler`]
/// would not have given it out.
pub fn draw(form: Form, size: Size, bytes: &[u8], mut pixels: Vec<u32>) -> Result<Picture, PictureError> {
    let (width, height) = size;
    let (across, count) = (width as usize, width as usize * height as usize);
    if form == Form::Mjpeg {
        drop(pixels);
        let limit = duffos_picture::Size { width: width.next_multiple_of(SQUARE), height: height.next_multiple_of(SQUARE) };
        if has_end(bytes) {
            return decode(bytes, limit);
        }
        let mut whole = Vec::new();
        whole.try_reserve_exact(bytes.len() + PHOTOGRAPH_ENDS.len()).map_err(|_| PictureError::NoMemory)?;
        whole.extend_from_slice(bytes);
        whole.extend(PHOTOGRAPH_ENDS);
        return decode(&whole, limit);
    }
    if count == 0 || form.bytes(size) != Some(bytes.len()) {
        return Err(PictureError::Unknown);
    }
    pixels.clear();
    pixels.try_reserve_exact(count).map_err(|_| PictureError::NoMemory)?;
    match form {
        Form::Nv12 => {
            let (brightness, colours) = bytes.split_at(count);
            // A row of colours is for two rows of pixels.
            for (y, row) in brightness.chunks_exact(across).enumerate() {
                let colours = &colours[y / 2 * across..][..across];
                for (pair, colour) in row.as_chunks::<2>().0.iter().zip(colours.as_chunks::<2>().0) {
                    let tint = Tint::new(colour[0], colour[1]);
                    pixels.extend(pair.map(|brightness| tint.pixel(brightness)));
                }
            }
        }
        _ => {
            for &[first, blue, second, red] in bytes.as_chunks::<4>().0 {
                let tint = Tint::new(blue, red);
                pixels.extend([tint.pixel(first), tint.pixel(second)]);
            }
        }
    }
    Ok(Picture { width, height, pixels })
}
