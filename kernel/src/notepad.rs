//! Notepad: the program behind the "Notepad" windows, a simple editor for
//! text files.
//!
//! The text itself, with its caret, its selection and its history of
//! changes, is a [`duffos_text::Document`]; this file is what the user sees
//! of it: the menu bar, the line numbers, the scroll bars, the bar for
//! finding text, and the questions about files.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_fs::{FsError, WriteMode, path};
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_text::{Document, Position};

use crate::fs;
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_H, CELL_W, Weight};
use crate::gui::icons::Icon;
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::widgets::{self, Dialog, Edited, Scrollbar, TextField, Touch};
use crate::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::klog::test_line;

/// Title of the window, behind the name of the file.
pub const TITLE: &str = "Notepad";
/// What the log calls the program.
pub const NAME: &str = "notepad";
/// Size of the client area of a new window.
pub const SIZE: (usize, usize) = (660, 460);
/// The smallest client area the program can work with.
pub const MIN_SIZE: (usize, usize) = (380, 260);

/// Files that are larger than this are not opened.
const MAX_FILE_BYTES: u64 = 1 << 20;
/// What a text is called that has no file yet.
const UNTITLED: &str = "Untitled";
/// The name that is offered for it when it is saved.
const UNTITLED_FILE: &str = "Untitled.txt";
/// Where files are looked for and saved first.
const DOCUMENTS: &str = "/Home/Documents";

const CELL: i32 = CELL_W as i32;
/// Height of the menu bar.
const MENU_BAR: i32 = 30;
/// Height of the bar for finding text.
const FIND_BAR: i32 = 40;
/// Height of a line of the text.
const LINE: i32 = 18;
/// Blank space between the line numbers and the text.
const TEXT_INSET: i32 = 8;
/// Lines the text moves by for one notch of the mouse wheel.
const WHEEL_LINES: isize = 3;

const FILE_NEW: u16 = 1;
const FILE_OPEN: u16 = 2;
const FILE_SAVE: u16 = 3;
const FILE_SAVE_AS: u16 = 4;
const FILE_CLOSE: u16 = 5;
const EDIT_FIND: u16 = 10;
const EDIT_FIND_NEXT: u16 = 11;
const EDIT_FIND_PREVIOUS: u16 = 12;

/// The headings of the menu bar.
const HEADINGS: [&str; 2] = ["File", "Edit"];

/// The buttons of the bar for finding text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FindButton {
    Previous,
    Next,
    Close,
}

const FIND_BUTTONS: [FindButton; 3] = [FindButton::Previous, FindButton::Next, FindButton::Close];

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hover {
    Nothing,
    Heading(usize),
    Find(FindButton),
    Vertical,
    Horizontal,
}

/// What the mouse is doing while its left button is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Nothing,
    /// Selecting text.
    Text,
    /// Selecting whole lines, from this one on.
    Lines(usize),
    Vertical,
    Horizontal,
    /// Selecting in the text field of the find bar.
    FindField,
    /// Holding a button of the find bar.
    Find(FindButton),
}

/// Where the parts of the window are.
struct Layout {
    find: Rect,
    /// The line numbers.
    gutter: Rect,
    /// The lines of text: whole lines and whole characters only.
    text: Rect,
    /// Everything between the bars above and the status bar below.
    body: Rect,
    vertical: Rect,
    horizontal: Rect,
    status: Rect,
    rows: usize,
    columns: usize,
}

struct Notepad {
    window: Arc<Window>,
    document: Document,
    /// The file the text belongs to, once it has one.
    path: Option<String>,
    /// Size of the client area.
    size: (i32, i32),
    /// The first line and the first character cell that are shown.
    top: usize,
    left: usize,
    /// Number of cells the longest line takes.
    widest: usize,
    vertical: Scrollbar,
    horizontal: Scrollbar,
    /// The bar for finding text, while it is shown.
    find: Option<TextField>,
    /// Shown in the status bar until the next thing happens.
    message: String,
    /// The window is the one in front.
    focused: bool,
    hover: Hover,
    drag: Drag,
    /// The heading whose menu is open.
    open_heading: Option<usize>,
    /// The heading whose menu was put away by the event before this one.
    closed_heading: Option<usize>,
    /// Something changed that shows.
    stale: bool,
    title: String,
    /// What the test scenarios were last told.
    told: String,
}

/// What became of an event.
#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

/// What a file turned out to be.
enum Loaded {
    Text(Document),
    /// There is no such file yet.
    Missing,
    /// It cannot be shown, for this reason.
    Refused(String),
}

