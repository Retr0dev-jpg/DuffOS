//! A text terminal in a window.
//!
//! The text itself (rows of output, the line being typed, scrolling, what is
//! selected) is kept by [`duffos_shell::screen::Screen`], which knows
//! nothing about pixels. This module brings it to the window: a grid of
//! character cells, of which only those that changed are drawn again. The
//! grid follows the size of the window.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use duffos_shell::screen::{Position, Screen};

use super::canvas::Rect;
use super::font::{CELL_H, CELL_W, TextStyle};
use super::theme;
use super::window::Window;
use crate::drivers::framebuffer::Color;
use crate::time;

/// Background of a terminal window.
pub const BACKGROUND: Color = theme::SURFACE;

/// Blank space between the edge of the window and the text, in pixels.
const PADDING: usize = 8;
/// While output is pouring in, the window is brought up to date at most
/// once in this many timer ticks.
const RENDER_INTERVAL_TICKS: u64 = 3;

/// What a cell of the grid shows.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: char,
    /// Whether the cursor is on the cell.
    cursor: bool,
    /// Whether the cell belongs to the selected text.
    selected: bool,
}

/// A cell that is like nothing the grid can show, so that it is drawn.
const UNKNOWN: Cell = Cell {
    ch: '\0',
    cursor: false,
    selected: false,
};

/// A terminal that fills a window.
pub struct Terminal {
    window: Arc<Window>,
    screen: Screen,
    /// The size of the window the grid was laid out for.
    size: (usize, usize),
    columns: usize,
    rows: usize,
    /// What the window shows at the moment, row by row.
    shown: Vec<Cell>,
    /// Whether the text changed since the window was last brought up to date.
    stale: bool,
    /// Tick of the last time the window was brought up to date.
    last_render: u64,
    /// Where the selection that the mouse is drawing began.
    anchor: Option<Position>,
    text: TextStyle,
    cursor: TextStyle,
    selected: TextStyle,
}

impl Terminal {
    /// Size of the client area that holds a grid of the given size.
    pub fn client_size(columns: usize, rows: usize) -> (usize, usize) {
        (columns * CELL_W + 2 * PADDING, rows * CELL_H + 2 * PADDING)
    }

    /// The largest grid that fits into a client area of the given size.
    pub fn grid_size(width: usize, height: usize) -> (usize, usize) {
        (
            (width.saturating_sub(2 * PADDING) / CELL_W).max(1),
            (height.saturating_sub(2 * PADDING) / CELL_H).max(1),
        )
    }

    /// A terminal in `window`, which must have been created with
    /// [`BACKGROUND`] as its background.
    pub fn new(window: Arc<Window>) -> Self {
        let size = window.size();
        let (columns, rows) = Self::grid_size(size.0, size.1);
        Self {
            window,
            screen: Screen::new(columns, rows),
            size,
            columns,
            rows,
            shown: vec![UNKNOWN; columns * rows],
            stale: true,
            last_render: time::ticks(),
            anchor: None,
            text: TextStyle::new(theme::TEXT, BACKGROUND),
            cursor: TextStyle::new(theme::ON_ACCENT, theme::ACCENT),
            selected: TextStyle::new(theme::TEXT, theme::SELECTION),
        }
    }

    /// The window the terminal is shown in.
    pub fn window(&self) -> &Arc<Window> {
        &self.window
    }

    /// Adds output at the end of the text.
    pub fn write(&mut self, text: &str) {
        self.screen.write(text);
        self.stale = true;
    }

    /// Removes all text.
    pub fn clear(&mut self) {
        self.screen.clear();
        self.stale = true;
    }

    /// Shows the line being typed, with the cursor in front of its character
    /// number `cursor`.
    pub fn set_input(&mut self, text: &str, cursor: usize) {
        self.screen.set_input(text, cursor);
        self.stale = true;
    }

    /// Ends the typing: the typed line becomes output.
    pub fn end_input(&mut self) {
        self.screen.end_input();
        self.stale = true;
    }

    /// Scrolls by rows; positive numbers go back to older output.
    pub fn scroll_by(&mut self, rows: isize) {
        self.screen.scroll_by(rows);
        self.stale = true;
    }

    /// Scrolls by pages; positive numbers go back to older output.
    pub fn scroll_pages(&mut self, pages: isize) {
        self.screen.scroll_pages(pages);
        self.stale = true;
    }

