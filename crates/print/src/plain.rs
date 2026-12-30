//! A plain text on paper: which line stands on which page, and how it looks there.
//!
//! A line that is wider than the paper goes on below, from a blank on where there is
//! one. In the upper margin of every page there are the name of the text and the
//! number of the page.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_gfx::canvas::Canvas;
use duffos_gfx::color::Color;
use duffos_gfx::font::Weight;
use duffos_text::{TAB_WIDTH, joined, signs, width as cells_of};

use crate::page::Page;
use crate::text::{CELL_H, CELL_W, Text};

/// The name and the number are there for whoever has mixed up the pages, and out of the
/// way of whoever reads them.
const HEADING: Text = Text { weight: Weight::Regular, color: Color::hex(0x60_6060) };
/// What stands for the rest of a name that is too long.
const DOTS: &str = "...";

/// A text, laid out for one kind of paper.
pub struct Plain {
    text: String,
    page: Page,
    columns: usize,
    rows: usize,
    /// Where in the text each page begins.
    starts: Vec<usize>,
}

impl Plain {
    pub fn new(text: String, page: Page) -> Self {
        let (columns, rows) = Text::room(&page);
        let (columns, rows) = (columns.max(1), rows.max(1));
        // A text of nothing is one white page.
        let mut starts = Vec::from([0]);
        let (mut at, mut row) = (0, 0);
        while at < text.len() {
            if row == rows {
                starts.push(at);
                row = 0;
            }
            at += next_row(&text[at..], columns, None);
            row += 1;
        }
        Self { text, page, columns, rows, starts }
    }

    /// How many pages there are: one at least.
    pub fn pages(&self) -> usize {
        self.starts.len()
    }

    /// What stands on a page, counted from 0, line by line. Tabs are the blanks they
    /// stand for.
    pub fn rows(&self, number: usize) -> impl Iterator<Item = String> {
        let mut at = self.starts.get(number).copied().unwrap_or(self.text.len());
        (0..self.rows).map_while(move |_| {
            let rest = self.text.get(at..).filter(|rest| !rest.is_empty())?;
            let mut shown = String::new();
            at += next_row(rest, self.columns, Some(&mut shown));
            Some(shown)
        })
    }

    /// Draws the part of a page that is on `canvas`, whose first line is the line `top`
    /// of the page ([`Page::bands`]). `name` is what the text is called.
    pub fn draw(&self, number: usize, name: &str, canvas: &mut Canvas<'_>, top: i32) {
        let Page { width, margin, .. } = self.page;
        let above = (margin - CELL_H) / 2 - top;
        if above + CELL_H > 0 {
            let count = alloc::format!("{} / {}", number + 1, self.pages());
            let count_x = width - margin - cells_of(&count) as i32 * CELL_W;
            let room = ((count_x - margin) / CELL_W - 2).max(0) as usize;
            HEADING.draw(canvas, margin, above, &shortened(name, room));
            HEADING.draw(canvas, count_x, above, &count);
        }
        let bottom = canvas.bounds().h;
        for (row, line) in self.rows(number).enumerate() {
            let y = margin + row as i32 * CELL_H - top;
            if y >= bottom {
                break;
            }
            if y + CELL_H > 0 {
                Text::BLACK.draw(canvas, margin, y, &line);
            }
        }
    }
}

/// How many bytes of the text the next row takes, what ends it among them, if it has room
/// for so many signs. `shown` gets what stands in it.
fn next_row(text: &str, columns: usize, mut shown: Option<&mut String>) -> usize {
    let mut cells = 0;
    // The last place where a row can end, if it has to, and what is in it by then.
    let mut blank: Option<(usize, usize)> = None;
    // The blanks in front of the first letter are no such place.
    let mut letters = false;
    let mut before = '\n';
    for (at, ch) in text.char_indices() {
        let next = at + ch.len_utf8();
        // An accent stands on the letter in front of it, and never begins a row.
        if joined(core::mem::replace(&mut before, ch), ch).is_some() {
            if let Some(shown) = shown.as_deref_mut() {
                shown.push(ch);
            }
            continue;
        }
        match ch {
            '\n' => return next,
            // Half of the end of a line in many a file.
            '\r' if text[next..].starts_with('\n') => return next + 1,
            _ => {}
        }
        let width = if ch == '\t' { TAB_WIDTH - cells % TAB_WIDTH } else { 1 };
        let is_blank = matches!(ch, ' ' | '\t');
        if cells + width > columns {
            if is_blank {
                // It would be the first of the next row, where nobody misses it. So
                // would those behind it.
                let after = text[at..].trim_start_matches([' ', '\t']);
                let after = after.strip_prefix("\r\n").or(after.strip_prefix('\n')).unwrap_or(after);
                return text.len() - after.len();
            }
            // A word that is longer than a row is cut where the row ends.
            let Some((end, kept)) = blank else { return at };
            if let Some(shown) = shown {
                shown.truncate(kept);
            }
            return end;
        }
        cells += width;
        if let Some(shown) = shown.as_deref_mut() {
            match ch {
                '\t' => shown.extend(core::iter::repeat_n(' ', width)),
                _ => shown.push(ch),
            }
        }
        if is_blank && letters {
            blank = Some((next, shown.as_deref().map_or(0, |shown| shown.trim_end_matches(' ').len())));
        }
        letters |= !is_blank;
    }
    text.len()
}

/// A name with no more than so many signs.
fn shortened(name: &str, room: usize) -> String {
    if cells_of(name) <= room {
        return String::from(name);
    }
    let kept = room.saturating_sub(DOTS.len());
    signs(name).take(kept).chain(DOTS.chars()).take(room).collect()
}

