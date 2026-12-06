//! The built-in bitmap font.
//!
//! Glyphs come pre-rasterized from the `noto-sans-mono-bitmap` crate as
//! 8-bit coverage values. Every character occupies one fixed-size cell, so
//! text layout is plain grid arithmetic.

use noto_sans_mono_bitmap::{FontWeight, RasterHeight, get_raster, get_raster_width};

use crate::drivers::framebuffer::Color;

const WEIGHT: FontWeight = FontWeight::Regular;
const HEIGHT: RasterHeight = RasterHeight::Size16;

/// Width of a rasterized glyph in pixels.
pub const GLYPH_W: usize = get_raster_width(WEIGHT, HEIGHT);
/// Width of a character cell: the glyph plus one pixel of spacing.
pub const CELL_W: usize = GLYPH_W + 1;
/// Height of a character cell in pixels.
pub const CELL_H: usize = HEIGHT.val();

/// Coverage bitmap of one character cell, row-major, `CELL_W * CELL_H` bytes.
pub type CellBitmap = [u8; CELL_W * CELL_H];

/// Rasterizes `ch` into a cell bitmap.
///
/// Characters the font does not contain are drawn as `?`, except for the em
/// dash used by log messages, which is drawn as a horizontal bar.
pub fn rasterize(ch: char) -> CellBitmap {
    let mut cell = [0u8; CELL_W * CELL_H];
    if ch == '\u{2014}' {
        let row = CELL_H / 2;
        cell[row * CELL_W..(row + 1) * CELL_W].fill(0xFF);
        return cell;
    }
    let glyph = get_raster(ch, WEIGHT, HEIGHT).or_else(|| get_raster('?', WEIGHT, HEIGHT));
    if let Some(glyph) = glyph {
        for (y, row) in glyph.rows().enumerate().take(CELL_H) {
            for (x, &coverage) in row.iter().enumerate().take(GLYPH_W) {
                cell[y * CELL_W + x] = coverage;
            }
        }
    }
    cell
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
