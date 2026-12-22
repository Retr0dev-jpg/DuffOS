//! Full-screen text console on the framebuffer.
//!
//! The console shows the kernel log while the system boots and again while it
//! shuts down. It keeps no text of its own: when it takes over the screen it
//! redraws itself from the kernel log ring buffer.
//!
//! The log has the console in its hands, and draws a line with it when it shows
//! the line elsewhere too ([`klog`]). Drawing one takes long when everything
//! above has to move up, so it is not done under a lock that masks interrupts.

use crate::drivers::framebuffer::{Color, FramebufferInfo};
use crate::klog::{self, Level};

use super::canvas::Canvas;
use super::font::{CELL_H, CELL_W, TextStyle};

/// Blank border around the text area, in pixels.
const MARGIN: usize = 6;

const BACKGROUND: Color = Color::hex(0x000000);
const TEXT: Color = Color::hex(0xC8C8C8);
const BRACKET: Color = Color::hex(0x808080);
const OK: Color = Color::hex(0x40C040);
const FAILED: Color = Color::hex(0xF04040);
const WARN: Color = Color::hex(0xE0C020);
const INFO: Color = Color::hex(0x50A0F0);

struct Styles {
    text: TextStyle,
    bracket: TextStyle,
    ok: TextStyle,
    failed: TextStyle,
    warn: TextStyle,
    info: TextStyle,
}

impl Styles {
    fn new() -> Self {
        Self {
            text: TextStyle::new(TEXT, BACKGROUND),
            bracket: TextStyle::new(BRACKET, BACKGROUND),
            ok: TextStyle::new(OK, BACKGROUND),
            failed: TextStyle::new(FAILED, BACKGROUND),
            warn: TextStyle::new(WARN, BACKGROUND),
            info: TextStyle::new(INFO, BACKGROUND),
        }
    }

    fn for_level(&self, level: Level) -> &TextStyle {
        match level {
            Level::Ok => &self.ok,
            Level::Failed => &self.failed,
            Level::Warn => &self.warn,
            Level::Info => &self.info,
        }
    }
}

struct BootConsole {
    fb: FramebufferInfo,
    cols: usize,
    rows: usize,
    /// Row where the next line is drawn; equals `rows` when the screen is full.
    next_row: usize,
    active: bool,
    styles: Styles,
}

impl BootConsole {
    fn new(fb: FramebufferInfo) -> Self {
        Self {
            fb,
            cols: (fb.width.saturating_sub(2 * MARGIN) / CELL_W).max(1),
            rows: (fb.height.saturating_sub(2 * MARGIN) / CELL_H).max(1),
            next_row: 0,
            active: false,
            styles: Styles::new(),
        }
    }

    /// Canvas over the text area of the framebuffer (inside the margin).
    ///
    /// Takes the individual fields instead of `&mut self` so that callers can
    /// keep borrowing the styles while drawing.
    fn text_area(fb: &FramebufferInfo, cols: usize, rows: usize) -> Canvas<'_> {
        let width = cols * CELL_W;
        let height = rows * CELL_H;
        if width + MARGIN > fb.width || height + MARGIN > fb.height {
            // Degenerate framebuffer smaller than one cell: draw nothing.
            // SAFETY: a zero-sized canvas never touches memory.
            return unsafe { Canvas::from_raw(fb.base as *mut u32, 0, 0, fb.stride) };
        }
        let offset = MARGIN * fb.stride + MARGIN;
        // SAFETY: the framebuffer is `stride * height` pixels of memory that
        // only the console draws to while it is active, and the text area lies
        // inside it. The log has the console to itself while it draws.
        unsafe { Canvas::from_raw((fb.base as *mut u32).add(offset), width, height, fb.stride) }
    }

    fn clear(&mut self) {
        let background = self.styles.text.background();
        // SAFETY: the whole framebuffer belongs to the console while active.
        let mut screen = unsafe {
            Canvas::from_raw(
                self.fb.base as *mut u32,
                self.fb.width,
                self.fb.height,
                self.fb.stride,
            )
        };
        screen.clear(background);
        self.next_row = 0;
    }

    /// Draws one log line, wrapping at the right edge and scrolling as needed.
    fn draw_line(&mut self, line: &str) {
        let level = Level::from_line(line);
        let mut column = 0;
        let mut row = self.take_row();
        for (index, ch) in line.chars().enumerate() {
            if column == self.cols {
                column = 0;
                row = self.take_row();
            }
            // The status tag is eight characters: "[", six of status, "]".
            let style = match (level, index) {
                (Some(_), 0 | 7) => &self.styles.bracket,
                (Some(level), 1..=6) => self.styles.for_level(level),
                _ => &self.styles.text,
            };
            let (x, y) = ((column * CELL_W) as i32, (row * CELL_H) as i32);
            Self::text_area(&self.fb, self.cols, self.rows).draw_char(x, y, ch, style);
            column += 1;
        }
    }

    /// Returns the row to draw on next, scrolling the screen if it is full.
    fn take_row(&mut self) -> usize {
        if self.next_row >= self.rows {
            let background = self.styles.text.background();
            Self::text_area(&self.fb, self.cols, self.rows).scroll_up(CELL_H, background);
            self.next_row = self.rows - 1;
        }
        let row = self.next_row;
        self.next_row += 1;
        row
    }

    /// Clears the screen and draws the most recent log lines. Those that have
    /// not been shown yet follow when the log goes on showing them.
    fn redraw_from_log(&mut self) {
        self.clear();
        klog::for_last_shown(self.rows, |line| self.draw_line(line));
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
        (console.cols, console.rows)
    })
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
    klog::with_console(|place| match place.0.as_mut() {
        Some(console) => {
            console.active = true;
            console.redraw_from_log();
            true
        }
        None => false,
    })
}
