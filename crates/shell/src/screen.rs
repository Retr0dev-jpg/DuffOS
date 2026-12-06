//! The text shown in the command prompt window.
//!
//! A [`Screen`] keeps the output of the commands as rows of characters,
//! wrapped at the width of the window, and the line that is being typed. It
//! knows nothing about pixels: the window asks it which character belongs in
//! each cell of its grid and where the cursor is.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// Rows of output that are kept for scrolling back.
pub const MAX_ROWS: usize = 1000;
/// Distance between tab stops, in columns.
const TAB_WIDTH: usize = 8;

/// The contents of a text window.
pub struct Screen {
    columns: usize,
    rows: usize,
    /// The output, oldest row first, each row at most `columns` long. Never
    /// empty: the last row is the one the next character goes to.
    lines: VecDeque<Vec<char>>,
    /// The line being typed. It is shown right after the last row of output
    /// (which holds the prompt) and wraps like output does.
    input: Vec<char>,
    /// Position of the cursor inside `input`.
    cursor: usize,
    /// Whether the line being typed and its cursor are shown.
    input_shown: bool,
    /// How many rows the view is scrolled back from the end.
    scroll: usize,
}

impl Screen {
    /// An empty screen of the given size. Both sizes are at least one.
    pub fn new(columns: usize, rows: usize) -> Self {
        let mut lines = VecDeque::new();
        lines.push_back(Vec::new());
        Self {
            columns: columns.max(1),
            rows: rows.max(1),
            lines,
            input: Vec::new(),
            cursor: 0,
            input_shown: false,
            scroll: 0,
        }
    }

    /// Width of the grid in characters.
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// Height of the grid in characters.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The row that the next character of output goes to.
    fn open_row(&mut self) -> &mut Vec<char> {
        // `lines` is never empty; see the field documentation.
        let last = self.lines.len() - 1;
        &mut self.lines[last]
    }

    fn start_row(&mut self) {
        self.lines.push_back(Vec::new());
        if self.lines.len() > MAX_ROWS {
            self.lines.pop_front();
        }
    }

    fn put(&mut self, ch: char) {
        // A full row is only left when something more arrives, so that a
        // line of exactly the window's width is not followed by a blank row.
        if self.open_row().len() == self.columns {
            self.start_row();
        }
        self.open_row().push(ch);
    }

