//! The font files of the system.
//!
//! What the kernel and the programs draw with is the font Noto Sans Mono,
//! turned into pixels beforehand by the crate `noto-sans-mono-bitmap`. Of
//! that, only what almost every text needs is built into them. All the
//! characters the crate has, at all its heights, are written into files
//! here, which go on the volume; `duffos_gfx::font` describes them and
//! reads them when a text needs them.
//!
//! The font is under the SIL Open Font License, which lies beside the
//! files on the volume, as it asks: `rootfs/System/Fonts/OFL.txt`.

use duffos_gfx::font::{HEIGHTS, SIGNATURE, VERSION, file_of};
use noto_sans_mono_bitmap::{FontWeight, RasterHeight, get_raster, get_raster_width};

/// The characters the crate has, as ranges of the first and the last:
/// ASCII, Latin-1 (without the blank that keeps words together and the
/// hyphen that is only seen at the end of a line), Latin Extended-A, and
/// the sign that stands for bytes that are no text.
const RANGES: [(char, char); 5] = [
    ('\u{20}', '\u{7E}'),
    ('\u{A1}', '\u{AC}'),
    ('\u{AE}', '\u{FF}'),
    ('\u{100}', '\u{17F}'),
    ('\u{FFFD}', '\u{FFFD}'),
];

/// Regular first, as the reader expects them.
const WEIGHTS: [FontWeight; 2] = [FontWeight::Regular, FontWeight::Bold];

/// The font files: the path of each on the volume, and its contents.
pub fn files() -> impl Iterator<Item = (String, Vec<u8>)> {
    HEIGHTS.into_iter().map(|height| (file_of(height), file(height)))
}

fn file(height: usize) -> Vec<u8> {
    let raster = match height {
        16 => RasterHeight::Size16,
        20 => RasterHeight::Size20,
        24 => RasterHeight::Size24,
        32 => RasterHeight::Size32,
        _ => panic!("the font has no height of {height} pixels"),
    };
    let width = get_raster_width(FontWeight::Regular, raster);
    let mut file = Vec::from(SIGNATURE);
    file.extend(VERSION.to_le_bytes());
    file.extend([width, height, WEIGHTS.len(), RANGES.len()].map(|number| number as u8));
    file.extend([0; 6]);
    for (first, last) in RANGES {
        file.extend((first as u32).to_le_bytes());
        file.extend((last as u32).to_le_bytes());
    }
    for weight in WEIGHTS {
        for ch in RANGES.into_iter().flat_map(|(first, last)| first..=last) {
            let glyph = get_raster(ch, weight, raster).unwrap_or_else(|| panic!("the font has no {ch:?}"));
            for row in glyph.rows() {
                file.extend(row);
            }
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use duffos_gfx::font::{Face, Weight, give, rasterize_at};

    use super::*;

    #[test]
    fn a_font_file_has_every_character_of_the_font() {
        for (path, file) in files() {
            let length = file.len();
            let face = Face::parse(file).unwrap_or_else(|| panic!("{path} is not read"));
            assert_eq!((face.characters(), face.bytes()), (318, length), "{path}");
        }
        assert_eq!(files().map(|(_, file)| file.len()).sum::<usize>(), 638_768);
    }

    #[test]
    fn what_is_drawn_from_a_file_is_what_the_font_has() {
        for (height, raster) in [(20, RasterHeight::Size20), (24, RasterHeight::Size24), (32, RasterHeight::Size32)] {
            assert!(give(height, Some(file(height))).is_some());
            for (weight, wanted) in [(Weight::Regular, FontWeight::Regular), (Weight::Bold, FontWeight::Bold)] {
                for ch in ['A', '~', 'ÿ', 'Ł', 'ſ', '\u{FFFD}'] {
                    let mut cell = vec![0; height / 2 * height];
                    rasterize_at(ch, weight, height, &mut cell);
                    let glyph = get_raster(ch, wanted, raster).unwrap();
                    for (row, line) in glyph.rows().zip(cell.chunks_exact(height / 2)) {
                        assert_eq!(row, &line[..row.len()], "{ch} at {height}");
                        assert!(line[row.len()..].iter().all(|&coverage| coverage == 0), "{ch} at {height}");
                    }
                }
            }
        }
    }
}
