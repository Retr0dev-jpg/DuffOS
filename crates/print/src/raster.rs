//! From what a program has drawn to the dots of a page.
//!
//! A page is drawn in bands ([`Band`]), each of which becomes lines of bytes, grey
//! or in colour. Where a printer wants something else, the lines are changed one
//! by one: other dots to the inch or no colours ([`Fit`]), or only black and white
//! ([`Dots`]).

use alloc::vec;
use alloc::vec::Vec;
use core::mem;

use duffos_gfx::canvas::Canvas;
use duffos_gfx::color::{self, Color};

use crate::page::{BAND_LINES, Colours, Page, Shape};

/// White, in the layout of the pixels that are drawn.
const WHITE: Color = Color::hex(0xFF_FFFF);

/// The picture a part of a page is drawn on.
pub struct Band {
    pixels: Vec<u32>,
    width: usize,
}

impl Band {
    /// Room for any of the bands of a page.
    pub fn new(page: &Page) -> Self {
        let width = page.width as usize;
        Self { pixels: vec![0; width * BAND_LINES as usize], width }
    }

    /// White paper with that many lines, [`BAND_LINES`] at the most.
    ///
    /// It begins at its own line 0. Whoever draws moves what is on the page up by
    /// the place of the band ([`Page::bands`]). `Painter::with_origin` does that.
    pub fn canvas(&mut self, lines: i32) -> Canvas<'_> {
        let lines = lines.clamp(0, BAND_LINES) as usize;
        let mut canvas = Canvas::from_slice(&mut self.pixels, self.width, lines, self.width);
        canvas.clear(WHITE.to_native());
        canvas
    }

    /// What was drawn on the first `lines` lines, as bytes.
    pub fn lines(&self, lines: i32, colours: Colours, out: &mut Vec<u8>) {
        let lines = lines.clamp(0, BAND_LINES) as usize;
        let layout = color::layout();
        // Nearly every pixel is like the one before it.
        let mut before = WHITE.to_native();
        let mut rgb = [0xFF; 3];
        let mut grey = 0xFF;
        out.reserve(lines * self.width * colours.bytes());
        for &pixel in &self.pixels[..lines * self.width] {
            if pixel != before {
                before = pixel;
                rgb = layout.decode(pixel).rgb().into();
                grey = brightness(rgb);
            }
            match colours {
                Colours::Grey => out.push(grey),
                Colours::Rgb => out.extend(rgb),
            }
        }
    }
}

/// How bright a colour is to the eye, which sees green best and blue worst.
fn brightness([red, green, blue]: [u8; 3]) -> u8 {
    ((299 * u32::from(red) + 587 * u32::from(green) + 114 * u32::from(blue) + 500) / 1000) as u8
}

/// Lines of one [`Shape`] as those of another: with other colours, or with more or
/// fewer dots to the inch.
///
/// A dot of the new page has the mean of what it lies over. So a page is as bright
/// as it was, and no thin line is lost.
pub struct Fit {
    from: Shape,
    to: Shape,
    /// The old line in the new colours.
    coloured: Vec<u8>,
    /// The same in the new width. Each number is `from.width` times too large.
    wide: Vec<u32>,
    /// What there is of the next new line. Each number is `from.height` times larger
    /// still.
    sums: Vec<u64>,
    /// How many old lines there were.
    lines: u32,
}

impl Fit {
    pub fn new(from: Shape, to: Shape) -> Self {
        let numbers = to.line_bytes();
        Self { from, to, coloured: Vec::new(), wide: vec![0; numbers], sums: vec![0; numbers], lines: 0 }
    }

