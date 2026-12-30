//! A picture on a page of its own: in the middle, as large as there is room inside of the
//! margins, and turned if it lies the one way and the paper the other.
//!
//! The picture stays where it is, however large it is. For each band of the page only the
//! dots of that band are made, from the pixels that are behind them. So a photograph of a hundred
//! megapixels takes no more memory on its way to the paper than a small one.

use alloc::vec;

use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::color::Color;
use duffos_gfx::resize::{self, Part, Source};
use duffos_gfx::view;

use crate::page::Page;

/// What shows where a picture has holes.
const PAPER: Color = Color::hex(0xFF_FFFF);

/// Where a picture is on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Quarters of a turn to the right, less than four.
    turns: u8,
    /// Whether the dots are farther apart than the pixels, across or down.
    is_smaller: bool,
    /// The dots it takes.
    area: Rect,
}

impl Place {
    /// The place of a picture of that size, which whoever looks at it has turned to the right by
    /// so many quarters already.
    pub fn new((width, height): (u32, u32), turns: u8, page: &Page) -> Self {
        let room = page.inside();
        let (width, height) = (width.max(1), height.max(1));
        let seen = if turns.is_multiple_of(2) { (width, height) } else { (height, width) };
        let lies_across = (seen.0 > seen.1) != (room.w > room.h) && seen.0 != seen.1;
        let turns = (turns + u8::from(lies_across)) % 4;
        let (across, down) = if lies_across { (seen.1, seen.0) } else { seen };
        let [wide, high] = [room.w, room.h].map(|side| u64::from(side.max(1).unsigned_abs()));
        let (across, down) = (u64::from(across), u64::from(down));
        // The side that reaches its margin first says how large the other one is, which is a dot
        // at least, also of a picture that is a line.
        let part = |side: u64, of: u64, whole: u64| ((side * of + whole / 2) / whole).max(1);
        let (w, h) = if across * high >= down * wide { (wide, part(down, wide, across)) } else { (part(across, high, down), high) };
        let (w, h) = (w.min(wide) as i32, h.min(high) as i32);
        let area = Rect::new(room.x + (room.w - w) / 2, room.y + (room.h - h) / 2, w, h);
        Self { turns, is_smaller: (w as u64) < across || (h as u64) < down, area }
    }

    /// The dots it takes.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// By how many quarters it is turned to the right on the page.
    pub fn turns(&self) -> u8 {
        self.turns
    }