/// The name of a file, for a sentence.
fn name_of(path: &str) -> &str {
    path::file_name(path).unwrap_or(path)
}

/// Reads a file as text.
fn load(path: &str) -> Loaded {
    let name = name_of(path);
    let size = match fs::metadata(path) {
        Ok(found) if found.is_dir => return Loaded::Refused(format!("{name} is a folder, not a file.")),
        Ok(found) => found.size,
        Err(FsError::NotFound) => return Loaded::Missing,
        Err(error) => return Loaded::Refused(format!("{name} could not be read. {}", widgets::explain(error))),
    };
    if size > MAX_FILE_BYTES {
        return Loaded::Refused(format!(
            "{name} is too large for Notepad, which opens files of up to 1 MB. This one has {}.",
            readable_size(size)
        ));
    }
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(size as usize).is_err() {
        return Loaded::Refused(format!("There is not enough memory to open {name}."));
    }
    bytes.resize(size as usize, 0);
    let mut read = 0;
    while read < bytes.len() {
        match fs::read_at(path, read as u64, &mut bytes[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) => {
                return Loaded::Refused(format!("{name} could not be read. {}", widgets::explain(error)));
            }
        }
    }
    bytes.truncate(read);
    // Some programs put a mark in front of the text that says how it is
    // stored; it is not part of the text.
    let text = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let text = match core::str::from_utf8(text) {
        Ok(text) if !text.contains('\0') => text,
        _ => {
            return Loaded::Refused(format!(
                "{name} does not hold text, so Notepad cannot show it. Notepad opens plain text files."
            ));
        }
    };
    match Document::from_text(text) {
        Some(document) => Loaded::Text(document),
        None => Loaded::Refused(format!("{name} is too large for Notepad.")),
    }
}

/// A size in bytes the way one says it.
fn readable_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        let tenths = bytes * 10 / (1024 * 1024);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    }
}

impl Notepad {
    fn new(window: Arc<Window>) -> Self {
        let (width, height) = window.size();
        Self {
            window,
            document: Document::new(),
            path: None,
            size: (width as i32, height as i32),
            top: 0,
            left: 0,
            widest: 0,
            vertical: Scrollbar::new(true),
            horizontal: Scrollbar::new(false),
            find: None,
            message: String::new(),
            focused: true,
            hover: Hover::Nothing,
            drag: Drag::Nothing,
            open_heading: None,
            closed_heading: None,
            stale: true,
            title: String::new(),
            told: String::new(),
        }
    }

    // --- Where things are --------------------------------------------------

    /// The name of the file, or what stands for it.
    fn name(&self) -> &str {
        self.path.as_deref().map_or(UNTITLED, name_of)
    }

    fn heading_rect(&self, index: usize) -> Rect {
        let before: i32 = HEADINGS[..index].iter().map(|heading| font::text_width(heading) + 20).sum();
        Rect::new(6 + before, 3, font::text_width(HEADINGS[index]) + 20, MENU_BAR - 6)
    }