    /// Takes the next line of the old page, and adds to `out` the lines of the new
    /// one that are finished with it: none, one or several.
    pub fn line(&mut self, line: &[u8], out: &mut Vec<u8>) {
        let (from, to) = (self.from, self.to);
        self.coloured.clear();
        match (from.colours, to.colours) {
            (Colours::Rgb, Colours::Grey) => self.coloured.extend(line.as_chunks::<3>().0.iter().map(|&rgb| brightness(rgb))),
            (Colours::Grey, Colours::Rgb) => self.coloured.extend(line.iter().flat_map(|&grey| [grey; 3])),
            _ => self.coloured.extend(line),
        }
        if (from.width, from.height) == (to.width, to.height) {
            out.append(&mut self.coloured);
            return;
        }

        self.wide.fill(0);
        let bytes = to.colours.bytes();
        for (old, dot) in (0..from.width).zip(self.coloured.chunks_exact(bytes)) {
            for (new, share) in shares(old, from.width, to.width) {
                for (sum, &number) in self.wide[new * bytes..].iter_mut().zip(dot) {
                    *sum += u32::from(number) * share;
                }
            }
        }
        let whole = u64::from(from.width) * u64::from(from.height);
        for (new, share) in shares(self.lines, from.height, to.height) {
            for (sum, &number) in self.sums.iter_mut().zip(&self.wide) {
                *sum += u64::from(number) * u64::from(share);
            }
            // Nothing below this line lies under the new one any more.
            if u64::from(self.lines + 1) * u64::from(to.height) >= (new as u64 + 1) * u64::from(from.height) {
                out.extend(self.sums.iter().map(|sum| ((sum + whole / 2) / whole) as u8));
                self.sums.fill(0);
            }
        }
        self.lines += 1;
    }
}

/// Of `from` dots side by side, that are to be `to` dots on the same way: which of the
/// new ones the old one with the number `old` lies over, and with how much of it. A
/// new one gets `from` shares altogether, and an old one gives `to`.
fn shares(old: u32, from: u32, to: u32) -> impl Iterator<Item = (usize, u32)> {
    let (from, to) = (u64::from(from), u64::from(to));
    let (left, right) = (u64::from(old) * to, (u64::from(old) + 1) * to);
    (left / from..right.div_ceil(from)).map(move |new| (new as usize, (right.min((new + 1) * from) - left.max(new * from)) as u32))
}

/// Grey as black dots on white paper.
///
/// A dot is black or it is not; what it is too dark or too bright by then, its
/// neighbours to the right and below are to make up for, in the shares Floyd and
/// Steinberg have given them. Every other line goes from right to left, or the dots
/// of a plain grey would stand in slanting rows. Nothing is lost on the way: a page
/// has as much black as it had grey, but for what the last line has left over.
pub struct Dots {
    /// What the dots of the next line have to make up for, in sixteenths. There is
    /// a place more at each end, so that no dot is at an edge.
    owed: Vec<i32>,
    below: Vec<i32>,
    leftwards: bool,
}

impl Dots {
    pub fn new(width: usize) -> Self {
        Self { owed: vec![0; width + 2], below: vec![0; width + 2], leftwards: false }
    }

    /// Adds the next line to `out`: a bit for each dot, black if it is set, the
    /// first in the highest bit of the first byte.
    pub fn line(&mut self, grey: &[u8], out: &mut Vec<u8>) {
        let width = grey.len().min(self.owed.len() - 2);
        let start = out.len();
        out.resize(start + width.div_ceil(8), 0);
        let bits = &mut out[start..];
        // From here on places count from 1. `ahead` is what the last dot has left
        // for this one.
        let mut ahead = 0;
        for step in 1..=width {
            let (at, behind) = if self.leftwards { (width + 1 - step, width + 2 - step) } else { (step, step - 1) };
            let wanted = i32::from(grey[at - 1]) * 16 + self.owed[at] + ahead;
            let black = wanted < 128 * 16;
            if black {
                bits[(at - 1) / 8] |= 0x80 >> ((at - 1) % 8);
            }
            let left = if black { wanted } else { wanted - 255 * 16 };
            // The place in front of this dot, seen the way the line goes.
            let front = if self.leftwards { at - 1 } else { at + 1 };
            // Seven, three and one of sixteen parts, and what rounding leaves
            // goes with the five.
            ahead = left * 7 / 16;
            let (last, next) = (left * 3 / 16, left / 16);
            self.below[behind] += last;
            self.below[front] += next;
            self.below[at] += left - ahead - last - next;
        }
        if width > 0 {
            // What would fall off the paper goes to the dot at the edge.
            let end = if self.leftwards { 1 } else { width };
            self.below[end] += ahead;
            self.below[1] += self.below[0];
            self.below[width] += self.below[width + 1];
        }
        mem::swap(&mut self.owed, &mut self.below);
        self.below.fill(0);
        self.leftwards = !self.leftwards;
    }
}