#[cfg(test)]
mod tests {
    use std::string::ToString;
    use std::vec;

    use super::*;
    use crate::page::Paper;
    use crate::raster::Band;

    /// The rows of a text with room for ten characters.
    fn rows(text: &str) -> Vec<String> {
        let (mut rows, mut at) = (Vec::new(), 0);
        while at < text.len() {
            let mut shown = String::new();
            let taken = next_row(&text[at..], 10, Some(&mut shown));
            assert_eq!(taken, next_row(&text[at..], 10, None), "{text:?} at {at}");
            assert!(taken > 0 && cells_of(&shown) <= 10, "{text:?} at {at}: {shown:?}");
            at += taken;
            rows.push(shown);
        }
        rows
    }

    #[test]
    fn a_long_line_goes_on_below() {
        assert_eq!(rows("0123456789"), ["0123456789"]);
        assert_eq!(rows("0123456789\n"), ["0123456789"]);
        assert_eq!(rows("0123456789\r\nabc"), ["0123456789", "abc"]);
        assert_eq!(rows("0123456789 abc"), ["0123456789", "abc"]);
        assert_eq!(rows("0123456789  \nabc"), ["0123456789", "abc"]);
        assert_eq!(rows("0123456789abc"), ["0123456789", "abc"]);
        assert_eq!(rows("one two three four"), ["one two", "three four"]);
        // Blanks at the end are seen by nobody, so they may stay.
        assert_eq!(rows("one  two   three"), ["one  two  ", "three"]);
        // The blanks a line begins with do not make a row of their own.
        assert_eq!(rows("    0123456789"), ["    012345", "6789"]);
        assert_eq!(rows("a\tb\tcde fgh"), ["a   b", "cde fgh"]);
        assert_eq!(rows("\n\nè\n"), ["", "", "è"]);
        assert_eq!(rows("àèìòùàèìòùàè"), ["àèìòùàèìòù", "àè"]);
        // An accent that is a character of its own takes no room, and is not parted
        // from its letter.
        assert_eq!(rows("012345678e\u{301}e\u{301} a"), ["012345678e\u{301}", "e\u{301} a"]);
        assert_eq!(rows("perche\u{301} no\tx"), ["perche\u{301} no", "x"]);
    }

    #[test]
    fn nothing_of_a_text_is_lost() {
        let mut state = 7u32;
        for _ in 0..2000 {
            let mut text = String::new();
            for _ in 0..60 {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                text.push(['a', 'b', 'è', ' ', ' ', '\t', '\n', 'c'][(state >> 16) as usize % 8]);
            }
            let letters = |text: &str| text.chars().filter(|ch| !ch.is_whitespace()).collect::<String>();
            assert_eq!(letters(&rows(&text).concat()), letters(&text), "{text:?}");
        }
    }

    #[test]
    fn a_page_begins_where_the_one_before_ends() {
        let text: String = (1..=130).map(|line| std::format!("line {line}\n")).collect();
        let plain = Plain::new(text, Page::new(Paper::A4));
        assert_eq!(plain.pages(), 3);
        let page = |number| plain.rows(number).collect::<Vec<_>>();
        assert_eq!((page(0).len(), page(1).len(), page(2).len(), page(3).len()), (63, 63, 4, 0));
        assert_eq!((page(0)[0].as_str(), page(1)[0].as_str(), page(2)[3].as_str()), ("line 1", "line 64", "line 130"));
        // One that ends with its last row has no white page behind it.
        let full = |lines: usize| Plain::new("x\n".repeat(lines), Page::new(Paper::A4)).pages();
        assert_eq!((full(0), full(1), full(63), full(64), full(126)), (1, 1, 1, 2, 2));
    }

    #[test]
    fn a_page_looks_the_same_in_bands_and_whole() {
        let page = Page::new(Paper::A5);
        let plain = Plain::new("One line of the text.\n".repeat(41), page);
        assert_eq!(plain.pages(), 1);
        // As a whole, on a canvas of its own.
        let (width, height) = (page.width as usize, page.height as usize);
        let white = Color::hex(0xFF_FFFF).to_native();
        let mut whole = vec![white; width * height];
        plain.draw(0, "notes.txt", &mut Canvas::from_slice(&mut whole, width, height, width), 0);
        let mut band = Band::new(&page);
        for (top, lines) in page.bands() {
            let mut canvas = band.canvas(lines);
            plain.draw(0, "notes.txt", &mut canvas, top);
            for y in 0..lines {
                for x in 0..page.width {
                    assert_eq!(canvas.pixel(x, y), Some(whole[(top + y) as usize * width + x as usize]), "{x}, {y} from {top}");
                }
            }
        }
        // Something is in the upper margin, and nothing in the other three.
        let dark = |rows: core::ops::Range<usize>, columns: core::ops::Range<usize>| {
            rows.flat_map(|y| columns.clone().map(move |x| (x, y))).any(|(x, y)| whole[y * width + x] != white)
        };
        let margin = page.margin as usize;
        assert!(dark(0..margin, 0..width) && dark(margin..height - margin, margin..width - margin));
        assert!(!dark(height - margin..height, 0..width) && !dark(0..height, 0..margin) && !dark(0..height, width - margin..width));
    }

    #[test]
    fn a_name_has_room_beside_the_number() {
        assert_eq!(shortened("notes.txt", 9), "notes.txt");
        assert_eq!(shortened("notes.txt", 8), "notes...");
        assert_eq!(shortened("notes.txt", 2), "..");
        assert_eq!(shortened("", 0).to_string(), "");
    }
}