    fn heading_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..HEADINGS.len()).find(|&index| self.heading_rect(index).contains(x, y))
    }

    fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let find_height = if self.find.is_some() { FIND_BAR } else { 0 };
        let find = Rect::new(0, MENU_BAR, width, find_height);
        let status = Rect::new(0, height - theme::STATUS_HEIGHT, width, theme::STATUS_HEIGHT);
        let body = Rect::new(0, find.bottom(), width, (status.y - find.bottom()).max(0));
        let digits = self.document.line_count().max(100).ilog10() as i32 + 1;
        let gutter = Rect::new(0, body.y, (digits + 2) * CELL, body.h);
        let text_x = gutter.right() + TEXT_INSET;

        // A scroll bar takes room, which can make the other one necessary.
        let (mut bar_right, mut bar_below) = (0, 0);
        let mut rows = 1;
        let mut columns = 1;
        for _ in 0..3 {
            rows = ((body.h - 4 - bar_below) / LINE).max(1) as usize;
            columns = ((width - text_x - 2 - bar_right) / CELL).max(1) as usize;
            bar_right = if self.document.line_count() > rows { theme::SCROLLBAR } else { 0 };
            bar_below = if self.widest + 1 > columns { theme::SCROLLBAR } else { 0 };
        }
        Layout {
            find,
            gutter,
            text: Rect::new(text_x, body.y + 2, columns as i32 * CELL, rows as i32 * LINE),
            body,
            vertical: Rect::new(width - theme::SCROLLBAR, body.y, theme::SCROLLBAR, body.h - bar_below),
            horizontal: Rect::new(
                gutter.right(),
                status.y - theme::SCROLLBAR,
                (width - gutter.right() - bar_right).max(0),
                theme::SCROLLBAR,
            ),
            status,
            rows,
            columns,
        }
    }

    /// The field and the buttons of the find bar.
    fn find_field_rect(&self) -> Rect {
        let width = (self.size.0 - 20 - 3 * 34).clamp(80, 300);
        Rect::new(10, MENU_BAR + (FIND_BAR - theme::CONTROL_HEIGHT) / 2, width, theme::CONTROL_HEIGHT)
    }

    fn find_button_rect(&self, button: FindButton) -> Rect {
        let field = self.find_field_rect();
        let index = FIND_BUTTONS.iter().position(|&other| other == button).unwrap_or(0) as i32;
        Rect::new(field.right() + 6 + index * 32, field.y, 28, theme::CONTROL_HEIGHT)
    }

    fn find_button_at(&self, x: i32, y: i32) -> Option<FindButton> {
        self.find.as_ref()?;
        FIND_BUTTONS.into_iter().find(|&button| self.find_button_rect(button).contains(x, y))
    }

    /// Whether the keyboard is in the find bar.
    fn finding(&self) -> bool {
        self.find.as_ref().is_some_and(TextField::is_focused)
    }

    /// Tells the scroll bars what there is to scroll.
    fn arrange(&mut self) {
        let layout = self.layout();
        self.top = self.top.min(self.document.line_count().saturating_sub(layout.rows));
        self.left = self.left.min((self.widest + 1).saturating_sub(layout.columns));
        self.vertical.set(layout.vertical, self.document.line_count(), layout.rows, self.top);
        self.horizontal.set(layout.horizontal, self.widest + 1, layout.columns, self.left);
        let field = self.find_field_rect();
        if let Some(find) = &mut self.find {
            find.place(field);
        }
    }

    /// Moves what is shown so that the caret is in view.
    fn follow_caret(&mut self) {
        let layout = self.layout();
        let caret = self.document.caret();
        if caret.line < self.top {
            self.top = caret.line;
        } else if caret.line >= self.top + layout.rows {
            self.top = caret.line + 1 - layout.rows;
        }
        let cell = self.document.cell(caret.line, caret.column);
        if cell < self.left {
            // A little more than needed, to see what is in front.
            self.left = cell.saturating_sub(4);
        } else if cell >= self.left + layout.columns {
            self.left = cell + 1 - layout.columns;
        }
        self.stale = true;
    }

    /// The place in the text that a point of the window is nearest to.
    fn place_at(&self, x: i32, y: i32) -> Position {
        let layout = self.layout();
        let row = (y - layout.text.y).div_euclid(LINE).clamp(-1, layout.rows as i32);
        let line = (self.top as i32 + row).clamp(0, self.document.line_count() as i32 - 1) as usize;
        let cell = self.left as i32 + (x - layout.text.x + CELL / 2).div_euclid(CELL);
        Position::new(line, self.document.column_at_cell(line, cell.max(0) as usize))
    }

    // --- Drawing -----------------------------------------------------------

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let layout = self.layout();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);

        // The text with its line numbers.
        painter.fill(layout.gutter, theme::CHROME_INACTIVE);
        let caret = self.document.caret();
        let selection = self.document.selection();
        let editing = self.focused && !self.finding();
        for row in 0..layout.rows {
            let line = self.top + row;
            if line >= self.document.line_count() {
                break;
            }
            let y = layout.text.y + row as i32 * LINE;
            let baseline = y + (LINE - CELL_H as i32) / 2;
            let current = line == caret.line;
            if current && selection.is_none() && editing {
                painter.fill(Rect::new(layout.gutter.right(), y, bounds.w - layout.gutter.right(), LINE), theme::HOVER);
            }
            let number = format!("{}", line + 1);
            painter.text(
                layout.gutter.right() - CELL - font::text_width(&number),
                baseline,
                &number,
                if current { theme::TEXT_MUTED } else { theme::TEXT_FAINT },
            );
            if let Some((start, end)) = selection
                && line >= start.line
                && line <= end.line
            {
                let length = self.document.line(line).len();
                let from = if line == start.line { self.document.cell(line, start.column) } else { 0 };
                // A selection that goes on in the next line takes the end
                // of this one with it.
                let to = if line == end.line {
                    self.document.cell(line, end.column)
                } else {
                    self.document.cell(line, length) + 1
                };
                let shown = |cell: usize| cell.clamp(self.left, self.left + layout.columns) - self.left;
                let (from, to) = (shown(from) as i32, shown(to) as i32);
                if to > from {
                    let color = if self.focused { theme::SELECTION } else { theme::HOVER };
                    painter.fill(Rect::new(layout.text.x + from * CELL, y, (to - from) * CELL, LINE), color);
                }
            }
            let shown = widgets::cells_of(self.document.line(line), self.left, layout.columns);
            painter.text(layout.text.x, baseline, &shown, theme::TEXT);
            if current && editing {
                let cell = self.document.cell(line, caret.column);
                if cell >= self.left && cell <= self.left + layout.columns {
                    let x = layout.text.x + (cell - self.left) as i32 * CELL;
                    painter.fill(Rect::new(x - 1, y + 1, 2, LINE - 2), theme::TEXT);
                }
            }
        }
        self.vertical.paint(&mut painter, self.hover == Hover::Vertical);
        self.horizontal.paint(&mut painter, self.hover == Hover::Horizontal);

        // The menu bar.
        painter.fill(Rect::new(0, 0, bounds.w, MENU_BAR), theme::SURFACE);
        painter.fill(Rect::new(0, MENU_BAR - 1, bounds.w, 1), theme::DIVIDER);
        for (index, heading) in HEADINGS.iter().enumerate() {
            let area = self.heading_rect(index);
            if self.open_heading == Some(index) {
                painter.round(area, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Hover::Heading(index) {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER);
            }
            painter.text(area.x + 10, text_y(area), heading, theme::TEXT);
        }

        // The bar for finding text.
        if let Some(find) = &self.find {
            painter.fill(layout.find, theme::SURFACE);
            painter.fill(Rect::new(0, layout.find.bottom() - 1, bounds.w, 1), theme::DIVIDER);
            find.paint(&mut painter);
            for (button, icon) in [
                (FindButton::Previous, Icon::ChevronUp),
                (FindButton::Next, Icon::ChevronDown),
                (FindButton::Close, Icon::Close),
            ] {
                let touch = Touch::new(self.hover == Hover::Find(button), self.drag == Drag::Find(button));
                widgets::icon_button(&mut painter, self.find_button_rect(button), icon, touch);
            }
        }

        // The status bar.
        painter.fill(layout.status, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, layout.status.y, bounds.w, 1), theme::DIVIDER);
        let lines = match self.document.line_count() {
            1 => String::from("1 line"),
            count => format!("{count} lines"),
        };
        let lines_x = bounds.w - theme::PADDING - font::text_width(&lines);
        let place;
        let words = if self.message.is_empty() {
            place = format!("Line {}, Column {}", caret.line + 1, caret.column + 1);
            &place
        } else {
            &self.message
        };
        painter.text_fitted(
            theme::PADDING,
            text_y(layout.status) + 1,
            words,
            lines_x - 2 * theme::PADDING,
            theme::TEXT_MUTED,
            Weight::Regular,
        );
        painter.text(lines_x, text_y(layout.status) + 1, &lines, theme::TEXT_MUTED);
    }

    /// Brings the window up to date with the text.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.arrange();
        let title = format!(
            "{}{} - {TITLE}",
            if self.document.is_modified() { "*" } else { "" },
            self.name()
        );
        if title != self.title {
            self.window.set_title(&title);
            test_line!("notepad", "title: {title}");
            self.title = title;
        }
        self.window.set_unsaved(self.document.is_modified());
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if cfg!(feature = "test-mirror") {
            let caret = self.document.caret();
            let selected: String = self.document.selected_text().unwrap_or_default().chars().take(60).collect();
            let told = format!(
                "line {} column {} of {} lines, selected {selected:?}, status {:?}",
                caret.line + 1,
                caret.column + 1,
                self.document.line_count(),
                self.message
            );
            if told != self.told {
                test_line!("notepad", "{told}");
                self.told = told;
            }
        }
    }

    // --- Questions ---------------------------------------------------------

    /// Shows a dialog over the window and returns the number of the button
    /// the user chose.
    fn ask(&mut self, mut dialog: Dialog) -> usize {
        self.arrange();
        let window = self.window.clone();
        let choice = dialog.run(&window, &mut |canvas| self.paint(canvas));
        self.after_panel();
        choice
    }

    /// The window is the program's own again.
    fn after_panel(&mut self) {
        self.drag = Drag::Nothing;
        self.hover = Hover::Nothing;
        self.vertical.release();
        self.horizontal.release();
        self.stale = true;
    }

    fn tell(&mut self, title: &str, text: &str) {
        self.ask(Dialog::message(title, text).warning());
    }

    /// Before the text is given up: asks whether to save it, if it has
    /// changes that are not saved. Returns whether the text may go.
    /// `closing` says that it is the window that is about to close.
    fn may_discard(&mut self, closing: bool) -> bool {
        if !self.document.is_modified() {
            return true;
        }
        if closing {
            self.window.close_prompting();
        }
        let text = format!("Do you want to save the changes to {}?", self.name());
        let mut dialog = Dialog::confirm("Unsaved changes", &text, &["Save", "Don't save", "Cancel"]);
        if closing {
            dialog = dialog.for_closing();
        }
        match self.ask(dialog) {
            0 => self.save(),
            1 => true,
            _ => false,
        }
    }

    // --- Files -------------------------------------------------------------

    /// Shows another text in the window.
    fn show(&mut self, document: Document, path: Option<String>) {
        self.document = document;
        self.path = path;
        self.widest = self.document.widest_line();
        self.top = 0;
        self.left = 0;
        self.message.clear();
        self.stale = true;
    }

    fn new_text(&mut self) {
        if self.may_discard(false) {
            self.show(Document::new(), None);
        }
    }

    /// Opens a file. The text that is shown stays if the file cannot be.
    fn open(&mut self, path: &str) {
        let path = path::normalize(path::ROOT, path);
        match load(&path) {
            Loaded::Text(document) => {
                test_line!("notepad", "opened {path} ({} lines)", document.line_count());
                self.show(document, Some(path));
            }
            Loaded::Missing => {
                test_line!("notepad", "new file {path}");
                self.show(Document::new(), Some(path));
                self.message = String::from("This file does not exist yet. It is made when you save.");
            }
            Loaded::Refused(why) => {
                test_line!("notepad", "refused {path}");
                self.tell("Notepad cannot open this file", &why);
            }
        }
    }

    /// The folder to start looking for files in.
    fn start_folder(&self) -> String {
        match &self.path {
            Some(path) => String::from(path::parent(path)),
            None if matches!(fs::metadata(DOCUMENTS), Ok(found) if found.is_dir) => String::from(DOCUMENTS),
            None => String::from(path::ROOT),
        }
    }

    fn open_dialog(&mut self) {
        if !self.may_discard(false) {
            return;
        }
        self.arrange();
        let window = self.window.clone();
        let folder = self.start_folder();
        let chosen = widgets::pick_file(&window, &mut |canvas| self.paint(canvas), false, &folder, "");
        self.after_panel();
        if let Some(path) = chosen {
            self.open(&path);
        }
    }

    /// Saves the text in its file; asks for one if it has none. Returns
    /// whether the text is saved now.
    fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(path) => self.write(path),
            None => self.save_as(),
        }
    }

    /// Asks where to save the text, and saves it there.
    fn save_as(&mut self) -> bool {
        let mut folder = self.start_folder();
        let mut name = String::from(self.path.as_deref().map_or(UNTITLED_FILE, name_of));
        loop {
            self.arrange();
            let window = self.window.clone();
            let chosen = widgets::pick_file(&window, &mut |canvas| self.paint(canvas), true, &folder, &name);
            self.after_panel();
            let Some(mut target) = chosen else {
                return false;
            };
            // A name without an ending gets the one of text files.
            if !name_of(&target).contains('.') {
                target.push_str(".txt");
            }
            let taken = fs::metadata(&target).is_ok();
            if taken && self.path.as_deref() != Some(target.as_str()) {
                let text = format!("There is already a file called {} here. Do you want to replace it?", name_of(&target));
                let dialog = Dialog::confirm("Replace the file?", &text, &["Replace", "Cancel"]).warning();
                if self.ask(dialog) != 0 {
                    // Back to choosing, where the user left off.
                    folder = String::from(path::parent(&target));
                    name = String::from(name_of(&target));
                    continue;
                }
            }
            return self.write(target);
        }
    }

    /// Writes the text to a file. Returns whether that worked.
    fn write(&mut self, path: String) -> bool {
        let text = self.document.text();
        match fs::write(&path, text.as_bytes(), WriteMode::Replace) {
            Ok(()) => {
                test_line!("notepad", "saved {path} ({} bytes)", text.len());
                self.document.mark_saved();
                self.message = format!("Saved as {}.", name_of(&path));
                self.path = Some(path);
                self.stale = true;
                true
            }
            Err(error) => {
                test_line!("notepad", "not saved {path}: {error}");
                let text = format!("{} could not be saved. {}", name_of(&path), widgets::explain(error));
                self.tell("The file was not saved", &text);
                false
            }
        }
    }

    // --- Editing and finding -----------------------------------------------

    /// After something was done to the text.
    fn edited(&mut self, edited: Edited) {
        match edited {
            Edited::No => return,
            Edited::Caret => self.message.clear(),
            Edited::Text => {
                self.widest = self.document.widest_line();
                self.message.clear();
            }
            Edited::Refused(why) => {
                self.message = String::from(why);
                self.stale = true;
                return;
            }
        }
        self.follow_caret();
    }

    fn show_find(&mut self) {
        let selected = self.document.selected_text().filter(|text| !text.contains('\n'));
        let find = self.find.get_or_insert_with(|| TextField::new("Find in the text").with_icon(Icon::Search));
        // What is selected is most likely what is looked for.
        if let Some(selected) = selected {
            find.set_text(&selected);
        }
        find.select_all();
        find.set_focused(true);
        self.message.clear();
        self.stale = true;
        self.arrange();
        self.follow_caret();
    }

    fn hide_find(&mut self) {
        self.find = None;
        self.message.clear();
        self.stale = true;
    }

    /// Goes to the next place where the text of the find bar is, or to the
    /// one before.
    fn find_step(&mut self, forward: bool) {
        let needle = self.find.as_ref().map(TextField::text).unwrap_or_default();
        if needle.is_empty() {
            self.show_find();
            return;
        }
        self.look_for(&needle, forward);
    }

    fn look_for(&mut self, needle: &str, forward: bool) {
        if self.document.find(needle, forward) {
            self.message.clear();
            self.follow_caret();
        } else {
            self.message = format!("\"{needle}\" is not in the text.");
            self.stale = true;
        }
    }

    /// The text of the find bar changed: shows the first place from the
    /// caret on where it is.
    fn find_as_typed(&mut self) {
        let needle = self.find.as_ref().map(TextField::text).unwrap_or_default();
        if let Some((start, _)) = self.document.selection() {
            // From where the last one was found, so that typing on stays
            // at the same place while it still fits.
            self.document.move_to(start, false);
        }
        if needle.is_empty() {
            self.message.clear();
            self.stale = true;
        } else {
            self.look_for(&needle, true);
        }
    }

    // --- Menus -------------------------------------------------------------

    fn open_menu(&mut self, index: usize) {
        let items = match index {
            0 => alloc::vec![
                MenuItem::new(FILE_NEW, "New").shortcut("Ctrl+N"),
                MenuItem::new(FILE_OPEN, "Open...").shortcut("Ctrl+O"),
                MenuItem::separator(),
                MenuItem::new(FILE_SAVE, "Save").shortcut("Ctrl+S"),
                MenuItem::new(FILE_SAVE_AS, "Save as...").shortcut("Ctrl+Shift+S"),
                MenuItem::separator(),
                MenuItem::new(FILE_CLOSE, "Close").shortcut("Alt+F4"),
            ],
            _ => {
                let mut items = widgets::edit_menu_items(&self.document, true);
                items.push(MenuItem::separator());
                items.push(MenuItem::new(EDIT_FIND, "Find...").shortcut("Ctrl+F"));
                items.push(MenuItem::new(EDIT_FIND_NEXT, "Find next").shortcut("F3"));
                items.push(MenuItem::new(EDIT_FIND_PREVIOUS, "Find previous").shortcut("Shift+F3"));
                items
            }
        };
        let heading = self.heading_rect(index);
        self.window.popup_menu(heading.x, MENU_BAR - 2, items);
        self.open_heading = Some(index);
        self.stale = true;
    }

    fn command(&mut self, id: u16) {
        match id {
            FILE_NEW => self.new_text(),
            FILE_OPEN => self.open_dialog(),
            FILE_SAVE => {
                self.save();
            }
            FILE_SAVE_AS => {
                self.save_as();
            }
            // The same as the button in the title bar.
            FILE_CLOSE => self.window.request_close(),
            EDIT_FIND => self.show_find(),
            EDIT_FIND_NEXT => self.find_step(true),
            EDIT_FIND_PREVIOUS => self.find_step(false),
            other => {
                let edited = widgets::edit_menu(&mut self.document, other);
                self.edited(edited);
            }
        }
    }

    // --- Keyboard and mouse --------------------------------------------------

    fn key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.ctrl && !key.modifiers.alt;
        let shift = key.modifiers.shift;
        if key.modifiers.alt && !key.modifiers.ctrl {
            match key.key {
                Key::Character('f') => self.open_menu(0),
                Key::Character('e') => self.open_menu(1),
                _ => {}
            }
            return;
        }
        match key.key {
            Key::Character('n') if ctrl => self.new_text(),
            Key::Character('o') if ctrl => self.open_dialog(),
            Key::Character('s') if ctrl && shift => {
                self.save_as();
            }
            Key::Character('s') if ctrl => {
                self.save();
            }
            Key::Character('f') if ctrl => self.show_find(),
            Key::Function(3) => self.find_step(!shift),
            Key::Escape if self.find.is_some() => self.hide_find(),
            Key::Escape => {
                self.document.clear_selection();
                self.message.clear();
                self.stale = true;
            }
            Key::Enter if self.finding() => self.find_step(!shift),
            _ if self.finding() => {
                let edited = self.find.as_mut().map_or(Edited::No, |find| find.key(&key));
                match edited {
                    Edited::Text => self.find_as_typed(),
                    Edited::No => {}
                    _ => self.stale = true,
                }
            }
            _ => {
                let page = self.layout().rows.saturating_sub(1).max(1);
                let edited = widgets::edit_key(&mut self.document, &key, true, page);
                self.edited(edited);
            }
        }
    }

    fn scroll_to(&mut self, top: usize) {
        self.top = top;
        self.stale = true;
    }

    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8, extend: bool, closed: Option<usize>) {
        let layout = self.layout();
        if let Some(index) = self.heading_at(x, y) {
            // A press on the heading of the menu that is open puts the
            // menu away, and that has happened already. The right button
            // opens a menu here like the left one.
            if button != MouseButton::Middle && closed != Some(index) {
                self.open_menu(index);
            }
            return;
        }
        let in_find_field = self.find.as_ref().is_some_and(|find| find.contains(x, y));
        if in_find_field {
            if let Some(find) = &mut self.find {
                find.set_focused(true);
                match button {
                    MouseButton::Left => {
                        find.press(x, clicks, extend);
                        self.drag = Drag::FindField;
                    }
                    MouseButton::Right => self.window.popup_menu(x, y, find.menu_items()),
                    MouseButton::Middle => {}
                }
            }
            self.stale = true;
            return;
        }
        if button == MouseButton::Right && !layout.body.contains(x, y) {
            // Beside the text (the status bar, a scroll bar, the bar with
            // the menus): the menu is about the text that has the keyboard.
            let items = match &self.find {
                Some(find) if self.finding() => find.menu_items(),
                _ => widgets::edit_menu_items(&self.document, true),
            };
            self.window.popup_menu(x, y, items);
            return;
        }
        if button == MouseButton::Left {
            if let Some(which) = self.find_button_at(x, y) {
                self.drag = Drag::Find(which);
                self.hover = Hover::Find(which);
                self.stale = true;
                return;
            }
            if self.vertical.contains(x, y) {
                self.drag = Drag::Vertical;
                if let Some(top) = self.vertical.press(x, y) {
                    self.scroll_to(top);
                }
                self.stale = true;
                return;
            }
            if self.horizontal.contains(x, y) {
                self.drag = Drag::Horizontal;
                if let Some(left) = self.horizontal.press(x, y) {
                    self.left = left;
                }
                self.stale = true;
                return;
            }
        }
        if !layout.body.contains(x, y) {
            return;
        }
        // The text has the keyboard from here on.
        if let Some(find) = &mut self.find {
            find.set_focused(false);
        }
        let place = self.place_at(x, y);
        match button {
            MouseButton::Left if layout.gutter.contains(x, y) => {
                self.select_lines(place.line, place.line);
                self.drag = Drag::Lines(place.line);
            }
            MouseButton::Left => {
                match clicks {
                    1 => self.document.move_to(place, extend),
                    2 => self.document.select_word(place),
                    _ => self.document.select_line(place.line),
                }
                self.drag = Drag::Text;
                self.edited(Edited::Caret);
            }
            MouseButton::Right => {
                // A press beside what is selected moves the caret there
                // first, so that the menu is about the place it opens at.
                let inside = self
                    .document
                    .selection()
                    .is_some_and(|(start, end)| place >= start && place <= end);
                if !inside {
                    self.document.move_to(place, false);
                    self.edited(Edited::Caret);
                }
                self.window.popup_menu(x, y, widgets::edit_menu_items(&self.document, true));
                self.stale = true;
            }
            MouseButton::Middle => {}
        }
    }

    /// Selects the lines from `anchor` to `line`, whichever comes first.
    fn select_lines(&mut self, anchor: usize, line: usize) {
        let last = self.document.line_count() - 1;
        let end_of = |line: usize| {
            if line < last { Position::new(line + 1, 0) } else { Position::new(line, usize::MAX) }
        };
        if line >= anchor {
            self.document.move_to(Position::new(anchor, 0), false);
            self.document.move_to(end_of(line), true);
        } else {
            self.document.move_to(end_of(anchor), false);
            self.document.move_to(Position::new(line, 0), true);
        }
        self.edited(Edited::Caret);
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        match self.drag {
            Drag::Text => {
                let place = self.place_at(x, y);
                if place != self.document.caret() {
                    self.document.move_to(place, true);
                    self.edited(Edited::Caret);
                }
            }
            Drag::Lines(anchor) => {
                let line = self.place_at(x, y).line;
                self.select_lines(anchor, line);
            }
            Drag::Vertical => {
                if let Some(top) = self.vertical.drag(x, y) {
                    self.scroll_to(top);
                }
            }
            Drag::Horizontal => {
                if let Some(left) = self.horizontal.drag(x, y) {
                    self.left = left;
                    self.stale = true;
                }
            }
            Drag::FindField => {
                if let Some(find) = &mut self.find {
                    find.drag(x);
                    self.stale = true;
                }
            }
            Drag::Find(_) | Drag::Nothing => {
                let layout = self.layout();
                let hover = if let Some(index) = self.heading_at(x, y) {
                    Hover::Heading(index)
                } else if let Some(button) = self.find_button_at(x, y) {
                    Hover::Find(button)
                } else if self.vertical.contains(x, y) {
                    Hover::Vertical
                } else if self.horizontal.contains(x, y) {
                    Hover::Horizontal
                } else {
                    Hover::Nothing
                };
                if hover != self.hover {
                    self.hover = hover;
                    self.stale = true;
                }
                let over_text = hover == Hover::Nothing
                    && (self.find.as_ref().is_some_and(|find| find.contains(x, y))
                        || (layout.body.contains(x, y) && x >= layout.gutter.right()));
                self.window.set_cursor(if over_text { Cursor::Text } else { Cursor::Arrow });
            }
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        let drag = core::mem::replace(&mut self.drag, Drag::Nothing);
        self.vertical.release();
        self.horizontal.release();
        if let Some(find) = &mut self.find {
            find.release();
        }
        match drag {
            Drag::Find(button) if self.find_button_at(x, y) == Some(button) => match button {
                FindButton::Previous => self.find_step(false),
                FindButton::Next => self.find_step(true),
                FindButton::Close => self.hide_find(),
            },
            Drag::Nothing | Drag::Text | Drag::Lines(_) => {}
            _ => self.stale = true,
        }
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        let closed = self.closed_heading.take();
        match event {
            WindowEvent::Close => return Flow::End,
            WindowEvent::CloseRequest => {
                if self.may_discard(true) {
                    return Flow::End;
                }
                self.window.close_declined();
            }
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => self.mouse_down(x, y, button, clicks, modifiers.shift, closed),
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => self.mouse_up(x, y),
            WindowEvent::MouseUp { .. } => {}
            WindowEvent::MouseLeave => {
                if self.hover != Hover::Nothing {
                    self.hover = Hover::Nothing;
                    self.stale = true;
                }
            }
            WindowEvent::Wheel { delta, .. } => {
                let last = self.document.line_count().saturating_sub(self.layout().rows);
                let top = self.top.saturating_add_signed(delta as isize * WHEEL_LINES).min(last);
                if top != self.top {
                    self.scroll_to(top);
                }
            }
            WindowEvent::Menu(chosen) => {
                self.closed_heading = self.open_heading.take();
                self.stale = true;
                if let Some(id) = chosen {
                    self.closed_heading = None;
                    // The menu of the find bar is about its own text.
                    let for_find = self.finding() && id >= widgets::MENU_UNDO;
                    if for_find {
                        let edited = self.find.as_mut().map_or(Edited::No, |find| find.menu(id));
                        if edited == Edited::Text {
                            self.find_as_typed();
                        }
                    } else {
                        self.command(id);
                    }
                }
            }
        }
        Flow::Go
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed. `open` is the file to start with.
pub fn run(window: Arc<Window>, open: Option<String>) {
    let mut notepad = Notepad::new(window);
    notepad.refresh();
    if let Some(path) = open {
        notepad.open(&path);
    }
    loop {
        notepad.refresh();
        let mut event = notepad.window.next_event();
        // Everything that has piled up, before the window is drawn again.
        loop {
            if notepad.handle(event) == Flow::End {
                return;
            }
            match notepad.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}