    /// Adds output at the end. `\n` starts a new row, a tab moves to the
    /// next tab stop, carriage returns are dropped (they come from files
    /// with CR LF line ends) and other control characters show as `?`.
    pub fn write(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' => self.start_row(),
                '\r' => {}
                '\t' => {
                    if self.open_row().len() == self.columns {
                        self.start_row();
                    }
                    let column = self.open_row().len();
                    let stop = ((column / TAB_WIDTH + 1) * TAB_WIDTH).min(self.columns);
                    for _ in column..stop {
                        self.put(' ');
                    }
                }
                ch if ch.is_control() => self.put('?'),
                ch => self.put(ch),
            }
        }
        self.scroll = 0;
    }

    /// Removes all output, including what could be scrolled back to.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.lines.push_back(Vec::new());
        self.scroll = 0;
    }

    /// Shows `text` as the line being typed, with the cursor in front of its
    /// character number `cursor`.
    pub fn set_input(&mut self, text: &str, cursor: usize) {
        self.input.clear();
        self.input.extend(text.chars());
        self.cursor = cursor.min(self.input.len());
        self.input_shown = true;
        self.scroll = 0;
    }

    /// Ends the typing: the line becomes output and a new row starts.
    pub fn end_input(&mut self) {
        let input = core::mem::take(&mut self.input);
        if self.input_shown {
            for ch in input {
                self.put(ch);
            }
        }
        self.start_row();
        self.cursor = 0;
        self.input_shown = false;
        self.scroll = 0;
    }

    /// Number of characters on the last row of output and, if it is shown,
    /// the line being typed.
    fn tail_length(&self) -> usize {
        let output = self.lines.back().map_or(0, Vec::len);
        if self.input_shown { output + self.input.len() } else { output }
    }

    /// Number of grid rows the tail takes (see [`Self::tail_length`]).
    fn tail_rows(&self) -> usize {
        if self.input_shown {
            // The cursor can stand behind the last character, which needs a
            // cell of its own.
            self.tail_length() / self.columns + 1
        } else {
            self.tail_length().div_ceil(self.columns).max(1)
        }
    }

    /// Number of rows that everything takes together.
    fn total_rows(&self) -> usize {
        self.lines.len() - 1 + self.tail_rows()
    }

    /// How far the view can be scrolled back.
    fn max_scroll(&self) -> usize {
        self.total_rows().saturating_sub(self.rows)
    }

    /// The row of the whole text that is shown in the first row of the grid.
    fn first_shown(&self) -> usize {
        self.max_scroll() - self.scroll.min(self.max_scroll())
    }

    /// Scrolls the view by `rows`; positive numbers go back to older output.
    pub fn scroll_by(&mut self, rows: isize) {
        let target = self.scroll.saturating_add_signed(rows);
        self.scroll = target.min(self.max_scroll());
    }

    /// Scrolls by whole pages (one row less than the window is high, so that
    /// one row stays in sight); positive numbers go back to older output.
    pub fn scroll_pages(&mut self, pages: isize) {
        let page = (self.rows - 1).max(1) as isize;
        self.scroll_by(pages.saturating_mul(page));
    }

    /// Whether the view shows older output instead of the end.
    pub fn is_scrolled(&self) -> bool {
        self.scroll.min(self.max_scroll()) != 0
    }

    /// The character in a cell of the grid; a blank if there is none.
    pub fn cell(&self, row: usize, column: usize) -> char {
        if row >= self.rows || column >= self.columns {
            return ' ';
        }
        let row = self.first_shown() + row;
        let whole_rows = self.lines.len() - 1;
        if row < whole_rows {
            return self.lines[row].get(column).copied().unwrap_or(' ');
        }
        // Inside the tail: the last row of output, continued by the input.
        let index = (row - whole_rows) * self.columns + column;
        let output = &self.lines[whole_rows];
        match output.get(index) {
            Some(ch) => *ch,
            None if self.input_shown => self.input.get(index - output.len()).copied().unwrap_or(' '),
            None => ' ',
        }
    }

    /// Where the cursor is on the grid, as (row, column). `None` if nothing
    /// is being typed or the view is scrolled away from it.
    pub fn cursor(&self) -> Option<(usize, usize)> {
        if !self.input_shown {
            return None;
        }
        let whole_rows = self.lines.len() - 1;
        let position = self.lines[whole_rows].len() + self.cursor;
        let row = (whole_rows + position / self.columns).checked_sub(self.first_shown())?;
        (row < self.rows).then_some((row, position % self.columns))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grid as text, rows separated by `|`, blanks at the ends removed.
    fn shown(screen: &Screen) -> String {
        let rows: Vec<String> = (0..screen.rows())
            .map(|row| {
                let text: String = (0..screen.columns()).map(|column| screen.cell(row, column)).collect();
                text.trim_end().to_string()
            })
            .collect();
        rows.join("|")
    }

    #[test]
    fn output_fills_rows_from_the_top() {
        let mut screen = Screen::new(10, 4);
        assert_eq!(shown(&screen), "|||");
        screen.write("one\ntwo");
        assert_eq!(shown(&screen), "one|two||");
        screen.write("!\n");
        assert_eq!(shown(&screen), "one|two!||");
        // The row for the next output is always in sight, so the oldest row
        // leaves as soon as that one is needed.
        screen.write("\nfour\n");
        assert_eq!(shown(&screen), "two!||four|");
        screen.write("five");
        assert_eq!(shown(&screen), "two!||four|five");
        assert_eq!(screen.cursor(), None);
    }

    #[test]
    fn long_lines_wrap() {
        let mut screen = Screen::new(5, 4);
        screen.write("abcdefghijkl");
        assert_eq!(shown(&screen), "abcde|fghij|kl|");
        // A line of exactly the width is not followed by a blank row.
        let mut screen = Screen::new(5, 4);
        screen.write("12345\nab\n");
        assert_eq!(shown(&screen), "12345|ab||");
        screen.write("12345");
        assert_eq!(shown(&screen), "12345|ab|12345|");
        screen.write("6");
        assert_eq!(shown(&screen), "12345|ab|12345|6");
    }

    #[test]
    fn tabs_and_control_characters() {
        let mut screen = Screen::new(30, 3);
        screen.write("a\tb\t\tc\n");
        assert_eq!(shown(&screen), "a       b               c||");
        // The last tab stop of a row is its end.
        let mut screen = Screen::new(20, 3);
        screen.write("a\tb\t\tc\n");
        assert_eq!(shown(&screen), "a       b|c|");
        let mut screen = Screen::new(20, 3);
        screen.write("dos line\r\nnext\u{7}\u{0}\u{1b}!\n");
        assert_eq!(shown(&screen), "dos line|next???!|");
        // A tab never goes beyond the row it starts on.
        let mut screen = Screen::new(10, 3);
        screen.write("123456789\tx");
        assert_eq!(shown(&screen), "123456789|x|");
        let mut screen = Screen::new(10, 3);
        screen.write("1234567890\tx");
        assert_eq!(shown(&screen), "1234567890|        x|");
    }

    #[test]
    fn the_typed_line_follows_the_prompt() {
        let mut screen = Screen::new(10, 4);
        screen.write("out\n/> ");
        screen.set_input("", 0);
        assert_eq!(shown(&screen), "out|/>||");
        assert_eq!(screen.cursor(), Some((1, 3)));
        screen.set_input("ls", 2);
        assert_eq!(shown(&screen), "out|/> ls||");
        assert_eq!(screen.cursor(), Some((1, 5)));
        screen.set_input("ls", 0);
        assert_eq!(screen.cursor(), Some((1, 3)));
        // A cursor position beyond the text is pulled back.
        screen.set_input("ls", 99);
        assert_eq!(screen.cursor(), Some((1, 5)));

        // The line wraps; the cursor behind a full row stands on the next.
        screen.set_input("1234567", 7);
        assert_eq!(shown(&screen), "out|/> 1234567||");
        assert_eq!(screen.cursor(), Some((2, 0)));
        screen.set_input("12345678901234567", 8);
        assert_eq!(shown(&screen), "out|/> 1234567|8901234567|");
        assert_eq!(screen.cursor(), Some((2, 1)));
        assert_eq!(screen.cursor().map(|(row, _)| row), Some(2));
        screen.set_input("12345678901234567", 17);
        assert_eq!(screen.cursor(), Some((3, 0)));

        // Ending the input turns it into output.
        screen.set_input("echo hi", 3);
        screen.end_input();
        assert_eq!(shown(&screen), "out|/> echo hi||");
        assert_eq!(screen.cursor(), None);
        screen.write("hi\n/> ");
        screen.set_input("", 0);
        assert_eq!(shown(&screen), "out|/> echo hi|hi|/>");
        assert_eq!(screen.cursor(), Some((3, 3)));
    }

    #[test]
    fn typing_at_the_bottom_scrolls() {
        let mut screen = Screen::new(6, 3);
        screen.write("a\nb\n> ");
        screen.set_input("", 0);
        assert_eq!(shown(&screen), "a|b|>");
        screen.set_input("1234", 4);
        // The cursor needs the next row.
        assert_eq!(shown(&screen), "b|> 1234|");
        assert_eq!(screen.cursor(), Some((2, 0)));
        screen.set_input("12345", 5);
        assert_eq!(shown(&screen), "b|> 1234|5");
        assert_eq!(screen.cursor(), Some((2, 1)));
        screen.set_input("123", 3);
        assert_eq!(shown(&screen), "a|b|> 123");
        // Hidden again while a command runs.
        screen.end_input();
        assert_eq!(shown(&screen), "b|> 123|");
    }

    #[test]
    fn scrolling_back_and_forth() {
        let mut screen = Screen::new(8, 3);
        for number in 0..10 {
            screen.write(&format!("row {number}\n"));
        }
        assert_eq!(shown(&screen), "row 8|row 9|");
        assert!(!screen.is_scrolled());
        screen.scroll_by(1);
        assert_eq!(shown(&screen), "row 7|row 8|row 9");
        assert!(screen.is_scrolled());
        screen.scroll_pages(1);
        assert_eq!(shown(&screen), "row 5|row 6|row 7");
        screen.scroll_by(1000);
        assert_eq!(shown(&screen), "row 0|row 1|row 2");
        screen.scroll_by(isize::MAX);
        assert_eq!(shown(&screen), "row 0|row 1|row 2");
        screen.scroll_pages(-1);
        assert_eq!(shown(&screen), "row 2|row 3|row 4");
        screen.scroll_by(isize::MIN);
        assert_eq!(shown(&screen), "row 8|row 9|");
        assert!(!screen.is_scrolled());

        // The cursor is only reported while it is in sight.
        screen.write("> ");
        screen.set_input("x", 1);
        assert_eq!(screen.cursor(), Some((2, 3)));
        screen.scroll_by(1);
        assert_eq!(screen.cursor(), None);
        screen.scroll_by(-1);
        assert_eq!(screen.cursor(), Some((2, 3)));
        // New output and typing bring the end back into view.
        screen.scroll_by(5);
        screen.set_input("xy", 2);
        assert_eq!(shown(&screen), "row 8|row 9|> xy");
        screen.scroll_by(5);
        screen.end_input();
        screen.scroll_by(5);
        screen.write("done\n");
        assert_eq!(shown(&screen), "> xy|done|");
    }

    #[test]
    fn a_short_text_cannot_be_scrolled() {
        let mut screen = Screen::new(8, 5);
        screen.write("a\nb\n");
        screen.scroll_by(3);
        screen.scroll_pages(2);
        assert!(!screen.is_scrolled());
        assert_eq!(shown(&screen), "a|b|||");
    }

    #[test]
    fn old_output_is_dropped() {
        let mut screen = Screen::new(12, 4);
        for number in 0..MAX_ROWS + 500 {
            screen.write(&format!("row {number}\n"));
        }
        screen.scroll_by(isize::MAX);
        // MAX_ROWS rows are kept, the last of them the open one.
        assert_eq!(shown(&screen), "row 501|row 502|row 503|row 504");
        screen.scroll_by(isize::MIN);
        assert_eq!(shown(&screen), format!("row {}|row {}|row {}|", MAX_ROWS + 497, MAX_ROWS + 498, MAX_ROWS + 499));
    }

    #[test]
    fn clear_removes_everything() {
        let mut screen = Screen::new(8, 3);
        for number in 0..10 {
            screen.write(&format!("row {number}\n"));
        }
        screen.scroll_by(2);
        screen.clear();
        assert_eq!(shown(&screen), "||");
        screen.scroll_by(5);
        assert!(!screen.is_scrolled());
        screen.write("/> ");
        screen.set_input("", 0);
        assert_eq!(shown(&screen), "/>||");
        assert_eq!(screen.cursor(), Some((0, 3)));
    }

    #[test]
    fn degenerate_sizes_work() {
        let mut screen = Screen::new(0, 0);
        assert_eq!((screen.columns(), screen.rows()), (1, 1));
        screen.write("ab\tc\n\n");
        // One cell: it shows the end of the typed line, where the cursor is.
        screen.set_input("xyz", 3);
        assert_eq!(screen.cursor(), Some((0, 0)));
        assert_eq!(screen.cell(0, 0), ' ');
        screen.scroll_by(1);
        assert_eq!(screen.cell(0, 0), 'z');
        assert_eq!(screen.cursor(), None);
        screen.scroll_pages(1);
        assert_eq!(screen.cell(0, 0), 'y');
        screen.scroll_by(-7);
        screen.end_input();
        assert_eq!(screen.cell(0, 0), ' ');
        // Cells outside of the grid are blank.
        assert_eq!(screen.cell(5, 5), ' ');
        let mut wide = Screen::new(3, 2);
        wide.write("\u{e9}\u{2014}\u{1f600}");
        assert_eq!(shown(&wide), "\u{e9}\u{2014}\u{1f600}|");
    }
}