#[cfg(test)]
mod tests {
    use duffos_gfx::canvas::Rect;

    use super::*;
    use crate::page::Paper;

    fn shape(width: u32, height: u32, colours: Colours) -> Shape {
        Shape { width, height, dpi: 300, colours, paper: Paper::A4 }
    }

    fn fit(from: Shape, to: Shape, page: &[u8]) -> Vec<u8> {
        let (mut fit, mut out) = (Fit::new(from, to), Vec::new());
        page.chunks_exact(from.line_bytes()).for_each(|line| fit.line(line, &mut out));
        out
    }

    /// Numbers that look as if they were random, always the same.
    fn noise(count: usize) -> Vec<u8> {
        let mut state = 0x2545_F491u32;
        (0..count)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect()
    }

    #[test]
    fn a_band_is_white_until_something_is_drawn() {
        let page = Page { width: 5, height: 300, margin: 0, paper: Paper::A4 };
        assert_eq!(page.bands().collect::<Vec<_>>(), [(0, 256), (256, 44)]);
        let mut band = Band::new(&page);
        band.canvas(256).clear(Color::hex(0).to_native());
        let mut canvas = band.canvas(2);
        assert_eq!(canvas.bounds(), Rect::new(0, 0, 5, 2));
        canvas.put_pixel(1, 0, Color::hex(0xFF_0000).to_native());
        canvas.put_pixel(2, 0, Color::hex(0x00_FF00).to_native());
        canvas.put_pixel(4, 1, Color::hex(0x10_2030).to_native());
        let (mut grey, mut rgb) = (Vec::new(), Vec::new());
        band.lines(2, Colours::Grey, &mut grey);
        band.lines(2, Colours::Rgb, &mut rgb);
        assert_eq!(grey, [255, 76, 150, 255, 255, 255, 255, 255, 255, 29]);
        assert_eq!(rgb[3..9], [255, 0, 0, 0, 255, 0]);
        assert_eq!(rgb[27..], [0x10, 0x20, 0x30]);
        assert_eq!(rgb.iter().filter(|&&byte| byte == 255).count(), 7 * 3 + 2);
    }

