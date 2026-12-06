//! The file explorer: the program behind the "File Explorer" window.
//!
//! What the explorer shows and how it reacts to keys and clicks is decided
//! in the `duffos-explorer` crate, which is tested on the host. This module
//! draws that state into the window and feeds it the events of the window
//! and the listings of the file system service.
//!
//! The window, from top to bottom: a bar with the "Up" button and the path
//! of the folder, the column titles, the list, and a line that sums it up.

use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_explorer::{Explorer, Source, fit, fit_end, format_size};
use duffos_fs::{FsError, Metadata};

use crate::drivers::framebuffer::Color;
use crate::fs;
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{CELL_H, CELL_W, TextStyle};
use crate::gui::window::{Window, WindowEvent};

/// Title of the window.
pub const TITLE: &str = "File Explorer";
/// What the log calls the program.
pub const NAME: &str = "file explorer";
/// Background of the window.
pub const BACKGROUND: Color = Color::hex(0xFFFFFF);

const TEXT: Color = Color::hex(0x000000);
const FAINT_TEXT: Color = Color::hex(0x808080);
/// Background of the bars above and below the list.
const BAR: Color = Color::hex(0xD4D0C8);
const LINE: Color = Color::hex(0x808080);
const SELECTION: Color = Color::hex(0x0A246A);
const SELECTION_TEXT: Color = Color::hex(0xFFFFFF);

const CELL_WIDTH: i32 = CELL_W as i32;
const CELL_HEIGHT: i32 = CELL_H as i32;
/// Blank space left and right of the text.
const PADDING: i32 = 6;
/// Height of a row of the list.
const ROW_HEIGHT: i32 = CELL_HEIGHT + 2;
const TOOLBAR_HEIGHT: i32 = CELL_HEIGHT + 14;
const HEADER_HEIGHT: i32 = ROW_HEIGHT + 2;
const STATUS_HEIGHT: i32 = ROW_HEIGHT + 4;
/// The lines between the parts of the window.
const LINE_HEIGHT: i32 = 1;
/// The button that goes to the parent folder.
const UP_LABEL: &str = "Up";
const UP_BUTTON: Rect = Rect::new(PADDING, 4, 2 * CELL_WIDTH + 20, TOOLBAR_HEIGHT - 8);

/// Width of the column of sizes in characters: room for the largest file
/// FAT32 can hold, 4,294,967,295 bytes.
const SIZE_COLUMNS: i32 = 13;
/// Width of the column of types in characters.
const TYPE_COLUMNS: i32 = 6;
/// Blank characters between two columns.
const COLUMN_GAP: i32 = 2;

/// The list scrolls by this many rows per notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;
/// How often the explorer looks whether the file system has changed, in
/// milliseconds.
const REFRESH_INTERVAL_MS: u64 = 500;

/// Size of the client area whose list shows `rows` entries and has room for
/// names of `name_columns` characters.
pub fn client_size(name_columns: usize, rows: usize) -> (usize, usize) {
    let columns = name_columns as i32 + COLUMN_GAP + TYPE_COLUMNS + COLUMN_GAP + SIZE_COLUMNS;
    let width = 2 * PADDING + columns * CELL_WIDTH;
    let height = TOOLBAR_HEIGHT + HEADER_HEIGHT + rows as i32 * ROW_HEIGHT + STATUS_HEIGHT + 3 * LINE_HEIGHT;
    (width as usize, height as usize)
}

/// Number of entries the list shows in a client area that is `height`
/// pixels high.
pub fn list_rows(height: usize) -> usize {
    Layout::new(0, height).rows
}

/// Where the parts of the window are, for a client area of a given size.
struct Layout {
    width: i32,
    height: i32,
    /// First pixel row of the column titles.
    header_y: i32,
    /// The rows of the list.
    list: Rect,
    rows: usize,
    /// First pixel row of the status line.
    status_y: i32,
    /// Where the path starts and how many characters of it fit.
    path_x: i32,
    path_columns: usize,
    name_columns: usize,
    type_x: i32,
    /// Where the column of sizes ends; the sizes are aligned to the right.
    size_right: i32,
}

