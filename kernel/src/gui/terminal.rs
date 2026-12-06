//! A text terminal in a window.
//!
//! The text itself (rows of output, the line being typed, scrolling) is kept
//! by [`duffos_shell::screen::Screen`], which knows nothing about pixels.
//! This module brings it to the window: a grid of character cells, of which
//! only those that changed are drawn again.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use duffos_shell::screen::Screen;

use super::canvas::Rect;
use super::font::{CELL_H, CELL_W, TextStyle};
use super::window::Window;
use crate::drivers::framebuffer::Color;
use crate::time;

/// Background of a terminal window.
pub const BACKGROUND: Color = Color::hex(0x000000);
const TEXT: Color = Color::hex(0xC8C8C8);

/// Blank space between the edge of the window and the text, in pixels.
const PADDING: usize = 4;
/// While output is pouring in, the window is brought up to date at most
/// once in this many timer ticks.
const RENDER_INTERVAL_TICKS: u64 = 3;

/// What a cell of the grid shows.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: char,
    /// Whether the cursor is on the cell, which swaps its colours.
    cursor: bool,
}

const BLANK: Cell = Cell { ch: ' ', cursor: false };

/// A terminal that fills a window.
pub struct Terminal {
    window: Arc<Window>,
    screen: Screen,
    columns: usize,
    rows: usize,
    /// What the window shows at the moment, row by row.
    shown: Vec<Cell>,
    /// Whether the text changed since the window was last brought up to date.
    stale: bool,
    /// Tick of the last time the window was brought up to date.
    last_render: u64,
    text: TextStyle,
    cursor: TextStyle,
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
        let (columns, rows) = Self::grid_size(window.width(), window.height());
        Self {
            window,
            screen: Screen::new(columns, rows),
            columns,
            rows,
            shown: vec![BLANK; columns * rows],
            stale: false,
            last_render: time::ticks(),
            text: TextStyle::new(TEXT, BACKGROUND),
            cursor: TextStyle::new(BACKGROUND, TEXT),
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

    /// Brings the window up to date if the text changed.
    pub fn render(&mut self) {
        self.last_render = time::ticks();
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
            ..
        } = self;
        let (columns, rows) = (*columns, *rows);
        let cursor_at = screen.cursor();
        window.draw(|canvas| {
            let mut changed = Rect::default();
            for row in 0..rows {
                for column in 0..columns {
                    let cell = Cell {
                        ch: screen.cell(row, column),
                        cursor: cursor_at == Some((row, column)),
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
                    canvas.draw_char(area.x, area.y, cell.ch, if cell.cursor { cursor } else { text });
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
        if self.stale && time::ticks().saturating_sub(self.last_render) >= RENDER_INTERVAL_TICKS {
            self.render();
        }
    }
}
