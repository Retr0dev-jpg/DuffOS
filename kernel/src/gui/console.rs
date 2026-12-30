//! Full-screen text console on the framebuffer.
//!
//! The console shows the kernel log while the system boots and again while it
//! shuts down. It keeps no log of its own: when it takes over the screen it
//! redraws itself from the kernel log ring buffer.
//!
//! What it remembers are the letters on the screen ([`Lines`]): a screen that is full moves
//! up by one line for each new one, and nothing may be read from the screen for that
//! ([`duffos_gfx::screen`]). Until there is a heap for them ([`remember`]) a full screen begins
//! again at the top.
//!
//! Something can be said there that is no part of the log, for whoever sits in front of the
//! computer and waits ([`say`]).
//!
//! The log has the console in its hands, and draws a line with it when it shows
//! the line elsewhere too ([`klog`]). Drawing one takes long when everything
//! above has to move up, so it is not done under a lock that masks interrupts.

use alloc::vec::Vec;

use duffos_gfx::screen::Screen;
use duffos_gfx::scroll::{Cell, Lines};
use duffos_kcore::rect::Rect;

use crate::drivers::framebuffer::{self, Color, FramebufferInfo};
use crate::drivers::screen;
use crate::klog::{self, Level, log_warn};

use super::font::{CELL_H, CELL_W, TextStyle, signs};

/// Blank border around the text area, in pixels.
const MARGIN: usize = 6;

const BACKGROUND: Color = Color::hex(0x000000);
const TEXT: Color = Color::hex(0xC8C8C8);
const BRACKET: Color = Color::hex(0x808080);
const OK: Color = Color::hex(0x40C040);
const FAILED: Color = Color::hex(0xF04040);
const WARN: Color = Color::hex(0xE0C020);
const INFO: Color = Color::hex(0x50A0F0);
const SAID: Color = Color::hex(0xFFFFFF);

/// The colours of the letters. A letter is remembered with the number of its colour.
const COLORS: [Color; 7] = [TEXT, BRACKET, OK, FAILED, WARN, INFO, SAID];
/// The number of the one of what is not in the log.
const IS_SAID: u8 = 6;

/// The number of the colour of the letter that is number `index` in a line. The status tag is
/// eight characters: "[", six of status, "]".
fn color_of(level: Option<Level>, index: usize) -> u8 {
    match (level, index) {
        (Some(_), 0 | 7) => 1,
        (Some(Level::Ok), 1..=6) => 2,
        (Some(Level::Failed), 1..=6) => 3,
        (Some(Level::Warn), 1..=6) => 4,
        (Some(Level::Info), 1..=6) => 5,
        _ => 0,
    }
}

struct BootConsole {
    fb: FramebufferInfo,
    lines: Lines,
    active: bool,
    /// The row of what was said last, as long as nothing else was drawn after it.
    said: Option<usize>,
    styles: [TextStyle; COLORS.len()],
}

impl BootConsole {
    fn new(fb: FramebufferInfo) -> Self {
        let columns = (fb.width.saturating_sub(2 * MARGIN) / CELL_W).max(1);
        let rows = (fb.height.saturating_sub(2 * MARGIN) / CELL_H).max(1);
        Self {
            fb,
            lines: Lines::new(columns, rows),
            active: false,
            said: None,
            styles: COLORS.map(|color| TextStyle::new(color, BACKGROUND)),
        }
    }

    /// The screen, and what draws one letter on it at a column and a row.
    ///
    /// Takes the fields one by one instead of `&mut self`, so that the letters can be changed
    /// meanwhile.
    fn drawer(fb: &FramebufferInfo, styles: &[TextStyle; COLORS.len()]) -> impl FnMut(usize, usize, char, u8) {
        // SAFETY: the framebuffer is `stride * height` pixels of memory that only the console
        // draws to while it is active, and the log has the console to itself while it draws.
        let mut screen = unsafe { Screen::from_raw(fb.base as *mut u32, fb.width, fb.height, fb.stride) };
        move |column, row, ch, style| {
            let (x, y) = (MARGIN + column * CELL_W, MARGIN + row * CELL_H);
            screen.draw_char(x as i32, y as i32, ch, &styles[style as usize]);
        }
    }

    fn clear(&mut self) {
        let fb = &self.fb;
        // SAFETY: as in `drawer`.
        let mut screen = unsafe { Screen::from_raw(fb.base as *mut u32, fb.width, fb.height, fb.stride) };
        screen.clear(BACKGROUND.to_native());
        self.lines.clear();
        self.said = None;
    }

    /// Draws one log line, wrapping at the right edge and scrolling as needed.
    fn draw_line(&mut self, line: &str) {
        let level = Level::from_line(line);
        self.draw_letters(line, |index| color_of(level, index));
        self.said = None;
    }