    /// Draws what of the picture is on a band of the page, which begins at the line `top` of it.
    /// `source` is the picture, not turned. Its colours are multiplied ([`view::multiply`]), and
    /// where it has holes there is white paper.
    pub fn draw(&self, source: Source<'_>, canvas: &mut Canvas<'_>, top: i32) {
        let bounds = canvas.bounds();
        let seen = self.area.intersect(&Rect::new(bounds.x, top, bounds.w, bounds.h));
        if seen.is_empty() {
            return;
        }
        let (across, down) = (seen.w as usize, seen.h as usize);
        let (left, first) = ((seen.x - self.area.x) as u32, (seen.y - self.area.y) as u32);
        let [width, height] = [self.area.w, self.area.h].map(|side| side as u32);
        // Behind it to the right, and below it.
        let (right, last) = (width - left - seen.w as u32, height - first - seen.h as u32);
        // The same part of the picture before it was turned.
        let (whole, wide, (left, first)) = match self.turns {
            0 => ((width, height), across, (left, first)),
            1 => ((height, width), down, (first, right)),
            2 => ((width, height), across, (right, last)),
            _ => ((height, width), down, (last, left)),
        };
        let mut dots = vec![0; across * down];
        let part = Part { pixels: &mut dots, width: wide as u32, left, top: first };
        if self.is_smaller {
            resize::shrunk(source, whole.0, whole.1, part);
        } else {
            resize::bilinear(source, whole.0, whole.1, part);
        }
        view::lay(&mut dots, wide, (0, 0), [PAPER; 2]);
        let (x, y) = (seen.x, seen.y - top);
        if self.turns == 0 {
            canvas.draw_image(x, y, &dots, across);
            return;
        }
        for (row, line) in dots.chunks_exact(wide).enumerate() {
            for (column, &dot) in line.iter().enumerate() {
                let (right, below) = match self.turns {
                    1 => (across - 1 - row, column),
                    2 => (across - 1 - column, down - 1 - row),
                    _ => (row, down - 1 - column),
                };
                canvas.put_pixel(x + right as i32, y + below as i32, dot);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::page::Paper;

    const RED: u32 = 0xFFFF_0000;
    const GREEN: u32 = 0xFF00_FF00;
    const BLUE: u32 = 0xFF00_00FF;
    const YELLOW: u32 = 0xFFFF_FF00;
    const WHITE: u32 = 0x00FF_FFFF;

    /// The page as it is drawn band by band, with so many lines in each.
    fn drawn(place: Place, pixels: &[u32], width: u32, page: &Page, lines: i32) -> Vec<u32> {
        let mut dots = vec![WHITE; (page.width * page.height) as usize];
        for (number, band) in dots.chunks_mut((page.width * lines) as usize).enumerate() {
            let high = band.len() / page.width as usize;
            let mut canvas = Canvas::from_slice(band, page.width as usize, high, page.width as usize);
            place.draw(Source::new(pixels, width), &mut canvas, number as i32 * lines);
        }
        dots
    }

    /// A page small enough to be drawn whole many times.
    fn small() -> Page {
        Page { width: 60, height: 84, margin: 6, paper: Paper::A4 }
    }

    #[test]
    fn a_picture_is_as_large_as_there_is_room_on_any_paper() {
        for paper in Paper::ALL {
            let page = Page::new(paper);
            let room = page.inside();
            for size in [(4000, 3000), (3000, 4000), (640, 480), (500, 500), (1, 1), (12_000, 9_000), (90_000, 3), (3, 90_000), (1, u32::MAX)] {
                for turns in 0..4 {
                    let place = Place::new(size, turns, &page);
                    let area = place.area();
                    assert_eq!(area.intersect(&room), area, "{size:?} {turns}");
                    assert!(area.w == room.w || area.h == room.h, "{size:?} {turns}: {area:?}");
                    // In the middle, up to a dot.
                    assert!(((area.x - room.x) - (room.right() - area.right())).abs() <= 1);
                    assert!(((area.y - room.y) - (room.bottom() - area.bottom())).abs() <= 1);
                    // As high as the paper is, if it is not a square.
                    assert!(size.0 == size.1 || area.h >= area.w, "{size:?} {turns}: {area:?}");
                    // Not distorted, up to half a dot.
                    let (across, down) = if place.turns().is_multiple_of(2) { size } else { (size.1, size.0) };
                    let (one, other) = (area.w as u64 * u64::from(down), area.h as u64 * u64::from(across));
                    assert!(one.abs_diff(other) <= u64::from(across.max(down)), "{size:?} {turns}: {area:?}");
                }
            }
        }
        let on = |paper| Place::new((4000, 3000), 0, &Page::new(paper));
        assert_eq!((on(Paper::A4).turns(), on(Paper::A4).area()), (1, Rect::new(236, 415, 2008, 2677)));
        assert_eq!((on(Paper::Letter).turns(), on(Paper::Letter).area()), (1, Rect::new(236, 264, 2078, 2771)));
    }

    #[test]
    fn it_is_turned_the_way_it_is_seen() {
        let page = small();
        let corners = |turns: u8, size: (u32, u32), pixels: &[u32]| {
            let place = Place::new(size, turns, &page);
            let dots = drawn(place, pixels, size.0, &page, page.height);
            let area = place.area();
            let at = |x: i32, y: i32| dots[(y * page.width + x) as usize] | 0xFF00_0000;
            [at(area.x, area.y), at(area.right() - 1, area.y), at(area.x, area.bottom() - 1), at(area.right() - 1, area.bottom() - 1)]
        };
        // High, so that the paper does not turn it: the left upper corner goes round to the right.
        let high: Vec<u32> = (0..12).flat_map(|row| if row < 6 { [RED, GREEN] } else { [BLUE, YELLOW] }).collect();
        assert_eq!(corners(0, (2, 12), &high), [RED, GREEN, BLUE, YELLOW]);
        assert_eq!(corners(2, (2, 12), &high), [YELLOW, BLUE, GREEN, RED]);
        // Turned by whoever looks at it, and once more by the paper.
        assert_eq!(corners(1, (2, 12), &high), corners(2, (2, 12), &high));
        assert_eq!(corners(3, (2, 12), &high), corners(0, (2, 12), &high));
        let wide: Vec<u32> = [RED, RED, RED, GREEN, GREEN, GREEN, BLUE, BLUE, BLUE, YELLOW, YELLOW, YELLOW].into();
        assert_eq!(corners(0, (6, 2), &wide), [BLUE, RED, YELLOW, GREEN]);
        assert_eq!(corners(1, (6, 2), &wide), [BLUE, RED, YELLOW, GREEN]);
        assert_eq!(corners(3, (6, 2), &wide), [GREEN, YELLOW, RED, BLUE]);
    }

    #[test]
    fn it_does_not_matter_in_which_bands_it_is_drawn() {
        let page = small();
        // Smaller than its place, and larger.
        for (width, height) in [(7, 5), (5, 7), (211, 97), (97, 211), (200, 3)] {
            let pixels: Vec<u32> = (0..width * height).map(|index: u32| index.wrapping_mul(0x9E37_79B1)).collect();
            let mut pixels = pixels;
            view::multiply(&mut pixels);
            for turns in 0..4 {
                let place = Place::new((width, height), turns, &page);
                let whole = drawn(place, &pixels, width, &page, page.height);
                for lines in [1, 7, 32, 83] {
                    assert!(drawn(place, &pixels, width, &page, lines) == whole, "{width}x{height}, turned by {turns}, {lines} lines");
                }
                // Nothing is drawn outside of its place.
                let area = place.area();
                let outside = whole.iter().enumerate().filter(|&(at, _)| !area.contains(at as i32 % page.width, at as i32 / page.width));
                assert!(outside.map(|(_, &dot)| dot).all(|dot| dot == WHITE));
            }
        }
    }

    #[test]
    fn holes_are_white_paper() {
        let page = small();
        // What cannot be seen has a colour as well. Each of them is nine dots high.
        let mut pixels = vec![0x0012_3456, 0x0012_3456, 0x0012_3456, 0x8000_0000, 0xFF00_0000, 0xFF00_0000, 0xFF00_0000, 0];
        view::multiply(&mut pixels);
        let place = Place::new((1, 8), 0, &page);
        let dots = drawn(place, &pixels, 1, &page, 32);
        let middle_of = |pixel: i32| dots[((place.area().y + 9 * pixel + 4) * page.width + page.width / 2) as usize];
        assert_eq!([0, 1, 3, 5, 7].map(middle_of), [WHITE, WHITE, 0x007F_7F7F, 0, WHITE]);
    }
}
