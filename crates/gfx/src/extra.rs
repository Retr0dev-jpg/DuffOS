//! Characters that the font lacks and that texts need all the same: the
//! euro sign, dashes, quotation marks, three dots, a bullet, an arrow, and
//! what stands on the keys of a calculator: a root, pi and a small raised n.
//!
//! They are drawings in the language of the icons ([`crate::icons`]), so
//! they come out sharp at every height. The design grid of a character is
//! 64 steps high, as that of an icon is, and 32 wide, which is one cell.
//! The glyphs of the font leave the last column of a cell free: what
//! follows them in their measures stands in the 28 steps before it.
//! Capital letters and digits reach from step 16 to step 52.

use crate::font::{CELL_H, CellBitmap, Weight};
use crate::icons::{self, At};
use crate::once::InitCell;

/// Whether a point of the design grid belongs to a character, in the bold
/// weight or in the regular one.
type Drawing = fn(At, bool) -> bool;

const DRAWINGS: [(char, Drawing); 13] = [
    ('\u{20AC}', euro),
    ('\u{2013}', en_dash),
    ('\u{2014}', em_dash),
    ('\u{2018}', |at, bold| opening(at, 14, bold)),
    ('\u{2019}', |at, bold| closing(at, 14, bold)),
    ('\u{201C}', |at, bold| opening(at, 8, bold) || opening(at, 20, bold)),
    ('\u{201D}', |at, bold| closing(at, 8, bold) || closing(at, 20, bold)),
    ('\u{2026}', three_dots),
    ('\u{2022}', |at, bold| at.disc(14, 36, if bold { 8 } else { 7 })),
    ('\u{2192}', arrow),
    ('\u{221A}', root),
    ('\u{3C0}', pi),
    ('\u{207F}', raised_n),
];

/// The drawings at the height that is built in, regular and bold, each
/// kept when it was made: making one takes several hundred times as long
/// as copying it.
static KEPT: [[InitCell<CellBitmap>; 2]; DRAWINGS.len()] =
    [const { [const { InitCell::new() }; 2] }; DRAWINGS.len()];

/// Draws `ch` into an empty cell of `height` rows, half as wide as it is
/// high, as coverage values. `false` if `ch` is none of the characters
/// here; the cell is as it was then.
pub(crate) fn draw(ch: char, weight: Weight, height: usize, cell: &mut [u8]) -> bool {
    let Some(index) = DRAWINGS.iter().position(|&(drawn, _)| drawn == ch) else {
        return false;
    };
    let kept = (height == CELL_H).then(|| &KEPT[index][weight as usize]);
    if let Some(made) = kept.and_then(InitCell::get) {
        cell.copy_from_slice(made);
        return true;
    }
    let (drawing, bold, width) = (DRAWINGS[index].1, weight == Weight::Bold, height / 2);
    for (pixel, coverage) in cell.iter_mut().enumerate() {
        *coverage = icons::coverage(height, pixel % width, pixel / width, |at| drawing(at, bold));
    }
    if let Some(kept) = kept
        && let Ok(made) = CellBitmap::try_from(&*cell)
    {
        // Somebody else may have made the same one at the same moment.
        let _ = kept.set(made);
    }
    true
}

/// The width of a stroke of a letter.
fn pen(bold: bool) -> i64 {
    if bold { 8 } else { 5 }
}

/// A narrow C that the cell cuts off on the right, with two bars that
/// begin to the left of it.
fn euro(at: At, bold: bool) -> bool {
    let bar = if bold { 6 } else { 4 };
    (at.outline(6, 16, 34, 36, 14, pen(bold)) && at.block(0, 0, 25, 64, 0))
        || at.block(1, 32 - bar, 18, bar, 0)
        || at.block(1, 36, 17, bar, 0)
}

/// As high and as thick as the hyphen of the font, and as wide as a letter
/// can be.
fn en_dash(at: At, bold: bool) -> bool {
    if bold { at.block(1, 33, 26, 7, 0) } else { at.block(1, 36, 26, 4, 0) }
}

/// From one edge of the cell to the other, so that two of them join. It
/// parts the subject of a line of the log from what is said about it, in
/// both weights alike.
fn em_dash(at: At, _: bool) -> bool {
    at.block(0, 32, 32, 4, 0)
}

/// A comma that hangs where the quotation mark `"` does, `x` being its
/// middle.
fn closing(at: At, x: i64, bold: bool) -> bool {
    at.disc(x + 1, 19, pen(bold) / 2 + 1) || at.line(x + 2, 20, x - 2, 27, pen(bold) - 2)
}

/// The same comma, turned upside down.
fn opening(at: At, x: i64, bold: bool) -> bool {
    at.disc(x - 1, 25, pen(bold) / 2 + 1) || at.line(x - 2, 24, x + 2, 17, pen(bold) - 2)
}

fn three_dots(at: At, bold: bool) -> bool {
    [4, 14, 24].iter().any(|&x| at.disc(x, 49, if bold { 4 } else { 3 }))
}

fn arrow(at: At, bold: bool) -> bool {
    let width = pen(bold) - 1;
    at.line(3, 38, 24, 38, width) || at.line(16, 30, 24, 38, width) || at.line(16, 46, 24, 38, width)
}

/// A root with a short roof, which ends where the cell does.
fn root(at: At, bold: bool) -> bool {
    let width = pen(bold) - 1;
    at.line(2, 36, 6, 34, width) || at.line(6, 34, 12, 51, width) || at.line(12, 51, 20, 15, width) || at.line(20, 15, 29, 15, width)
}

/// As high as a small letter.
fn pi(at: At, bold: bool) -> bool {
    let width = pen(bold);
    at.block(1, 25, 26, width, 0) || at.block(6, 25, width, 27, 0) || at.block(18, 25, width, 27, 0)
}

/// As high as the raised 2 of the font.
fn raised_n(at: At, bold: bool) -> bool {
    let width = pen(bold) - 1;
    at.block(5, 14, width, 18, 0) || at.outline(5, 14, 17, 30, 7, width) && at.block(5, 14, 17, 18, 0)
}
