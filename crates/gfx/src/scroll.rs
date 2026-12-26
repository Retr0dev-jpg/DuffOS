//! Lines of text that move up when a new one comes, on a screen that is not read.
//!
//! Moving a picture up means reading it, and the memory of the screen must not be
//! ([`crate::screen`]). So the letters are remembered instead, each with the number of its
//! style, and those that differ from the ones above them are drawn again. In a log that is
//! few of them: most of its lines are shorter than the screen is wide.

use alloc::vec::Vec;

/// A letter and the number of its style, in one number: 21 bits are enough for a letter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cell(u32);

impl Cell {
    const BLANK: Cell = Cell::new(' ', 0);

    const fn new(ch: char, style: u8) -> Self {
        Self(ch as u32 | (style as u32) << 24)
    }

    fn parts(self) -> (char, u8) {
        (char::from_u32(self.0 & 0x00FF_FFFF).unwrap_or(' '), (self.0 >> 24) as u8)
    }
}

/// The letters on a screen with so many columns and rows.
///
/// Whatever has to be drawn is handed to a function: the column, the row, the letter and the
/// number of its style. A blank in style 0 is how an empty place looks.
pub struct Lines {
    columns: usize,
    rows: usize,
    /// The row for the next line, which is `rows` when the screen is full.
    next: usize,
    /// Row by row. Empty as long as there is no memory for it.
    cells: Vec<Cell>,
}

impl Lines {
    /// For a screen that is empty, before there is memory. Until [`Self::remember`] a full
    /// screen begins again at the top.
    pub const fn new(columns: usize, rows: usize) -> Self {
        Self { columns, rows, next: 0, cells: Vec::new() }
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Memory for the letters of so many columns and rows, if there is as much.
    pub fn room(columns: usize, rows: usize) -> Option<Vec<Cell>> {
        let count = columns.checked_mul(rows)?;
        let mut cells = Vec::new();
        cells.try_reserve_exact(count).ok()?;
        cells.resize(count, Cell::BLANK);
        Some(cells)
    }

    /// Takes what [`Self::room`] has made, and remembers the letters in it from now on. The
    /// screen has to be cleared after that.
    pub fn remember(&mut self, cells: Vec<Cell>) {
        self.cells = cells;
    }

    /// The screen was cleared.
    pub fn clear(&mut self) {
        self.cells.fill(Cell::BLANK);
        self.next = 0;
    }

    /// Returns the row to write on next. If there is none left, everything moves up by one.
    pub fn take_row(&mut self, mut draw: impl FnMut(usize, usize, char, u8)) -> usize {
        if self.next >= self.rows {
            self.next = if self.cells.is_empty() { 0 } else { self.rows - 1 };
            for row in 0..self.rows {
                for column in 0..self.columns {
                    let below = self.cells.get((row + 1) * self.columns + column);
                    let (ch, style) = below.copied().unwrap_or(Cell::BLANK).parts();
                    self.put(column, row, ch, style, &mut draw);
                }
            }
        }
        self.next += 1;
        self.next - 1
    }

    /// Puts a letter into its place, and has it drawn if there was another one.
    pub fn put(&mut self, column: usize, row: usize, ch: char, style: u8, mut draw: impl FnMut(usize, usize, char, u8)) {
        let new = Cell::new(ch, style);
        if self.cells.get_mut(row * self.columns + column).is_none_or(|cell| core::mem::replace(cell, new) != new) {
            draw(column, row, ch, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    const COLUMNS: usize = 7;
    const ROWS: usize = 4;

    /// The letters as they are on the screen, and how many were drawn.
    struct Shown(Vec<(char, u8)>, usize);

    impl Shown {
        fn new() -> Self {
            Self(vec![(' ', 0); COLUMNS * ROWS], 0)
        }

        fn draw(&mut self) -> impl FnMut(usize, usize, char, u8) {
            |column, row, ch, style| {
                self.0[row * COLUMNS + column] = (ch, style);
                self.1 += 1;
            }
        }

        fn rows(&self) -> Vec<alloc::string::String> {
            self.0.chunks(COLUMNS).map(|row| row.iter().map(|(ch, _)| ch).collect()).collect()
        }
    }

    fn write(lines: &mut Lines, shown: &mut Shown, text: &str, style: u8) {
        let row = lines.take_row(shown.draw());
        for (column, ch) in text.chars().enumerate() {
            lines.put(column, row, ch, style, shown.draw());
        }
    }

    #[test]
    fn the_lines_move_up_and_only_what_changes_is_drawn() {
        let (mut lines, mut shown) = (Lines::new(COLUMNS, ROWS), Shown::new());
        lines.remember(Lines::room(COLUMNS, ROWS).unwrap());
        for text in ["ok one", "ok two", "ok tri", "ok 4"] {
            write(&mut lines, &mut shown, text, 1);
        }
        assert_eq!(shown.rows(), ["ok one ", "ok two ", "ok tri ", "ok 4   "]);
        shown.1 = 0;
        write(&mut lines, &mut shown, "ok five", 2);
        assert_eq!(shown.rows(), ["ok two ", "ok tri ", "ok 4   ", "ok five"]);
        // The three letters at the end of the first two lines, but for one that is the same in
        // none; then what is left of the third, of the last, and the new line.
        assert!(shown.1 < 3 * COLUMNS, "{}", shown.1);
        assert_eq!(shown.0[3 * COLUMNS], ('o', 2));
        assert_eq!(shown.0[2 * COLUMNS], ('o', 1));
    }

    #[test]
    fn whatever_is_written_shows_the_last_lines() {
        let (mut lines, mut shown) = (Lines::new(COLUMNS, ROWS), Shown::new());
        lines.remember(Lines::room(COLUMNS, ROWS).unwrap());
        let mut all: Vec<Vec<(char, u8)>> = Vec::new();
        for number in 0..200usize {
            let text: Vec<char> = (0..number * 7 % (COLUMNS + 1)).map(|at| if (number + at) % 3 == 0 { 'a' } else { 'è' }).collect();
            let style = (number % 5) as u8;
            write(&mut lines, &mut shown, &text.iter().collect::<alloc::string::String>(), style);
            let mut row: Vec<(char, u8)> = text.iter().map(|&ch| (ch, style)).collect();
            row.resize(COLUMNS, (' ', 0));
            all.push(row);
            let last = &all[all.len().saturating_sub(ROWS)..];
            assert_eq!(shown.0[..last.len() * COLUMNS], last.concat());
        }
        lines.clear();
        shown = Shown::new();
        write(&mut lines, &mut shown, "again", 0);
        assert_eq!(shown.rows()[0], "again  ");
    }

    #[test]
    fn without_memory_a_full_screen_begins_again() {
        let (mut lines, mut shown) = (Lines::new(COLUMNS, ROWS), Shown::new());
        for text in ["one", "two", "three", "four", "five"] {
            write(&mut lines, &mut shown, text, 1);
        }
        assert_eq!(shown.rows(), ["five   ", "       ", "       ", "       "]);
    }
}