    /// Draws a line that is not in the log: `instead` of the last one, if that is still the last
    /// line on the screen, and it fits into one.
    fn draw_said(&mut self, text: &str, instead: bool) {
        let columns = self.lines.columns();
        let row = match self.said.filter(|_| instead && text.chars().count() <= columns) {
            Some(row) => {
                let mut draw = Self::drawer(&self.fb, &self.styles);
                for (column, ch) in text.chars().chain(core::iter::repeat(' ')).take(columns).enumerate() {
                    self.lines.put(column, row, ch, IS_SAID, &mut draw);
                }
                row
            }
            None => self.draw_letters(text, |_| IS_SAID),
        };
        self.said = Some(row);
    }

    /// Draws the letters of a line, each in its colour, and returns the row of the last ones.
    fn draw_letters(&mut self, line: &str, color: impl Fn(usize) -> u8) -> usize {
        let mut draw = Self::drawer(&self.fb, &self.styles);
        let mut column = 0;
        let mut row = self.lines.take_row(&mut draw);
        for (index, ch) in signs(line).enumerate() {
            if column == self.lines.columns() {
                column = 0;
                row = self.lines.take_row(&mut draw);
            }
            self.lines.put(column, row, ch, color(index), &mut draw);
            column += 1;
        }
        row
    }

    /// Clears the screen and draws the most recent log lines. Those that have
    /// not been shown yet follow when the log goes on showing them.
    fn redraw_from_log(&mut self) {
        self.clear();
        klog::for_last_shown(self.lines.rows(), |line| self.draw_line(line));
        self.present();
    }

    /// A line can move all the others, so the display adapter hears of all of the screen.
    fn present(&self) {
        screen::present(&[Rect::new(0, 0, self.fb.width as i32, self.fb.height as i32)]);
    }
}

/// The console in the hands of the log, which shows one line at a time. Empty
/// until there is a screen.
pub struct Console(Option<BootConsole>);

impl Console {
    pub const fn new() -> Self {
        Self(None)
    }

    /// Draws a new log line if the console currently owns the screen.
    pub fn write_line(&mut self, line: &str) {
        if let Some(console) = self.0.as_mut()
            && console.active {
                console.draw_line(line);
                console.present();
            }
    }
}

/// Starts the console on the given framebuffer, shows the log so far and
/// returns the size of the text grid as `(columns, rows)`.
pub fn init(fb: FramebufferInfo) -> (usize, usize) {
    klog::with_console(|place| {
        let console = place.0.insert(BootConsole::new(fb));
        console.active = true;
        console.redraw_from_log();
        (console.lines.columns(), console.lines.rows())
    })
}

/// Memory for the letters of a console, or a line in the log that says that there is none.
fn room_for(lines: (usize, usize)) -> Option<Vec<Cell>> {
    let (columns, rows) = lines;
    let cells = Lines::room(columns, rows);
    if cells.is_none() {
        log_warn!("Boot console — there is no memory for {columns}x{rows} characters, a full screen begins again at the top");
    }
    cells
}

/// Gives the console memory for the letters on the screen, once there is a heap.
pub fn remember() {
    // The memory is taken before the console: whoever shows a line must not wait for it.
    let Some(lines) = klog::with_console(|place| place.0.as_ref().map(|console| (console.lines.columns(), console.lines.rows()))) else {
        return;
    };
    let Some(cells) = room_for(lines) else {
        return;
    };
    klog::with_console(|place| {
        if let Some(console) = place.0.as_mut() {
            console.lines.remember(cells);
            console.redraw_from_log();
        }
    });
}

/// Shows something that is not in the log, if the console has the screen: how far something is
/// that takes long. `instead` puts it in the place of what was said last, unless the log has
/// gone on meanwhile.
pub fn say(text: &str, instead: bool) {
    klog::with_console(|place| {
        if let Some(console) = place.0.as_mut().filter(|console| console.active) {
            console.draw_said(text, instead);
            console.present();
        }
    });
}

/// Lays the console out for the screen, if that has another size than when it was here last.
fn fit_to_screen() {
    let Some(fb) = framebuffer::info() else {
        return;
    };
    if klog::with_console(|place| place.0.as_ref().is_none_or(|console| console.fb == fb)) {
        return;
    }
    let mut console = BootConsole::new(fb);
    if let Some(cells) = room_for((console.lines.columns(), console.lines.rows())) {
        console.lines.remember(cells);
    }
    klog::with_console(|place| place.0 = Some(console));
}

/// Hands the screen to the desktop: the console stops drawing.
pub fn release_screen() {
    klog::with_console(|place| {
        if let Some(console) = place.0.as_mut() {
            console.active = false;
        }
    });
}

/// Takes the screen back and redraws the most recent log lines. Returns
/// `false` if there is no console because there is no screen.
pub fn take_screen() -> bool {
    fit_to_screen();
    klog::with_console(|place| match place.0.as_mut() {
        Some(console) => {
            console.active = true;
            console.redraw_from_log();
            true
        }
        None => false,
    })
}
