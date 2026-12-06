//! The built-in bitmap font.
//!
//! Glyphs come pre-rasterized from the `noto-sans-mono-bitmap` crate as
//! 8-bit coverage values, in two weights: regular for text, bold for titles
//! and headings. Every character occupies one fixed-size cell, so text
//! layout is plain grid arithmetic.

use noto_sans_mono_bitmap::{FontWeight, RasterHeight, get_raster, get_raster_width};

use crate::drivers::framebuffer::Color;

const HEIGHT: RasterHeight = RasterHeight::Size16;

/// Width of a rasterized glyph in pixels.
pub const GLYPH_W: usize = get_raster_width(FontWeight::Regular, HEIGHT);
/// Width of a character cell: the glyph plus one pixel of spacing.
pub const CELL_W: usize = GLYPH_W + 1;
/// Height of a character cell in pixels.
pub const CELL_H: usize = HEIGHT.val();

// Both weights share one grid.
const _: () = assert!(get_raster_width(FontWeight::Bold, HEIGHT) == GLYPH_W);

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
/// Characters the font does not contain are drawn as `?`, except for the em
/// dash used by log messages, which is drawn as a horizontal bar.
pub fn rasterize(ch: char) -> CellBitmap {
    rasterize_weight(ch, Weight::Regular)
}

/// Rasterizes `ch` into a cell bitmap in the given weight; see [`rasterize`].
pub fn rasterize_weight(ch: char, weight: Weight) -> CellBitmap {
    let mut cell = [0u8; CELL_W * CELL_H];
    if ch == '\u{2014}' {
        let row = CELL_H / 2;
        cell[row * CELL_W..(row + 1) * CELL_W].fill(0xFF);
        return cell;
    }
    let weight = match weight {
        Weight::Regular => FontWeight::Regular,
        Weight::Bold => FontWeight::Bold,
    };
    let glyph = get_raster(ch, weight, HEIGHT).or_else(|| get_raster('?', weight, HEIGHT));
    if let Some(glyph) = glyph {
        for (y, row) in glyph.rows().enumerate().take(CELL_H) {
            for (x, &coverage) in row.iter().enumerate().take(GLYPH_W) {
                cell[y * CELL_W + x] = coverage;
            }
        }
    }
    cell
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
