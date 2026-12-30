//! The text shown in the command prompt window.
//!
//! A [`Screen`] keeps the output of the commands as rows of characters,
//! wrapped at the width of the window, and the line that is being typed. It
//! knows nothing about pixels: the window asks it which character belongs in
//! each cell of its grid and where the cursor is.
//!
//! The grid can change its size: the text is then wrapped again at the new
//! width. A part of the text can be marked as selected, from one
//! [`Position`] to another, and taken out as a string.
//!
//! A letter and an accent that is a character of its own share one cell. Taken
//! out they are two characters again: the name of a file that is copied here
//! has to be its name.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_text::{apart, joined};

/// Rows of output that are kept for scrolling back.
pub const MAX_ROWS: usize = 1000;
/// Distance between tab stops, in columns.
const TAB_WIDTH: usize = 8;

/// A place in the text of a [`Screen`]: a row of everything it holds,
/// counted from the oldest row that is kept, and a column in that row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub row: usize,
    pub column: usize,
}

/// What stands in a cell of the grid, in one number, because there can be a
/// hundred thousand of them: 21 bits for the character that is shown, and one
/// that says that it came as a letter and an accent.
#[derive(Clone, Copy)]
struct Sign(u32);

impl Sign {
    const IN_TWO: u32 = 1 << 31;

    fn new(ch: char) -> Self {
        Self(ch as u32)
    }

    fn shown(self) -> char {
        char::from_u32(self.0 & !Self::IN_TWO).unwrap_or(' ')
    }

    /// The sign with an accent that comes behind it, if that goes onto it.
    fn with(self, accent: char) -> Option<Self> {
        joined(self.shown(), accent).map(|sign| Self(sign as u32 | Self::IN_TWO))
    }

    /// Adds what it came as to a text.
    fn add_to(self, text: &mut String) {
        match apart(self.shown()).filter(|_| self.0 & Self::IN_TWO != 0) {
            Some((letter, accent)) => text.extend([letter, accent]),
            None => text.push(self.shown()),
        }
    }
}

/// Puts an accent onto the last sign of a row. `false` if the character is
/// none, or does not go there: then it is a sign of its own.
fn put_onto_last(row: &mut [Sign], ch: char) -> bool {
    let Some(last) = row.last_mut() else { return false };
    let both = last.with(ch);
    *last = both.unwrap_or(*last);
    both.is_some()
}