    /// The place in the text that a point of the window is nearest to.
    fn place_at(&self, x: i32, y: i32) -> Position {
        let column = (x - PADDING as i32 + CELL_W as i32 / 2).max(0) as usize / CELL_W;
        let row = ((y - PADDING as i32).max(0) as usize / CELL_H).min(self.rows - 1);
        self.screen.position_at(row, column.min(self.columns))
    }

    /// The left mouse button went down at a point of the window: a
    /// selection begins there. The second press of a double click selects
    /// the word, and with `extend` the selection there is reaches to here.
    pub fn press(&mut self, x: i32, y: i32, clicks: u8, extend: bool) {
        let place = self.place_at(x, y);
        match (clicks, extend, self.anchor) {
            (2, _, _) => {
                let (start, end) = self.screen.word_at(place);
                self.screen.select(start, end);
                self.anchor = None;
            }
            (_, true, Some(anchor)) => self.screen.select(anchor, place),
            _ => {
                self.screen.clear_selection();
                self.anchor = Some(place);
            }
        }
        self.stale = true;
    }

    /// The pointer moved with the left button held: the selection reaches
    /// to where it is now. Beyond the top or the bottom, the text scrolls.
    pub fn drag(&mut self, x: i32, y: i32) {
        let Some(anchor) = self.anchor else {
            return;
        };
        if y < 0 {
            self.screen.scroll_by(1);
        } else if y >= self.size.1 as i32 {
            self.screen.scroll_by(-1);
        }
        self.screen.select(anchor, self.place_at(x, y));
        self.stale = true;
    }

    /// Whether any text is selected.
    pub fn has_selection(&self) -> bool {
        self.screen.selection().is_some()
    }

    /// The selected text.
    pub fn selected_text(&self) -> Option<String> {
        self.screen.selected_text()
    }

    pub fn select_all(&mut self) {
        self.screen.select_all();
        self.anchor = None;
        self.stale = true;
    }

    pub fn clear_selection(&mut self) {
        self.screen.clear_selection();
        self.anchor = None;
        self.stale = true;
    }

    /// Lays the grid out again if the window has a new size. Returns
    /// whether it had.
    fn follow_window(&mut self) -> bool {
        let size = self.window.size();
        if size == self.size {
            return false;
        }
        self.size = size;
        (self.columns, self.rows) = Self::grid_size(size.0, size.1);
        self.screen.resize(self.columns, self.rows);
        self.shown = vec![UNKNOWN; self.columns * self.rows];
        self.anchor = None;
        self.stale = true;
        true
    }

    /// Brings the window up to date if the text or the window changed.
    pub fn render(&mut self) {
        self.last_render = time::ticks();
        let new_size = self.follow_window();
        if !core::mem::take(&mut self.stale) {
            return;
        }
        let Self {
            window,
            screen,
            columns,
            rows,
            shown,
            text,
            cursor,
            selected,
            ..
        } = self;
        let (columns, rows) = (*columns, *rows);
        let cursor_at = screen.cursor();
        window.draw(|canvas| {
            let mut changed = Rect::default();
            if new_size {
                // The edges around the grid are not the same any more.
                canvas.clear(BACKGROUND.to_native());
                changed = canvas.bounds();
            }
            for row in 0..rows {
                for column in 0..columns {
                    let cell = Cell {
                        ch: screen.cell(row, column),
                        cursor: cursor_at == Some((row, column)),
                        selected: screen.is_selected(row, column),
                    };
                    let slot = &mut shown[row * columns + column];
                    if *slot == cell {
                        continue;
                    }
                    *slot = cell;
                    let area = Rect::new(
                        (PADDING + column * CELL_W) as i32,
                        (PADDING + row * CELL_H) as i32,
                        CELL_W as i32,
                        CELL_H as i32,
                    );
                    let style = match (cell.cursor, cell.selected) {
                        (true, _) => &*cursor,
                        (false, true) => &*selected,
                        (false, false) => &*text,
                    };
                    canvas.draw_char(area.x, area.y, cell.ch, style);
                    changed = changed.union(&area);
                }
            }
            changed
        });
    }

    /// Brings the window up to date if that has not been done for a moment.
    ///
    /// For use while a command is producing output: drawing after every
    /// piece of it would take far longer than producing it.
    pub fn render_if_due(&mut self) {
        if time::ticks().saturating_sub(self.last_render) >= RENDER_INTERVAL_TICKS {
            self.render();
        }
    }
}