impl Layout {
    fn new(width: usize, height: usize) -> Self {
        let (width, height) = (width as i32, height as i32);
        let header_y = TOOLBAR_HEIGHT + LINE_HEIGHT;
        let list_y = header_y + HEADER_HEIGHT + LINE_HEIGHT;
        let status_y = (height - STATUS_HEIGHT).max(list_y);
        let rows = ((status_y - LINE_HEIGHT - list_y) / ROW_HEIGHT).max(0);
        let size_right = width - PADDING;
        let type_x = size_right - (SIZE_COLUMNS + COLUMN_GAP + TYPE_COLUMNS) * CELL_WIDTH;
        let path_x = UP_BUTTON.right() + 10;
        Self {
            width,
            height,
            header_y,
            list: Rect::new(0, list_y, width, rows * ROW_HEIGHT),
            rows: rows as usize,
            status_y,
            path_x,
            path_columns: ((width - PADDING - path_x) / CELL_WIDTH).max(0) as usize,
            name_columns: ((type_x - PADDING) / CELL_WIDTH - COLUMN_GAP).max(0) as usize,
            type_x,
            size_right,
        }
    }

    /// Number of characters of a line that starts at the left edge.
    fn full_columns(&self) -> usize {
        ((self.width - 2 * PADDING) / CELL_WIDTH).max(0) as usize
    }
}

/// The colour pairs the window is drawn with.
struct Styles {
    /// Text of the list.
    list: TextStyle,
    selected: TextStyle,
    /// Text on the bars.
    bar: TextStyle,
    /// Text on the bars that stands for something that is not available.
    bar_faint: TextStyle,
}

impl Styles {
    fn new() -> Self {
        Self {
            list: TextStyle::new(TEXT, BACKGROUND),
            selected: TextStyle::new(SELECTION_TEXT, SELECTION),
            bar: TextStyle::new(TEXT, BAR),
            bar_faint: TextStyle::new(FAINT_TEXT, BAR),
        }
    }
}

/// Listings come from the file system service.
struct FileSystemSource;

impl Source for FileSystemSource {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        fs::list(path)
    }
}

/// Draws text so that it ends at `right`.
fn draw_text_right(canvas: &mut Canvas<'_>, right: i32, y: i32, text: &str, style: &TextStyle) {
    let width = text.chars().count() as i32 * CELL_WIDTH;
    canvas.draw_text(right - width, y, text, style);
}

/// Draws the whole window. Returns the area that was drawn.
fn paint(canvas: &mut Canvas<'_>, explorer: &Explorer, layout: &Layout, styles: &Styles) -> Rect {
    let line = LINE.to_native();
    let bar = BAR.to_native();
    let text_offset = |height: i32| (height - CELL_HEIGHT) / 2;

    // The bar with the button and the path.
    canvas.fill_rect(Rect::new(0, 0, layout.width, TOOLBAR_HEIGHT), bar);
    canvas.frame_rect(UP_BUTTON, line);
    let label_width = UP_LABEL.len() as i32 * CELL_WIDTH;
    canvas.draw_text(
        UP_BUTTON.x + (UP_BUTTON.w - label_width) / 2,
        UP_BUTTON.y + text_offset(UP_BUTTON.h),
        UP_LABEL,
        if explorer.can_go_up() { &styles.bar } else { &styles.bar_faint },
    );
    canvas.draw_text(
        layout.path_x,
        text_offset(TOOLBAR_HEIGHT),
        &fit_end(explorer.path(), layout.path_columns),
        &styles.bar,
    );
    canvas.fill_rect(Rect::new(0, TOOLBAR_HEIGHT, layout.width, LINE_HEIGHT), line);

    // The column titles.
    canvas.fill_rect(Rect::new(0, layout.header_y, layout.width, HEADER_HEIGHT), bar);
    let header_text_y = layout.header_y + text_offset(HEADER_HEIGHT);
    canvas.draw_text(PADDING, header_text_y, "Name", &styles.bar);
    canvas.draw_text(layout.type_x, header_text_y, "Type", &styles.bar);
    draw_text_right(canvas, layout.size_right, header_text_y, "Size", &styles.bar);
    canvas.fill_rect(Rect::new(0, layout.header_y + HEADER_HEIGHT, layout.width, LINE_HEIGHT), line);

    // The list: everything between the titles and the status line.
    let list_bottom = layout.status_y - LINE_HEIGHT;
    canvas.fill_rect(
        Rect::new(0, layout.list.y, layout.width, list_bottom - layout.list.y),
        BACKGROUND.to_native(),
    );
    let entries = explorer.entries().iter().enumerate().skip(explorer.top()).take(layout.rows);
    for (row, (index, entry)) in entries.enumerate() {
        let y = layout.list.y + row as i32 * ROW_HEIGHT;
        let style = if explorer.selected() == Some(index) {
            canvas.fill_rect(Rect::new(0, y, layout.width, ROW_HEIGHT), SELECTION.to_native());
            &styles.selected
        } else {
            &styles.list
        };
        let text_y = y + text_offset(ROW_HEIGHT);
        canvas.draw_text(PADDING, text_y, &fit(&entry.name, layout.name_columns), style);
        canvas.draw_text(layout.type_x, text_y, if entry.is_dir { "Folder" } else { "File" }, style);
        if !entry.is_dir {
            draw_text_right(canvas, layout.size_right, text_y, &format_size(entry.size), style);
        }
    }

    // The status line.
    canvas.fill_rect(Rect::new(0, list_bottom, layout.width, LINE_HEIGHT), line);
    canvas.fill_rect(Rect::new(0, layout.status_y, layout.width, layout.height - layout.status_y), bar);
    canvas.draw_text(
        PADDING,
        layout.status_y + text_offset(STATUS_HEIGHT),
        &fit(&explorer.status(), layout.full_columns()),
        &styles.bar,
    );
    canvas.bounds()
}

