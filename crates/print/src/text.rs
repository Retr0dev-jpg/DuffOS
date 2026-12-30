//! Text on paper.
//!
//! The letters of the screen are a few dots of a printer high. On paper a character
//! has a cell of [`CELL_W`] by [`CELL_H`] dots, which is a letter of 11 points: the
//! largest letters the font comes in, half as large again. A line of A4 has 83 of
//! them between its margins, and a page 63 lines.

use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::color::Color;
use duffos_gfx::font::{self, Weight};

use crate::page::Page;

/// The dots of a character cell, across and down.
pub const CELL_W: i32 = 24;
pub const CELL_H: i32 = 48;

/// The letters the cells are made from. Three of their pixels become two dots.
const SMALL_W: usize = 16;
const SMALL_H: usize = 32;

const CELL_BYTES: usize = CELL_W as usize * CELL_H as usize;

/// How text is drawn.
///
/// The letters come from the font file for 32 pixels, which a program reads when the
/// first of them is drawn (`font::on_missing`). Without it they are those of 16
/// pixels, enlarged.
#[derive(Clone, Copy, Debug)]
pub struct Text {
    pub weight: Weight,
    /// The colours of the look are those of the screen, and with dark windows they
    /// are light. Paper is white, so a plain colour belongs here.
    pub color: Color,
}

impl Text {
    pub const BLACK: Text = Text { weight: Weight::Regular, color: Color::hex(0) };

    /// How many characters a line has room for between the margins, and how many
    /// lines a page.
    pub fn room(page: &Page) -> (usize, usize) {
        let inside = page.inside();
        ((inside.w / CELL_W).max(0) as usize, (inside.h / CELL_H).max(0) as usize)
    }

    /// Draws a line of text with its upper left corner at a place, over whatever
    /// there is, and says where the next character would begin.
    pub fn draw(&self, canvas: &mut Canvas<'_>, x: i32, y: i32, text: &str) -> i32 {
        let bounds = canvas.bounds();
        let mut x = x;
        for ch in font::signs(text) {
            if x >= bounds.right() {
                break;
            }
            if ch != ' ' && !Rect::new(x, y, CELL_W, CELL_H).intersect(&bounds).is_empty() {
                canvas.draw_mask(x, y, &cell(ch, self.weight), CELL_W as usize, self.color.to_native());
            }
            x = x.saturating_add(CELL_W);
        }
        x
    }
}

/// How much of each dot of a cell a character covers.
fn cell(ch: char, weight: Weight) -> [u8; CELL_BYTES] {
    let mut small = [0; SMALL_W * SMALL_H];
    font::rasterize_at(ch, weight, SMALL_H, &mut small);
    let mut cell = [0; CELL_BYTES];
    for (y, line) in cell.as_chunks_mut::<{ CELL_W as usize }>().0.iter_mut().enumerate() {
        let (above, below) = between(y, SMALL_H);
        for (x, dot) in line.iter_mut().enumerate() {
            let (left, right) = between(x, SMALL_W);
            let mut sum = 18;
            for (row, down) in [above, below] {
                for (column, across) in [left, right] {
                    sum += u32::from(small[row * SMALL_W + column]) * down * across;
                }
            }
            *dot = (sum / 36) as u8;
        }
    }
    cell
}

/// The two pixels a dot lies between, of so many, and how much it has of each, in
/// sixths. The middle of the dot `at` is `(4 * at - 1) / 6` pixels behind the middle of
/// the first pixel.
fn between(at: usize, pixels: usize) -> ((usize, u32), (usize, u32)) {
    // One pixel more, so that nothing is less than zero.
    let place = 4 * at + 5;
    let (after, share) = (place / 6, (place % 6) as u32);
    ((after.saturating_sub(1), 6 - share), (after.min(pixels - 1), share))
}

#[cfg(test)]
mod tests {
    use std::vec;
    use std::vec::Vec;

    use super::*;
    use crate::page::Paper;

    #[test]
    fn a_page_has_room_for_so_many_letters() {
        let rooms = Paper::ALL.map(|paper| Text::room(&Page::new(paper)));
        assert_eq!(rooms, [(83, 63), (53, 41), (86, 58), (86, 77)]);
    }

    #[test]
    fn a_dot_lies_between_two_pixels() {
        // Three dots on two pixels, each in the middle of its third.
        assert_eq!(between(0, 32), ((0, 1), (0, 5)));
        assert_eq!(between(1, 32), ((0, 3), (1, 3)));
        assert_eq!(between(2, 32), ((1, 5), (2, 1)));
        assert_eq!(between(3, 32), ((1, 1), (2, 5)));
        assert_eq!(between(47, 32), ((31, 5), (31, 1)));
        for pixels in [16, 32] {
            for at in 0..pixels * 3 / 2 {
                let ((left, one), (right, other)) = between(at, pixels);
                assert!(left <= right && right < pixels && one + other == 6, "{at}");
                // The mean place of the pixels is that of the dot, but at the edges.
                if left < right {
                    assert_eq!(left as u32 * one + right as u32 * other + 1, 4 * at as u32, "{at}");
                }
            }
        }
    }

    #[test]
    fn a_letter_on_paper_is_the_letter_of_the_screen() {
        for (ch, weight) in [('g', Weight::Regular), ('W', Weight::Bold), ('è', Weight::Regular), ('€', Weight::Bold)] {
            let mut small = [0; SMALL_W * SMALL_H];
            font::rasterize_at(ch, weight, SMALL_H, &mut small);
            let large = cell(ch, weight);
            let ink = |cell: &[u8]| cell.iter().map(|&dot| u64::from(dot)).sum::<u64>();
            // Nine dots for four pixels.
            let (wanted, got) = (ink(&small) * 9 / 4, ink(&large));
            assert!(wanted.abs_diff(got) < wanted / 100, "{ch}: {wanted} {got}");
            assert!(large.iter().all(|&dot| dot == 0 || ink(&small) > 0));
        }
        assert!(cell(' ', Weight::Regular).iter().all(|&dot| dot == 0));
    }

    /// A page is drawn in bands, and text lies across their edges.
    #[test]
    fn text_in_two_bands_is_the_text_in_one() {
        let draw = |top: i32, lines: usize| {
            let mut pixels = vec![0xFF_FFFF; 100 * lines];
            let mut canvas = Canvas::from_slice(&mut pixels, 100, lines, 100);
            assert_eq!(Text::BLACK.draw(&mut canvas, 5, 10 - top, "Ab c"), 5 + 4 * CELL_W);
            pixels
        };
        let whole = draw(0, 70);
        assert_eq!([draw(0, 33), draw(33, 37)].concat(), whole);
        assert!(whole.contains(&0));
        let rows: Vec<bool> = whole.as_chunks::<100>().0.iter().map(|row| row.iter().any(|&pixel| pixel != 0xFF_FFFF)).collect();
        assert!(rows[..10].iter().chain(&rows[58..]).all(|&drawn| !drawn));
    }
}
