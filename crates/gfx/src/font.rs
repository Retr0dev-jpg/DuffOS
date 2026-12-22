//! The font: one face of fixed width, in two weights, regular for text and
//! bold for titles and headings. Every character occupies one cell, which
//! is half as wide as it is high, so text layout is plain grid arithmetic.
//!
//! A character is found in the first of these places that has it:
//!
//! * The glyphs that are built in: ASCII and the letters and signs of
//!   Western Europe (Latin-1), 16 pixels high. They come from the
//!   `noto-sans-mono-bitmap` crate as 8-bit coverage values.
//! * The drawings in [`crate::extra`], for what the font lacks: the euro
//!   sign, dashes, quotation marks and a few more.
//!
//! What is in none of them is drawn as `?`.

use noto_sans_mono_bitmap::{FontWeight, RasterHeight, RasterizedChar, get_raster, get_raster_width};

use crate::color::Color;
use crate::extra;

const HEIGHT: RasterHeight = RasterHeight::Size16;

/// Width of a rasterized glyph in pixels.
pub const GLYPH_W: usize = get_raster_width(FontWeight::Regular, HEIGHT);
/// Width of a character cell: the glyph plus one pixel of spacing.
pub const CELL_W: usize = GLYPH_W + 1;
/// Height of a character cell in pixels.
pub const CELL_H: usize = HEIGHT.val();

// Both weights share one grid, and a cell is half as wide as it is high.
const _: () = assert!(get_raster_width(FontWeight::Bold, HEIGHT) == GLYPH_W);
const _: () = assert!(CELL_W * 2 == CELL_H);

/// How heavy the strokes of the text are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Bold,
}

/// Coverage bitmap of one character cell, row-major, `CELL_W * CELL_H` bytes.
pub type CellBitmap = [u8; CELL_W * CELL_H];

/// Rasterizes `ch` into a cell bitmap, in the regular weight.
///
/// Characters that are nowhere to be found are drawn as `?`.
pub fn rasterize(ch: char) -> CellBitmap {
    rasterize_weight(ch, Weight::Regular)
}

/// Rasterizes `ch` into a cell bitmap in the given weight; see [`rasterize`].
pub fn rasterize_weight(ch: char, weight: Weight) -> CellBitmap {
    let mut cell = [0u8; CELL_W * CELL_H];
    // The two characters of Latin-1 that the font leaves out look like
    // others: they only say where a line may be broken, and where not.
    let ch = match ch {
        '\u{A0}' => ' ',
        '\u{AD}' => '-',
        other => other,
    };
    if !draw(ch, weight, &mut cell) {
        draw('?', weight, &mut cell);
    }
    cell
}

/// Draws `ch` into an empty cell, from the first place that has it. `false`
/// if none has.
fn draw(ch: char, weight: Weight, cell: &mut CellBitmap) -> bool {
    match built_in(ch, weight) {
        Some(glyph) => {
            place(glyph.rows(), CELL_H, cell);
            true
        }
        None => extra::draw(ch, weight, CELL_H, cell),
    }
}

fn built_in(ch: char, weight: Weight) -> Option<RasterizedChar> {
    let weight = match weight {
        Weight::Regular => FontWeight::Regular,
        Weight::Bold => FontWeight::Bold,
    };
    get_raster(ch, weight, HEIGHT)
}

/// Copies the rows of a glyph into a cell, at its left edge: the spacing is
/// what is left on the right.
fn place<'a>(rows: impl Iterator<Item = &'a [u8]>, height: usize, cell: &mut [u8]) {
    for (row, line) in rows.zip(cell.chunks_exact_mut(height / 2)) {
        for (coverage, pixel) in row.iter().zip(line) {
            *pixel = *coverage;
        }
    }
}

/// Width in pixels of `text` when it is drawn: one cell per character.
pub fn text_width(text: &str) -> i32 {
    text.chars().count() as i32 * CELL_W as i32
}

/// A foreground/background colour pair, pre-blended for every coverage value
/// so that drawing a glyph is one table lookup per pixel.
#[derive(Clone)]
pub struct TextStyle {
    table: [u32; 256],
}

impl TextStyle {
    /// Builds the lookup table for `fg` text on a `bg` background.
    pub fn new(fg: Color, bg: Color) -> Self {
        Self {
            table: core::array::from_fn(|coverage| bg.blend(fg, coverage as u8).to_native()),
        }
    }

    /// Native pixel value for a glyph coverage value.
    #[inline]
    pub fn pixel(&self, coverage: u8) -> u32 {
        self.table[coverage as usize]
    }

    /// Native pixel value of the background colour.
    pub fn background(&self) -> u32 {
        self.table[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNKNOWN: char = 'Ω';

    #[test]
    fn latin_1_is_built_in() {
        for weight in [Weight::Regular, Weight::Bold] {
            let unknown = rasterize_weight(UNKNOWN, weight);
            assert_eq!(unknown, rasterize_weight('?', weight));
            for ch in ('\u{21}'..='\u{7E}').chain('\u{A1}'..='\u{FF}').filter(|&ch| ch != '?') {
                assert_ne!(rasterize_weight(ch, weight), unknown, "{ch:?}");
            }
        }
        assert_eq!(rasterize('\u{A0}'), rasterize(' '));
        assert_eq!(rasterize('\u{AD}'), rasterize('-'));
        assert_ne!(rasterize('è'), rasterize('é'));
    }

    #[test]
    fn what_the_font_lacks_is_drawn() {
        let drawn = ['€', '–', '—', '‘', '’', '“', '”', '…', '•', '→'];
        for weight in [Weight::Regular, Weight::Bold] {
            let cells = drawn.map(|ch| rasterize_weight(ch, weight));
            for (index, cell) in cells.iter().enumerate() {
                assert!(cell.iter().any(|&coverage| coverage > 0x80), "{}", drawn[index]);
                assert!(!cells[..index].contains(cell), "{}", drawn[index]);
                // Nothing touches what is above or below, and only the em
                // dash the character after it.
                assert!(cell[..2 * CELL_W].iter().chain(&cell[(CELL_H - 2) * CELL_W..]).all(|&coverage| coverage == 0));
                if drawn[index] != '—' {
                    assert!(cell.as_chunks::<CELL_W>().0.iter().all(|row| row[CELL_W - 1] == 0), "{}", drawn[index]);
                }
            }
        }
    }

    #[test]
    fn the_dash_of_the_log_is_the_line_it_always_was() {
        let mut line = [0u8; CELL_W * CELL_H];
        line[CELL_H / 2 * CELL_W..][..CELL_W].fill(0xFF);
        for weight in [Weight::Regular, Weight::Bold] {
            assert_eq!(rasterize_weight('—', weight), line);
        }
    }
}