/// Test builds only: reports what the window shows on the serial port, so
/// that the automated tests can follow it without reading the screen. The
/// lines look like this:
///
/// ```text
/// explorer| /samples [1 folder, 2 files] selected=hello.txt top=0
/// ```
#[cfg(feature = "test-mirror")]
fn mirror(explorer: &Explorer) {
    let selected = explorer
        .selected()
        .and_then(|index| explorer.entries().get(index))
        .map_or("-", |entry| entry.name.as_str());
    crate::drivers::serial::write_line(&alloc::format!(
        "explorer| {} [{}] selected={} top={}",
        explorer.path(),
        explorer.status(),
        selected,
        explorer.top()
    ));
}

/// The mirror of a normal build: nothing.
#[cfg(not(feature = "test-mirror"))]
fn mirror(_explorer: &Explorer) {}

/// Runs a file explorer in `window` until the system shuts down.
pub fn run(window: Arc<Window>) {
    let layout = Layout::new(window.width(), window.height());
    let styles = Styles::new();
    let mut source = FileSystemSource;
    let mut explorer = Explorer::new(layout.rows);

    let mut seen_generation = fs::generation();
    explorer.refresh(&mut source);
    let mut changed = true;
    loop {
        if core::mem::take(&mut changed) {
            window.draw(|canvas| paint(canvas, &explorer, &layout, &styles));
            mirror(&explorer);
        }
        match window.next_event_timeout(REFRESH_INTERVAL_MS) {
            Some(WindowEvent::Close) => break,
            Some(WindowEvent::Key(key)) => changed = explorer.handle_key(&key, &mut source),
            Some(WindowEvent::Wheel(notches)) => {
                let top = explorer.top();
                explorer.scroll((notches as isize).saturating_mul(WHEEL_ROWS));
                changed = explorer.top() != top;
            }
            Some(WindowEvent::MouseDown { x, y, double }) => {
                if UP_BUTTON.contains(x, y) {
                    changed = explorer.go_up(&mut source);
                } else if layout.list.contains(x, y) {
                    let row = ((y - layout.list.y) / ROW_HEIGHT) as usize;
                    changed = explorer.click_row(row, double, &mut source);
                }
            }
            None => {}
        }
        // Something else, such as the command prompt, may have changed the
        // folder that is shown.
        let generation = fs::generation();
        if generation != seen_generation {
            seen_generation = generation;
            explorer.refresh(&mut source);
            changed = true;
        }
    }
}