/// The contents of a text window.
pub struct Screen {
    columns: usize,
    rows: usize,
    /// The output, oldest row first, each row at most `columns` long. Never
    /// empty: the last row is the one the next character goes to.
    lines: VecDeque<Vec<Sign>>,
    /// For every row of `lines`: whether it goes on where the row before it
    /// ended because that one was full, rather than starting a new line.
    continued: VecDeque<bool>,
    /// The two ends of the selected text: where the selection began and
    /// where it was taken to.
    selection: Option<(Position, Position)>,
    /// The line being typed. It is shown right after the last row of output
    /// (which holds the prompt) and wraps like output does.
    input: Vec<Sign>,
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
        let mut continued = VecDeque::new();
        continued.push_back(false);
        Self {
            columns: columns.max(1),
            rows: rows.max(1),
            lines,
            continued,
            selection: None,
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
    fn open_row(&mut self) -> &mut Vec<Sign> {
        // `lines` is never empty; see the field documentation.
        let last = self.lines.len() - 1;
        &mut self.lines[last]
    }

    /// Starts a new row: one that goes on with the line of the row before
    /// it (`continued`), or the first row of a new line.
    fn start_row(&mut self, continued: bool) {
        self.lines.push_back(Vec::new());
        self.continued.push_back(continued);
        if self.lines.len() > MAX_ROWS {
            self.lines.pop_front();
            self.continued.pop_front();
            // Everything moved up by one row, the selection with it.
            if let Some((anchor, head)) = self.selection.as_mut() {
                for end in [anchor, head] {
                    match end.row.checked_sub(1) {
                        Some(row) => end.row = row,
                        None => end.column = 0,
                    }
                }
            }
        }
    }

    fn put(&mut self, sign: Sign) {
        // A full row is only left when something more arrives, so that a
        // line of exactly the window's width is not followed by a blank row.
        if self.open_row().len() == self.columns {
            self.start_row(true);
        }
        self.open_row().push(sign);
    }

    /// Adds a character of output: an accent goes onto the letter in front of
    /// it, also if that is the last one of a full row.
    fn put_char(&mut self, ch: char) {
        if !put_onto_last(self.open_row(), ch) {
            self.put(Sign::new(ch));
        }
    }

    /// Adds output at the end. `\n` starts a new row, a tab moves to the
    /// next tab stop, carriage returns are dropped (they come from files
    /// with CR LF line ends) and other control characters show as `?`.
    pub fn write(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' => self.start_row(false),
                '\r' => {}
                '\t' => {
                    if self.open_row().len() == self.columns {
                        self.start_row(true);
                    }
                    let column = self.open_row().len();
                    let stop = ((column / TAB_WIDTH + 1) * TAB_WIDTH).min(self.columns);
                    for _ in column..stop {
                        self.put_char(' ');
                    }
                }
                ch if ch.is_control() => self.put_char('?'),
                ch => self.put_char(ch),
            }
        }
        self.scroll = 0;
    }

    /// Removes all output, including what could be scrolled back to.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.lines.push_back(Vec::new());
        self.continued.clear();
        self.continued.push_back(false);
        self.selection = None;
        self.scroll = 0;
    }

    /// Shows `text` as the line being typed, with the cursor in front of its
    /// character number `cursor`.
    pub fn set_input(&mut self, text: &str, cursor: usize) {
        self.input.clear();
        self.cursor = 0;
        for (at, ch) in text.chars().enumerate() {
            if !put_onto_last(&mut self.input, ch) {
                self.input.push(Sign::new(ch));
            }
            if at < cursor {
                self.cursor = self.input.len();
            }
        }
        self.input_shown = true;
        self.scroll = 0;
    }

    /// Ends the typing: the line becomes output and a new row starts.
    pub fn end_input(&mut self) {
        let input = core::mem::take(&mut self.input);
        if self.input_shown {
            for sign in input {
                self.put(sign);
            }
        }
        self.start_row(false);
        self.cursor = 0;
        self.input_shown = false;
        self.scroll = 0;
    }

    /// Ends the typing without a line: what stands there is gone, and output goes on where it was.
    pub fn drop_input(&mut self) {
        self.input.clear();
        self.cursor = 0;
        self.input_shown = false;
        self.scroll = 0;
    }

    /// Takes back the line that output goes to, as far as it is there, and the
    /// line being typed behind it: something else comes in their place.
    pub fn take_line(&mut self) -> String {
        self.drop_input();
        let mut line = Vec::new();
        loop {
            // Neither is ever empty; see the field documentation.
            let mut row = self.lines.pop_back().unwrap_or_default();
            row.append(&mut line);
            line = row;
            if self.continued.pop_back() != Some(true) || self.lines.is_empty() {
                break;
            }
        }
        self.start_row(false);
        // What was selected there is not there any more.
        let last = self.lines.len() - 1;
        if self.selection.is_some_and(|(anchor, head)| anchor.max(head).row >= last) {
            self.selection = None;
        }
        let mut text = String::new();
        line.into_iter().for_each(|sign| sign.add_to(&mut text));
        text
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

    /// What stands at a place of the whole text, if there is something.
    fn sign(&self, row: usize, column: usize) -> Option<Sign> {
        if column >= self.columns {
            return None;
        }
        let whole_rows = self.lines.len() - 1;
        if row < whole_rows {
            return self.lines[row].get(column).copied();
        }
        // Inside the tail: the last row of output, continued by the input.
        let index = (row - whole_rows) * self.columns + column;
        let output = &self.lines[whole_rows];
        match output.get(index) {
            Some(sign) => Some(*sign),
            None if self.input_shown => self.input.get(index - output.len()).copied(),
            None => None,
        }
    }

    /// Number of characters in a row of the whole text.
    fn row_length(&self, row: usize) -> usize {
        let whole_rows = self.lines.len() - 1;
        if row < whole_rows {
            return self.lines[row].len();
        }
        self.tail_length()
            .saturating_sub((row - whole_rows) * self.columns)
            .min(self.columns)
    }

    /// The character in a cell of the grid; a blank if there is none.
    pub fn cell(&self, row: usize, column: usize) -> char {
        if row >= self.rows {
            return ' ';
        }
        self.sign(self.first_shown() + row, column).map_or(' ', Sign::shown)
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

    /// Gives the grid a new size. The text is wrapped again at the new
    /// width; the view goes back to the end and the selection is dropped.
    pub fn resize(&mut self, columns: usize, rows: usize) {
        let (columns, rows) = (columns.max(1), rows.max(1));
        self.rows = rows;
        self.scroll = 0;
        if columns == self.columns {
            return;
        }
        self.selection = None;
        self.columns = columns;
        let old_rows = core::mem::take(&mut self.lines);
        let old_continued = core::mem::take(&mut self.continued);
        for (row, continued) in old_rows.into_iter().zip(old_continued) {
            // Rows that went on with the row before them are joined to it
            // again; whatever is too long now is broken up anew.
            if !continued || self.lines.is_empty() {
                self.lines.push_back(Vec::new());
                self.continued.push_back(false);
            }
            for sign in row {
                self.put(sign);
            }
        }
        if self.lines.is_empty() {
            self.lines.push_back(Vec::new());
            self.continued.push_back(false);
        }
    }

    /// The place in the text that a cell of the grid shows. A cell behind
    /// the end of its row stands for the end of the row.
    pub fn position_at(&self, row: usize, column: usize) -> Position {
        let row = (self.first_shown() + row).min(self.total_rows() - 1);
        Position {
            row,
            column: column.min(self.row_length(row)),
        }
    }

    /// Marks the text between two places as selected.
    pub fn select(&mut self, anchor: Position, head: Position) {
        self.selection = Some((anchor, head));
    }

    /// Marks all the text as selected.
    pub fn select_all(&mut self) {
        let last = self.total_rows() - 1;
        let end = Position {
            row: last,
            column: self.row_length(last),
        };
        self.selection = Some((Position { row: 0, column: 0 }, end));
    }

    /// Drops the selection.
    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    /// The first selected place and the place behind the last one, if
    /// anything is selected.
    pub fn selection(&self) -> Option<(Position, Position)> {
        let (anchor, head) = self.selection?;
        (anchor != head).then_some((anchor.min(head), anchor.max(head)))
    }

    /// Whether a cell of the grid shows selected text.
    pub fn is_selected(&self, row: usize, column: usize) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        let place = Position {
            row: self.first_shown() + row,
            column,
        };
        start <= place && place < end
    }

    /// The word around a place of the text: the characters around it that
    /// are not blanks, as a start and the place behind the end.
    pub fn word_at(&self, place: Position) -> (Position, Position) {
        let is_word = |column: usize| self.sign(place.row, column).is_some_and(|sign| sign.shown() != ' ');
        let mut start = place.column;
        while start > 0 && is_word(start - 1) {
            start -= 1;
        }
        let mut end = place.column;
        while is_word(end) {
            end += 1;
        }
        (Position { row: place.row, column: start }, Position { row: place.row, column: end })
    }

    /// The selected text. Rows that were only broken because the window is
    /// not wider come out as one line again.
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        let whole_rows = self.lines.len() - 1;
        let last = end.row.min(self.total_rows() - 1);
        let mut text = String::new();
        for row in start.row..=last {
            let from = if row == start.row { start.column } else { 0 };
            let to = if row == end.row { end.column } else { self.columns };
            for column in from..to.min(self.row_length(row)) {
                if let Some(sign) = self.sign(row, column) {
                    sign.add_to(&mut text);
                }
            }
            // The rows of the tail all belong to one line.
            let goes_on = row >= whole_rows || self.continued[row + 1];
            if row != last && !goes_on {
                text.push('\n');
            }
        }
        Some(text)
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
    fn a_letter_and_its_accent_share_a_cell_and_come_out_as_two() {
        let mut screen = Screen::new(6, 4);
        // The accent comes with the next piece, and at the end of a full row.
        screen.write("Perche\u{301}");
        assert_eq!(shown(&screen), "Perché|||");
        screen.write("citta");
        screen.write("\u{300}\ne\u{301}\u{301} é\n");
        assert_eq!(shown(&screen), "Perché|città|é\u{301} é|");
        screen.set_input("a\u{300}e\u{300}b", 4);
        assert_eq!((screen.cell(3, 1), screen.cursor()), ('è', Some((3, 2))));
        screen.set_input("a\u{300}e\u{300}b", 2);
        assert_eq!(screen.cursor(), Some((3, 1)));
        // At another width it is still so, and so is what was typed.
        screen.end_input();
        screen.resize(4, 6);
        assert_eq!(shown(&screen), "Perc|héci|ttà|é\u{301} é|àèb|");
        screen.select_all();
        let text = "Perche\u{301}citta\u{300}\ne\u{301}\u{301} é\na\u{300}e\u{300}b\n";
        assert_eq!(screen.selected_text().as_deref(), Some(text));
        screen.write("cd Perche\u{301}");
        assert_eq!(screen.take_line(), "cd Perche\u{301}");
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
    fn output_comes_in_place_of_the_prompt() {
        let mut screen = Screen::new(6, 5);
        for (prompt, shape) in [("/> ", "a|new|/> ls||"), ("/Home/abc> ", "a|new|/Home/|abc> l|s"), ("", "a|new|ls||"), ("123456", "a|new|123456|ls|")] {
            screen.clear();
            screen.write("a\n");
            screen.write(prompt);
            screen.set_input("ls", 2);
            screen.select(Position { row: 0, column: 0 }, Position { row: 0, column: 1 });
            assert_eq!(screen.take_line(), prompt);
            assert_eq!(shown(&screen), "a||||");
            assert_eq!(screen.selected_text().as_deref(), Some("a"));
            screen.write("new\n");
            screen.write(prompt);
            screen.set_input("ls", 2);
            assert_eq!(shown(&screen), shape);
            screen.select_all();
            assert_eq!(screen.take_line(), prompt);
            assert_eq!(screen.selected_text(), None);
        }
        // So much of it as there still is.
        let mut screen = Screen::new(2, 3);
        screen.write(&"x".repeat(5000));
        assert_eq!(screen.take_line().len(), 2 * MAX_ROWS);
        assert_eq!(screen.take_line(), "");
        assert_eq!(shown(&screen), "||");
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
    fn a_new_width_wraps_the_text_again() {
        let mut screen = Screen::new(5, 4);
        screen.write("abcdefghijkl\nxy\n> ");
        screen.set_input("12", 2);
        assert_eq!(shown(&screen), "fghij|kl|xy|> 12");
        screen.resize(8, 4);
        assert_eq!(shown(&screen), "abcdefgh|ijkl|xy|> 12");
        assert_eq!(screen.cursor(), Some((3, 4)));
        screen.resize(3, 6);
        // The cursor needs a row of its own, so the first row is out of sight.
        assert_eq!(shown(&screen), "def|ghi|jkl|xy|> 1|2");
        screen.scroll_by(1);
        assert_eq!(shown(&screen), "abc|def|ghi|jkl|xy|> 1");
        screen.scroll_by(-1);
        // Back at the old width everything is as it was.
        screen.resize(5, 4);
        assert_eq!(shown(&screen), "fghij|kl|xy|> 12");
        // Only the height changes: nothing is wrapped again.
        screen.resize(5, 2);
        assert_eq!(shown(&screen), "xy|> 12");
        screen.resize(0, 0);
        assert_eq!((screen.columns(), screen.rows()), (1, 1));
        // Empty lines survive.
        let mut screen = Screen::new(4, 5);
        screen.write("a\n\nb\n");
        screen.resize(2, 5);
        assert_eq!(shown(&screen), "a||b||");
    }

    #[test]
    fn text_can_be_selected() {
        let mut screen = Screen::new(6, 4);
        screen.write("hello world\nab cd\n> ");
        screen.set_input("ls", 2);
        // The grid shows: "hello ", "world", "ab cd", "> ls".
        assert_eq!(shown(&screen), "hello|world|ab cd|> ls");
        assert_eq!(screen.selected_text(), None);
        let from = screen.position_at(0, 2);
        let to = screen.position_at(1, 3);
        screen.select(from, to);
        // A line that only wrapped comes out without a line break.
        assert_eq!(screen.selected_text().as_deref(), Some("llo wor"));
        assert!(screen.is_selected(0, 2) && screen.is_selected(0, 5) && screen.is_selected(1, 2));
        assert!(!screen.is_selected(0, 1) && !screen.is_selected(1, 3) && !screen.is_selected(2, 0));
        // Backwards is the same.
        screen.select(to, from);
        assert_eq!(screen.selected_text().as_deref(), Some("llo wor"));
        // Across lines, and into what is being typed.
        screen.select(screen.position_at(1, 0), screen.position_at(3, 4));
        assert_eq!(screen.selected_text().as_deref(), Some("world\nab cd\n> ls"));
        // A cell behind the end of a row stands for its end.
        assert_eq!(screen.position_at(1, 9), Position { row: 1, column: 5 });
        // Nothing selected if both ends are the same place.
        screen.select(from, from);
        assert_eq!(screen.selection(), None);
        assert!(!screen.is_selected(0, 2));

        screen.select_all();
        assert_eq!(screen.selected_text().as_deref(), Some("hello world\nab cd\n> ls"));
        screen.clear_selection();
        assert_eq!(screen.selected_text(), None);

        // Words.
        let (start, end) = screen.word_at(screen.position_at(2, 3));
        screen.select(start, end);
        assert_eq!(screen.selected_text().as_deref(), Some("cd"));
        // On the blank behind a word, it is that word.
        let (start, end) = screen.word_at(screen.position_at(2, 2));
        screen.select(start, end);
        assert_eq!(screen.selected_text().as_deref(), Some("ab"));
        let (start, end) = screen.word_at(screen.position_at(0, 5));
        assert_eq!((start.column, end.column), (0, 5));
    }

    #[test]
    fn the_selection_follows_the_text() {
        let mut screen = Screen::new(8, 3);
        for number in 0..MAX_ROWS - 1 {
            screen.write(&format!("row {number}\n"));
        }
        screen.scroll_by(isize::MAX);
        screen.select(screen.position_at(1, 0), screen.position_at(1, 5));
        assert_eq!(screen.selected_text().as_deref(), Some("row 1"));
        // A row is dropped at the top: the selection stays on its text.
        screen.write("more\n");
        assert_eq!(screen.selected_text().as_deref(), Some("row 1"));
        screen.write("more\n");
        screen.write("more\n");
        assert_eq!(screen.selected_text(), None);
        // Clearing and a new width drop it.
        screen.select_all();
        screen.clear();
        assert_eq!(screen.selected_text(), None);
        screen.write("abc");
        screen.select_all();
        screen.resize(2, 3);
        assert_eq!(screen.selected_text(), None);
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
