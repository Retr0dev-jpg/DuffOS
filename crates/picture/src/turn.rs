//! Photographs that lie on their side.
//!
//! A camera writes down what its sensor sees, line by line, and in a field of the
//! data about the photograph (Exif) how the camera was held. Whoever shows it has
//! to turn it. In all there are eight ways, four of them mirrored.

use crate::{Picture, PictureError, Size, memory};

/// What has to be done to a picture: columns become rows, then what is left is
/// right, then what is above is below.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    transposed: bool,
    left_right: bool,
    upside_down: bool,
}

impl Turn {
    /// The turn with that number in Exif. A number there is not means none.
    fn from_number(number: u16) -> Self {
        let turn = |transposed, left_right, upside_down| Turn { transposed, left_right, upside_down };
        match number {
            2 => turn(false, true, false),
            3 => turn(false, true, true),
            4 => turn(false, false, true),
            5 => turn(true, false, false),
            6 => turn(true, true, false),
            7 => turn(true, true, true),
            8 => turn(true, false, true),
            _ => turn(false, false, false),
        }
    }

    /// The turn that is in Exif, which is a small TIFF file: a head with the
    /// place of a table, and in the table twelve bytes for each entry, sorted
    /// or not. What cannot be read is no turn; the photograph is good without.
    pub fn from_exif(exif: &[u8]) -> Self {
        const ORIENTATION: u16 = 0x0112;
        const SHORT: u16 = 3;
        let entry = || {
            let little = match exif.get(..4)? {
                b"II*\0" => true,
                b"MM\0*" => false,
                _ => return None,
            };
            let u16_at = |at: usize| {
                let two = exif.get(at..)?.first_chunk()?;
                Some(if little { u16::from_le_bytes(*two) } else { u16::from_be_bytes(*two) })
            };
            let four = exif.get(4..)?.first_chunk()?;
            let table = if little { u32::from_le_bytes(*four) } else { u32::from_be_bytes(*four) } as usize;
            let mut entries = (0..usize::from(u16_at(table)?)).map(|index| table + 2 + 12 * index);
            let entry = entries.find(|&entry| u16_at(entry) == Some(ORIENTATION))?;
            if u16_at(entry + 2)? == SHORT { u16_at(entry + 8) } else { None }
        };
        entry().map(Self::from_number).unwrap_or_default()
    }

    /// The size a picture has when it is turned.
    pub fn size(self, size: Size) -> Size {
        if self.transposed { Size { width: size.height, height: size.width } } else { size }
    }

    /// Whether a picture gets its columns as rows, which takes its memory a second time.
    pub fn is_to_the_side(self) -> bool {
        self.transposed
    }

    /// Turns a picture. One that has its columns as rows takes its memory a second
    /// time while that is done.
    pub fn apply(self, picture: Picture) -> Result<Picture, PictureError> {
        let mut picture = if self.transposed { transposed(&picture)? } else { picture };
        if self.left_right {
            picture.pixels.chunks_exact_mut(picture.width as usize).for_each(<[u32]>::reverse);
        }
        if self.upside_down {
            let width = picture.width as usize;
            let (above, below) = picture.pixels.split_at_mut(picture.height as usize / 2 * width);
            above.chunks_exact_mut(width).zip(below.rchunks_exact_mut(width)).for_each(|(one, other)| one.swap_with_slice(other));
        }
        Ok(picture)
    }
}

/// The picture with its columns as rows. It goes in squares: a photograph is
/// many times larger than what a processor keeps at hand, and in a whole column
/// every pixel lies somewhere else.
fn transposed(picture: &Picture) -> Result<Picture, PictureError> {
    const SQUARE: usize = 32;
    let size = Size { width: picture.height, height: picture.width };
    let mut pixels = memory::pixels(size)?;
    let (from_width, width) = (picture.width as usize, size.width as usize);
    for (band, rows) in pixels.chunks_mut(SQUARE * width).enumerate() {
        for left in (0..width).step_by(SQUARE) {
            for (y, row) in rows.chunks_exact_mut(width).enumerate() {
                let from = band * SQUARE + y;
                for (x, pixel) in row[left..].iter_mut().take(SQUARE).enumerate() {
                    *pixel = picture.pixels[(left + x) * from_width + from];
                }
            }
        }
    }
    Ok(Picture { width: size.width, height: size.height, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3 pixels wide, 2 high: 1 2 3 above 4 5 6.
    fn picture() -> Picture {
        Picture { width: 3, height: 2, pixels: vec![1, 2, 3, 4, 5, 6] }
    }

    #[test]
    fn there_are_eight_ways() {
        // What the numbers mean, in the words of Exif: where row 0 and column 0
        // of what is stored have to go.
        let expected: [(u16, [u32; 6]); 8] = [
            (1, [1, 2, 3, 4, 5, 6]),
            (2, [3, 2, 1, 6, 5, 4]),
            (3, [6, 5, 4, 3, 2, 1]),
            (4, [4, 5, 6, 1, 2, 3]),
            (5, [1, 4, 2, 5, 3, 6]),
            (6, [4, 1, 5, 2, 6, 3]),
            (7, [6, 3, 5, 2, 4, 1]),
            (8, [3, 6, 2, 5, 1, 4]),
        ];
        for (number, pixels) in expected {
            let turn = Turn::from_number(number);
            let turned = turn.apply(picture()).unwrap();
            assert_eq!(turned.pixels, pixels, "{number}");
            assert_eq!((turned.width, turned.height), if number < 5 { (3, 2) } else { (2, 3) }, "{number}");
            assert_eq!(turned.size(), turn.size(picture().size()), "{number}");
        }
        assert_eq!(Turn::from_number(0), Turn::default());
        assert_eq!(Turn::from_number(9), Turn::default());
    }

    #[test]
    fn columns_become_rows_at_every_size() {
        for (width, height) in [(1, 1), (1, 70), (70, 1), (32, 33), (31, 64), (65, 100)] {
            let pixels = (0..width * height).collect();
            let turned = transposed(&Picture { width, height, pixels }).unwrap();
            assert_eq!((turned.width, turned.height), (height, width));
            for (index, &pixel) in turned.pixels.iter().enumerate() {
                let (x, y) = (index as u32 % height, index as u32 / height);
                assert_eq!(pixel, x * width + y);
            }
        }
    }

    #[test]
    fn the_turn_is_found_in_exif() {
        let little = b"II*\0\x0A\0\0\0..\x02\0\x0F\x01\x02\0\x04\0\0\0....\x12\x01\x03\0\x01\0\0\0\x06\0\0\0";
        let big = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x08\0\0";
        assert_eq!(Turn::from_exif(little), Turn::from_number(6));
        assert_eq!(Turn::from_exif(big), Turn::from_number(8));
        for exif in [little.as_slice(), big] {
            for end in 0..exif.len() - 2 {
                assert_eq!(Turn::from_exif(&exif[..end]), Turn::default(), "{end}");
            }
        }
        // A table past the end, and one that says it is longer than the file.
        assert_eq!(Turn::from_exif(b"II*\0\xFF\xFF\xFF\xFF"), Turn::default());
        assert_eq!(Turn::from_exif(b"II*\0\x08\0\0\0\xFF\xFF\0\0\0\0"), Turn::default());
        // The number as another kind of value.
        assert_eq!(Turn::from_exif(b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x04\0\0\0\x01\0\0\0\x08"), Turn::default());
    }
}