    #[test]
    fn colours_become_grey_and_grey_can_be_in_colour() {
        let (grey, rgb) = (shape(2, 1, Colours::Grey), shape(2, 1, Colours::Rgb));
        assert_eq!(fit(rgb, grey, &[255, 255, 255, 0, 0, 255]), [255, 29]);
        assert_eq!(fit(grey, rgb, &[9, 200]), [9, 9, 9, 200, 200, 200]);
        assert_eq!(fit(rgb, rgb, &[1, 2, 3, 4, 5, 6]), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn a_page_is_fitted_to_other_dots() {
        let small = shape(2, 2, Colours::Grey);
        // Twice as fine is every dot four times.
        assert_eq!(fit(small, shape(4, 4, Colours::Grey), &[1, 2, 3, 4]), [1, 1, 2, 2, 1, 1, 2, 2, 3, 3, 4, 4, 3, 3, 4, 4]);
        // Half as fine is the mean, here of 0, 100, 200 and 201.
        assert_eq!(fit(small, shape(1, 1, Colours::Grey), &[0, 100, 200, 201]), [125]);
        // Three for two: the one in the middle has half of each.
        assert_eq!(fit(shape(2, 1, Colours::Rgb), shape(3, 1, Colours::Rgb), &[0, 10, 20, 100, 110, 120]), [0, 10, 20, 50, 60, 70, 100, 110, 120]);
    }

    #[test]
    fn a_page_has_all_its_lines_and_its_brightness_at_any_size() {
        for (width, height) in [(1, 1), (7, 5), (40, 64), (47, 53), (48, 64), (80, 128), (200, 31)] {
            for colours in [Colours::Grey, Colours::Rgb] {
                let (from, to) = (shape(40, 64, colours), shape(width, height, colours));
                let page = noise(from.line_bytes() * 64);
                let fitted = fit(from, to, &page);
                assert_eq!(fitted.len(), to.line_bytes() * height as usize);
                let mean = |page: &[u8]| page.iter().map(|&byte| f64::from(byte)).sum::<f64>() / page.len() as f64;
                assert!((mean(&page) - mean(&fitted)).abs() < 0.51, "{width} x {height}");
                // What is plain stays so.
                for value in [0, 1, 128, 255] {
                    assert!(fit(from, to, &vec![value; page.len()]).iter().all(|&byte| byte == value));
                }
            }
        }
    }

    /// As much black as there was grey: what is not on the paper is what the last line
    /// has left over.
    #[test]
    fn no_grey_is_lost_among_the_dots() {
        for width in [1, 2, 7, 8, 9, 250] {
            for lines in [1, 2, 63] {
                let pages = [noise(width * lines), vec![128; width * lines], vec![1; width * lines], vec![254; width * lines]];
                for page in pages {
                    let (mut dots, mut out) = (Dots::new(width), Vec::new());
                    page.chunks_exact(width).for_each(|line| dots.line(line, &mut out));
                    assert_eq!(out.len(), width.div_ceil(8) * lines);
                    let black: u32 = out.iter().map(|byte| byte.count_ones()).sum();
                    let grey: i64 = page.iter().map(|&byte| i64::from(byte)).sum();
                    let white = i64::from((width * lines) as u32 - black) * 255;
                    let left: i64 = dots.owed[1..=width].iter().map(|&owed| i64::from(owed)).sum();
                    assert_eq!((grey - white) * 16, left);
                    assert!(dots.owed[1..=width].iter().all(|owed| owed.abs() <= 2 * 255 * 16));
                }
            }
        }
    }

    #[test]
    fn black_and_white_stay_what_they_are() {
        for width in [1, 8, 13] {
            let (mut dots, mut out) = (Dots::new(width), Vec::new());
            for grey in [0, 255, 255, 0] {
                dots.line(&vec![grey; width], &mut out);
            }
            let black = |at: usize| if at < width { 0x80 >> (at % 8) } else { 0 };
            let full: Vec<u8> = (0..width.div_ceil(8)).map(|byte| (0..8).map(|bit| black(byte * 8 + bit)).sum()).collect();
            let none = vec![0; full.len()];
            assert_eq!(out, [full.clone(), none.clone(), none, full].concat());
        }
    }

    #[test]
    fn a_plain_grey_has_its_dots_spread_evenly() {
        let (mut dots, mut out) = (Dots::new(64), Vec::new());
        (0..64).for_each(|_| dots.line(&[191; 64], &mut out));
        // A quarter of the dots is black, in every corner of the page too.
        for (top, left) in [(0, 0), (0, 4), (32, 0), (32, 4), (16, 2)] {
            let black: u32 = (0..32).flat_map(|line| &out[(top + line) * 8 + left..][..4]).map(|byte| byte.count_ones()).sum();
            assert!((240..=275).contains(&black), "{black} at {top}, {left}");
        }
    }
}
