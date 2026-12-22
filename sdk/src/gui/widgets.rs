//! The parts the windows of the programs are built from: buttons, scroll
//! bars, text fields, and the panels that ask the user something in the
//! middle of a window.
//!
//! Nothing here keeps the program waiting on its own: a button or a scroll
//! bar is drawn and asked where it is, and the program decides what a click
//! means. The exception are the panels ([`Dialog`], [`Chooser`] and
//! [`pick_file`]), which take over the window until the user has answered.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, Metadata, path, sort_entries};
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_text::{Document, Position, TAB_WIDTH};

use super::canvas::{Canvas, Rect};
use super::font::{self, CELL_H, CELL_W, Weight};
use super::icons::{self, Icon};
use super::menu::MenuItem;
use super::painter::{Painter, text_y};
use super::theme;
use super::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::{clipboard, files as fs, test_line};

/// Width of a character in pixels.
const CELL: i32 = CELL_W as i32;

// --- Editing text ------------------------------------------------------------

/// Numbers of the menu items for editing text. Programs number their own
/// items below these.
pub const MENU_UNDO: u16 = 0xFF00;
pub const MENU_REDO: u16 = 0xFF01;
pub const MENU_CUT: u16 = 0xFF02;
pub const MENU_COPY: u16 = 0xFF03;
pub const MENU_PASTE: u16 = 0xFF04;
pub const MENU_SELECT_ALL: u16 = 0xFF05;
/// The first of the items that stand for the buttons of a panel, in the
/// menu the right button opens beside its text field.
const MENU_ANSWER: u16 = 0xFE00;

/// What a key or a menu item did to a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edited {
    /// Nothing: it was not about the text.
    No,
    /// The caret or the selection moved.
    Caret,
    /// The text changed.
    Text,
    /// It could not be done, for the reason given.
    Refused(&'static str),
}

const TOO_MUCH_TO_COPY: &str = "There is too much text selected to copy it.";
const TOO_MUCH_TO_PASTE: &str = "There is no room for that much text.";

/// Puts the selected text on the clipboard.
fn copy(document: &Document) -> Edited {
    match document.selected_text() {
        Some(text) if clipboard::set_text(&text) => Edited::Caret,
        Some(_) => Edited::Refused(TOO_MUCH_TO_COPY),
        None => Edited::No,
    }
}

/// Moves the selected text to the clipboard.
fn cut(document: &mut Document) -> Edited {
    match copy(document) {
        // Only what is on the clipboard may go.
        Edited::Caret => {
            document.delete_selection();
            Edited::Text
        }
        other => other,
    }
}

/// Types the text of the clipboard.
fn paste(document: &mut Document) -> Edited {
    match clipboard::text() {
        Some(text) if text.is_empty() => Edited::No,
        Some(text) if document.insert(&text) => Edited::Text,
        Some(_) => Edited::Refused(TOO_MUCH_TO_PASTE),
        None => Edited::No,
    }
}

fn changed(done: bool) -> Edited {
    if done { Edited::Text } else { Edited::No }
}

/// Carries out a key in a text: typing, removing, moving the caret,
/// selecting, undoing and the clipboard. This is what makes every place
/// where text is typed behave the same.
///
/// `multiline` says whether Enter, Tab and the keys that go from line to
/// line are for the text; `page` is the number of lines Page Up and Page
/// Down move by.
pub fn edit_key(document: &mut Document, key: &KeyEvent, multiline: bool, page: usize) -> Edited {
    if !key.pressed || key.modifiers.alt {
        return Edited::No;
    }
    let shift = key.modifiers.shift;
    let page = page.max(1) as isize;
    if key.modifiers.ctrl {
        return match key.key {
            Key::Character('a') => {
                document.select_all();
                Edited::Caret
            }
            Key::Character('c') | Key::Insert => copy(document),
            Key::Character('x') => cut(document),
            Key::Character('v') => paste(document),
            Key::Character('z') if shift => changed(document.redo()),
            Key::Character('z') => changed(document.undo()),
            Key::Character('y') => changed(document.redo()),
            Key::Left => {
                document.move_word_left(shift);
                Edited::Caret
            }
            Key::Right => {
                document.move_word_right(shift);
                Edited::Caret
            }
            Key::Home => {
                document.move_to_start(shift);
                Edited::Caret
            }
            Key::End => {
                document.move_to_end(shift);
                Edited::Caret
            }
            Key::Backspace => {
                if document.selection().is_none() {
                    document.move_word_left(true);
                }
                changed(document.delete_selection())
            }
            Key::Delete => {
                if document.selection().is_none() {
                    document.move_word_right(true);
                }
                changed(document.delete_selection())
            }
            _ => Edited::No,
        };
    }
    match key.key {
        Key::Left => document.move_left(shift),
        Key::Right => document.move_right(shift),
        Key::Home => document.move_home(shift),
        Key::End => document.move_end(shift),
        Key::Up if multiline => document.move_lines(-1, shift),
        Key::Down if multiline => document.move_lines(1, shift),
        Key::PageUp if multiline => document.move_lines(-page, shift),
        Key::PageDown if multiline => document.move_lines(page, shift),
        Key::Backspace => return changed(document.backspace()),
        Key::Delete if shift => return cut(document),
        Key::Delete => return changed(document.delete()),
        Key::Insert if shift => return paste(document),
        Key::Enter if multiline => return insert(document, "\n"),
        Key::Tab if multiline && !shift => return insert(document, "\t"),
        Key::Character(_) => {
            let Some(ch) = key.character.filter(|ch| !ch.is_control()) else {
                return Edited::No;
            };
            let mut buffer = [0u8; 4];
            return insert(document, ch.encode_utf8(&mut buffer));
        }
        _ => return Edited::No,
    }
    Edited::Caret
}

fn insert(document: &mut Document, text: &str) -> Edited {
    if document.insert(text) {
        Edited::Text
    } else {
        Edited::Refused(TOO_MUCH_TO_PASTE)
    }
}

/// The items for editing text, for a menu. `history` adds the two for
/// taking changes back.
pub fn edit_menu_items(document: &Document, history: bool) -> Vec<MenuItem> {
    let selected = document.selection().is_some();
    let mut items = Vec::new();
    if history {
        items.push(MenuItem::new(MENU_UNDO, "Undo").shortcut("Ctrl+Z").enabled(document.can_undo()));
        items.push(MenuItem::new(MENU_REDO, "Redo").shortcut("Ctrl+Y").enabled(document.can_redo()));
        items.push(MenuItem::separator());
    }
    items.push(MenuItem::new(MENU_CUT, "Cut").shortcut("Ctrl+X").enabled(selected));
    items.push(MenuItem::new(MENU_COPY, "Copy").shortcut("Ctrl+C").enabled(selected));
    items.push(MenuItem::new(MENU_PASTE, "Paste").shortcut("Ctrl+V").enabled(clipboard::has_text()));
    items.push(MenuItem::separator());
    items.push(MenuItem::new(MENU_SELECT_ALL, "Select all").shortcut("Ctrl+A").enabled(!document.is_empty()));
    items
}

/// Carries out one of the items of [`edit_menu_items`].
pub fn edit_menu(document: &mut Document, id: u16) -> Edited {
    match id {
        MENU_UNDO => changed(document.undo()),
        MENU_REDO => changed(document.redo()),
        MENU_CUT => cut(document),
        MENU_COPY => copy(document),
        MENU_PASTE => paste(document),
        MENU_SELECT_ALL => {
            document.select_all();
            Edited::Caret
        }
        _ => Edited::No,
    }
}

/// What a line of text shows in the `cells` character cells from cell
/// `first` on. Tabs are made into the blanks they stand for.
pub fn cells_of(line: &[char], first: usize, cells: usize) -> String {
    let mut shown = String::new();
    let mut cell = 0;
    for &ch in line {
        if cell >= first + cells {
            break;
        }
        let (width, ch) = if ch == '\t' { (TAB_WIDTH - cell % TAB_WIDTH, ' ') } else { (1, ch) };
        for _ in 0..width {
            if cell >= first && cell < first + cells {
                shown.push(ch);
            }
            cell += 1;
        }
    }
    shown
}

// --- Buttons -----------------------------------------------------------------

/// How much a button stands out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// White with a line around it.
    Plain,
    /// In the accent colour: what the user most likely wants.
    Primary,
    /// Nothing but its label until the pointer is over it.
    Quiet,
}

/// What the user is doing with a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touch {
    /// The pointer is over it.
    pub hovered: bool,
    /// The mouse button went down on it and is still held.
    pub pressed: bool,
    /// It cannot be used right now.
    pub disabled: bool,
    /// The keyboard is on it.
    pub focused: bool,
}

impl Touch {
    pub fn new(hovered: bool, pressed: bool) -> Self {
        Self {
            hovered,
            pressed: pressed && hovered,
            ..Self::default()
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }
}

/// Draws the background of a button and returns the colour for what is on
/// it.
fn button_face(painter: &mut Painter<'_, '_>, rect: Rect, look: Look, touch: Touch) -> super::color::Color {
    let active = !touch.disabled;
    let content = match look {
        Look::Primary => {
            let fill = if !active {
                theme::BORDER
            } else if touch.pressed {
                theme::ACCENT.blend(theme::TEXT, 70)
            } else if touch.hovered {
                theme::ACCENT.blend(theme::SURFACE, 40)
            } else {
                theme::ACCENT
            };
            painter.round(rect, theme::RADIUS_CONTROL, fill);
            theme::ON_ACCENT
        }
        Look::Plain => {
            let fill = if active && touch.pressed {
                theme::PRESSED
            } else if active && touch.hovered {
                theme::HOVER
            } else {
                theme::SURFACE
            };
            painter.panel(rect, theme::RADIUS_CONTROL, fill, theme::BORDER);
            if active { theme::TEXT } else { theme::TEXT_FAINT }
        }
        Look::Quiet => {
            if active && touch.pressed {
                painter.round(rect, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if active && touch.hovered {
                painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            if active { theme::TEXT } else { theme::TEXT_FAINT }
        }
    };
    if touch.focused && active {
        painter.stroke(rect.inset(-2), theme::RADIUS_CONTROL + 2, theme::ACCENT);
    }
    content
}

/// A button with a word on it.
pub fn button(painter: &mut Painter<'_, '_>, rect: Rect, label: &str, look: Look, touch: Touch) {
    let color = button_face(painter, rect, look, touch);
    let width = font::text_width(label).min(rect.w - 8);
    painter.text_fitted(rect.x + (rect.w - width) / 2, text_y(rect), label, width, color, Weight::Regular);
}

/// A button with a picture on it.
pub fn icon_button(painter: &mut Painter<'_, '_>, rect: Rect, icon: Icon, touch: Touch) {
    let color = button_face(painter, rect, Look::Quiet, touch);
    painter.icon_centred(icon, icons::SMALL, rect, color);
}

/// A button with a picture and a word on it.
pub fn icon_text_button(painter: &mut Painter<'_, '_>, rect: Rect, icon: Icon, label: &str, look: Look, touch: Touch) {
    let color = button_face(painter, rect, look, touch);
    let side = icons::SMALL as i32;
    let x = rect.x + (rect.w - side - 6 - font::text_width(label)) / 2;
    painter.icon(icon, icons::SMALL, x, rect.y + (rect.h - side) / 2, color);
    painter.text(x + side + 6, text_y(rect), label, color);
}

/// How wide a button with this word on it is.
pub fn button_width(label: &str) -> i32 {
    (font::text_width(label) + 28).max(84)
}

/// Width and height of a switch.
pub const SWITCH_SIZE: (i32, i32) = (40, 22);

/// A switch: something that is either on or off. `rect` is of
/// [`SWITCH_SIZE`].
pub fn switch(painter: &mut Painter<'_, '_>, rect: Rect, on: bool, touch: Touch) {
    let track = match (on, touch.hovered) {
        (true, false) => theme::ACCENT,
        (true, true) => theme::ACCENT.blend(theme::SURFACE, 40),
        (false, false) => theme::BORDER,
        (false, true) => theme::BORDER.blend(theme::TEXT, 40),
    };
    painter.round(rect, rect.h / 2, track);
    let side = rect.h - 6;
    let x = if on { rect.right() - 3 - side } else { rect.x + 3 };
    painter.round(Rect::new(x, rect.y + 3, side, side), side / 2, theme::SURFACE);
    if touch.focused {
        painter.stroke(rect.inset(-3), rect.h / 2 + 3, theme::ACCENT);
    }
}

// --- Scroll bars -------------------------------------------------------------

/// The shortest a handle of a scroll bar gets, in pixels.
const MIN_HANDLE: i32 = 24;

/// A scroll bar: shows which part of something long is in view, and moves
/// it. What it counts (lines, characters, pixels) is up to the program.
pub struct Scrollbar {
    vertical: bool,
    rect: Rect,
    /// How much there is in all, how much of it fits into the view, and
    /// where the view begins.
    total: usize,
    visible: usize,
    position: usize,
    /// While the handle is dragged: where on the handle the pointer holds
    /// it, in pixels from its start.
    grip: Option<i32>,
}

impl Scrollbar {
    pub const fn new(vertical: bool) -> Self {
        Self {
            vertical,
            rect: Rect::new(0, 0, 0, 0),
            total: 0,
            visible: 0,
            position: 0,
            grip: None,
        }
    }

    /// Tells the bar where it is and what it stands for.
    pub fn set(&mut self, rect: Rect, total: usize, visible: usize, position: usize) {
        self.rect = rect;
        self.total = total;
        self.visible = visible;
        self.position = position.min(self.last());
    }

    /// The last place the view can begin at.
    fn last(&self) -> usize {
        self.total.saturating_sub(self.visible)
    }

    /// Whether there is more than fits into the view.
    pub fn needed(&self) -> bool {
        self.total > self.visible && !self.rect.is_empty()
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.needed() && self.rect.contains(x, y)
    }

    /// Whether the handle is being dragged.
    pub fn dragging(&self) -> bool {
        self.grip.is_some()
    }

    fn track(&self) -> i32 {
        if self.vertical { self.rect.h } else { self.rect.w }
    }

    fn along(&self, x: i32, y: i32) -> i32 {
        if self.vertical { y - self.rect.y } else { x - self.rect.x }
    }

    /// Where the handle begins on the track and how long it is.
    fn handle(&self) -> (i32, i32) {
        let track = self.track();
        if !self.needed() {
            return (0, track);
        }
        let length = ((track as i64 * self.visible as i64 / self.total as i64) as i32)
            .max(MIN_HANDLE)
            .min(track);
        let travel = (track - length) as i64;
        let start = (travel * self.position as i64 / self.last().max(1) as i64) as i32;
        (start, length)
    }

    /// The position of the view for a handle that begins `start` pixels
    /// down the track.
    fn position_for(&self, start: i32) -> usize {
        let (_, length) = self.handle();
        let travel = (self.track() - length) as i64;
        if travel <= 0 {
            return 0;
        }
        let start = (start as i64).clamp(0, travel);
        ((start * self.last() as i64 + travel / 2) / travel) as usize
    }

    /// The mouse button went down on the bar. Returns the new position of
    /// the view if that moves it: a press beside the handle moves the view
    /// by as much as it shows.
    pub fn press(&mut self, x: i32, y: i32) -> Option<usize> {
        if !self.needed() {
            return None;
        }
        let at = self.along(x, y);
        let (start, length) = self.handle();
        if at >= start && at < start + length {
            self.grip = Some(at - start);
            return None;
        }
        let position = if at < start {
            self.position.saturating_sub(self.visible.max(1))
        } else {
            (self.position + self.visible.max(1)).min(self.last())
        };
        (position != self.position).then_some(position)
    }

    /// The pointer moved while the handle is held. Returns the new position
    /// of the view if it changed.
    pub fn drag(&mut self, x: i32, y: i32) -> Option<usize> {
        let grip = self.grip?;
        let position = self.position_for(self.along(x, y) - grip);
        (position != self.position).then_some(position)
    }

    pub fn release(&mut self) {
        self.grip = None;
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>, hovered: bool) {
        if !self.needed() {
            return;
        }
        let (start, length) = self.handle();
        let handle = if self.vertical {
            Rect::new(self.rect.x + 3, self.rect.y + start + 2, self.rect.w - 6, length - 4)
        } else {
            Rect::new(self.rect.x + start + 2, self.rect.y + 3, length - 4, self.rect.h - 6)
        };
        let color = if self.dragging() {
            theme::TEXT_MUTED
        } else if hovered {
            theme::TEXT_FAINT
        } else {
            theme::BORDER
        };
        painter.round(handle, 3, color);
    }
}

// --- Text fields -------------------------------------------------------------

/// Blank space between the edge of a text field and its text.
const FIELD_INSET: i32 = 8;

/// A box to type one line of text into.
pub struct TextField {
    document: Document,
    rect: Rect,
    /// The first character cell that is shown.
    first: usize,
    focused: bool,
    /// The mouse button went down in the field and is still held.
    selecting: bool,
    /// Shown faintly while the field is empty.
    hint: &'static str,
    icon: Option<Icon>,
}

impl TextField {
    pub fn new(hint: &'static str) -> Self {
        Self {
            document: Document::single_line(),
            rect: Rect::new(0, 0, 0, 0),
            first: 0,
            focused: false,
            selecting: false,
            hint,
            icon: None,
        }
    }

    /// A picture at the left of the text.
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Tells the field where it is.
    pub fn place(&mut self, rect: Rect) {
        self.rect = rect;
        self.follow_caret();
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.rect.contains(x, y)
    }

    pub fn text(&self) -> String {
        self.document.text()
    }

    /// Replaces what the field holds; the caret goes to the end.
    pub fn set_text(&mut self, text: &str) {
        self.document = Document::single_line();
        self.document.insert(text);
        self.first = 0;
        self.follow_caret();
    }

    pub fn select_all(&mut self) {
        self.document.select_all();
        self.follow_caret();
    }

    /// Selects the first `count` characters: the name of a file without
    /// its ending, for instance.
    pub fn select_first(&mut self, count: usize) {
        self.document.move_to(Position::new(0, 0), false);
        self.document.move_to(Position::new(0, count), true);
        self.first = 0;
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.selecting = false;
        }
    }

    /// Whether the mouse is selecting text in the field.
    pub fn is_selecting(&self) -> bool {
        self.selecting
    }

    fn text_x(&self) -> i32 {
        self.rect.x + FIELD_INSET + if self.icon.is_some() { icons::SMALL as i32 + 6 } else { 0 }
    }

    /// Number of character cells the field shows.
    fn columns(&self) -> usize {
        ((self.rect.right() - FIELD_INSET - self.text_x()) / CELL).max(1) as usize
    }

    /// Moves what is shown so that the caret is in view.
    fn follow_caret(&mut self) {
        let caret = self.document.cell(0, self.document.caret().column);
        let columns = self.columns();
        if caret < self.first {
            self.first = caret;
        } else if caret >= self.first + columns {
            self.first = caret + 1 - columns;
        }
        // No blank space behind the text while there is text in front.
        let end = self.document.cell(0, usize::MAX);
        self.first = self.first.min((end + 1).saturating_sub(columns));
    }

    fn place_at(&self, x: i32) -> Position {
        let cell = self.first as i32 + (x - self.text_x() + CELL / 2).div_euclid(CELL);
        Position::new(0, self.document.column_at_cell(0, cell.max(0) as usize))
    }

    /// A key for the field. The keys that go up and down, Enter, Tab and
    /// Escape are not for it.
    pub fn key(&mut self, key: &KeyEvent) -> Edited {
        let edited = edit_key(&mut self.document, key, false, 1);
        self.follow_caret();
        edited
    }

    /// The left mouse button went down in the field at `x`.
    pub fn press(&mut self, x: i32, clicks: u8, extend: bool) {
        let place = self.place_at(x);
        match clicks {
            1 => self.document.move_to(place, extend),
            2 => self.document.select_word(place),
            _ => self.document.select_all(),
        }
        self.selecting = true;
        self.follow_caret();
    }

    /// The pointer moved to `x` while the button is held.
    pub fn drag(&mut self, x: i32) {
        if self.selecting {
            let place = self.place_at(x);
            self.document.move_to(place, true);
            self.follow_caret();
        }
    }

    pub fn release(&mut self) {
        self.selecting = false;
    }

    /// The items for the menu of the right mouse button.
    pub fn menu_items(&self) -> Vec<MenuItem> {
        edit_menu_items(&self.document, false)
    }

    /// Carries out an item of that menu.
    pub fn menu(&mut self, id: u16) -> Edited {
        let edited = edit_menu(&mut self.document, id);
        self.follow_caret();
        edited
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>) {
        let line = if self.focused { theme::ACCENT } else { theme::BORDER };
        painter.panel(self.rect, theme::RADIUS_CONTROL, theme::SURFACE, line);
        if let Some(icon) = self.icon {
            painter.icon(
                icon,
                icons::SMALL,
                self.rect.x + FIELD_INSET,
                self.rect.y + (self.rect.h - icons::SMALL as i32) / 2,
                theme::TEXT_MUTED,
            );
        }
        let (x, y) = (self.text_x(), text_y(self.rect));
        let columns = self.columns();
        if self.document.is_empty() {
            painter.text_fitted(x, y, self.hint, columns as i32 * CELL, theme::TEXT_FAINT, Weight::Regular);
        }
        let cell_x = |cell: usize| x + (cell.clamp(self.first, self.first + columns) - self.first) as i32 * CELL;
        if let Some((start, end)) = self.document.selection() {
            let from = cell_x(self.document.cell(0, start.column));
            let to = cell_x(self.document.cell(0, end.column));
            let color = if self.focused { theme::SELECTION } else { theme::HOVER };
            painter.fill(Rect::new(from, y - 2, to - from, CELL_H as i32 + 4), color);
        }
        painter.text(x, y, &cells_of(self.document.line(0), self.first, columns), theme::TEXT);
        if self.focused {
            let caret = cell_x(self.document.cell(0, self.document.caret().column));
            painter.fill(Rect::new(caret - 1, y - 1, 2, CELL_H as i32 + 2), theme::TEXT);
        }
    }
}

// --- Plain words ---------------------------------------------------------------

/// Says in plain words why something could not be done with a file or a
/// folder.
pub fn explain(error: FsError) -> &'static str {
    match error {
        FsError::NotFound => "It is not there any more.",
        FsError::NotAFolder => "That is a file, not a folder.",
        FsError::IsAFolder => "That is a folder, not a file.",
        FsError::AlreadyExists => "There is already something with this name.",
        FsError::FolderNotEmpty => "The folder is not empty.",
        FsError::InvalidName => "A name cannot be empty and cannot contain any of  \\ / : * ? \" < > |",
        FsError::NameTooLong => "The name is too long.",
        FsError::RootFolder => "That cannot be done with the disk as a whole.",
        FsError::IntoItself => "A folder cannot be put into itself.",
        FsError::NoSpace => "There is no room left on the disk.",
        FsError::FileTooLarge => "The file would be larger than this disk can store.",
        FsError::BeyondEnd => "The file is shorter than that.",
        FsError::Corrupt(_) => "The disk holds something that makes no sense. It may be damaged.",
        FsError::Unsupported(_) => "The disk is of a kind that cannot be used.",
        FsError::Disk(_) => "The disk did not answer. It may have been taken out.",
        FsError::NotMounted => "There is no disk to keep files on.",
    }
}

/// Breaks text into lines of at most `columns` characters, at blanks where
/// that is possible. A line break in the text starts a new line.
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let columns = columns.max(8);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut length = 0;
        for word in paragraph.split(' ').filter(|word| !word.is_empty()) {
            let mut word: Vec<char> = word.chars().collect();
            // A word that is longer than a line is cut.
            while word.len() > columns {
                if length > 0 {
                    lines.push(core::mem::take(&mut line));
                    length = 0;
                }
                lines.push(word.drain(..columns).collect());
            }
            if length > 0 && length + 1 + word.len() > columns {
                lines.push(core::mem::take(&mut line));
                length = 0;
            }
            if length > 0 {
                line.push(' ');
                length += 1;
            }
            length += word.len();
            line.extend(word);
        }
        lines.push(line);
    }
    lines
}

// --- Panels ------------------------------------------------------------------

/// How dark the window gets behind a panel.
const DIM: u8 = 56;
/// Blank space between a panel and the edge of the window, at least.
const PANEL_MARGIN: i32 = 12;
/// Blank space between the edge of a panel and what is on it.
const PANEL_INSET: i32 = 18;
/// Blank space between two buttons.
const BUTTON_GAP: i32 = 8;

/// What an event did to a panel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Handled {
    /// Nothing that shows.
    Ignored,
    /// It looks different now.
    Changed,
    /// The user has answered.
    Done,
}

/// Something that takes over a window until the user has answered.
trait Panel {
    /// Finds its place in a client area.
    fn place(&mut self, client: Rect);
    fn rect(&self) -> Rect;
    fn paint(&self, painter: &mut Painter<'_, '_>);
    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled;
    /// Makes the answer the one that changes nothing.
    fn cancel(&mut self);
}

/// Shows a panel in the middle of a window and lets the user deal with it.
/// `behind` draws what the window shows otherwise. With `stays`, a request
/// to close the window leaves the panel where it is: for the panel that
/// asks what to do about exactly that.
fn run_panel(window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>), panel: &mut dyn Panel, stays: bool) {
    window.set_cursor(Cursor::Arrow);
    let mut redraw = true;
    loop {
        if redraw {
            let (width, height) = window.size();
            panel.place(Rect::new(0, 0, width as i32, height as i32));
            // In one go, so that the screen never shows the window without
            // the panel in between.
            window.draw(|canvas| {
                behind(canvas);
                let bounds = canvas.bounds();
                let mut painter = Painter::new(canvas);
                painter.tint(bounds, theme::TEXT, DIM);
                painter.shadow(panel.rect(), theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
                panel.paint(&mut painter);
                bounds
            });
        }
        let handled = match window.next_event() {
            WindowEvent::CloseRequest if stays => {
                window.close_prompting();
                Handled::Ignored
            }
            // These are for the program: it finds them when it asks for
            // its next event.
            event @ (WindowEvent::Close | WindowEvent::CloseRequest) => {
                window.unread(event);
                panel.cancel();
                Handled::Done
            }
            WindowEvent::Resized => Handled::Changed,
            event => panel.handle(window, event),
        };
        match handled {
            Handled::Done => return,
            Handled::Changed => redraw = true,
            Handled::Ignored => redraw = false,
        }
    }
}

/// The buttons along the bottom of a panel, from the right edge to the
/// left: the last one is the rightmost.
fn button_rects(labels: &[&str], right: i32, y: i32) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(labels.len());
    let mut x = right;
    for label in labels.iter().rev() {
        let width = button_width(label);
        x -= width;
        rects.push(Rect::new(x, y, width, theme::CONTROL_HEIGHT));
        x -= BUTTON_GAP;
    }
    rects.reverse();
    rects
}

/// Draws a box that can be ticked, with its words: `area` is the line
/// both are on ([`TICK_LINE`] high), `right` where the words end at the
/// latest. A dialog has one below its text; a program that asks in its own
/// window draws its own with this.
pub fn tick_box(painter: &mut Painter<'_, '_>, area: Rect, right: i32, words: &str, ticked: bool, hovered: bool, focused: bool) {
    let tick = Rect::new(area.x, area.y + (area.h - TICK_BOX) / 2, TICK_BOX, TICK_BOX);
    let (fill, line) = match (ticked, hovered) {
        (true, false) => (theme::ACCENT, theme::ACCENT),
        (true, true) => (theme::ACCENT.blend(theme::SURFACE, 40), theme::ACCENT),
        (false, false) => (theme::SURFACE, theme::BORDER),
        (false, true) => (theme::HOVER, theme::BORDER.blend(theme::TEXT, 40)),
    };
    painter.panel(tick, 4, fill, line);
    if ticked {
        painter.icon_centred(Icon::Check, icons::SMALL, tick, theme::ON_ACCENT);
    }
    if focused {
        painter.stroke(tick.inset(-2), 6, theme::ACCENT);
    }
    let x = tick.right() + 8;
    painter.text_fitted(x, text_y(area), words, right - x, theme::TEXT, Weight::Regular);
}

/// Width of a dialog, where the window is wide enough for it.
const DIALOG_WIDTH: i32 = 420;
/// Height of a line of the text of a dialog.
const DIALOG_LINE: i32 = 20;

/// A panel that tells or asks the user something, with one to three
/// buttons to answer with, a text field if the answer is a text, and a
/// box to tick if there is something to say yes or no to besides.
pub struct Dialog {
    title: String,
    text: String,
    icon: Icon,
    buttons: Vec<&'static str>,
    field: Option<TextField>,
    /// What the box says; no box without words.
    tick: Option<String>,
    ticked: bool,
    /// The pointer is over the box.
    tick_hovered: bool,
    /// What the dialog lists instead of a text: names and what they stand
    /// for.
    facts: Vec<(String, String)>,
    stays: bool,
    rect: Rect,
    lines: Vec<String>,
    /// Where the keyboard is: the number of a button, or the number behind
    /// the last button for the text field, and the one behind that for the
    /// box.
    focus: usize,
    hovered: Option<usize>,
    pressed: Option<usize>,
    chosen: usize,
}

impl Dialog {
    fn new(title: &str, text: &str, buttons: &[&'static str]) -> Self {
        Self {
            title: String::from(title),
            text: String::from(text),
            icon: Icon::Info,
            buttons: buttons.to_vec(),
            field: None,
            tick: None,
            ticked: false,
            tick_hovered: false,
            facts: Vec::new(),
            stays: false,
            rect: Rect::new(0, 0, 0, 0),
            lines: Vec::new(),
            focus: 0,
            hovered: None,
            pressed: None,
            chosen: buttons.len().saturating_sub(1),
        }
    }

    /// Something the user has to know, with an "OK" button.
    pub fn message(title: &str, text: &str) -> Self {
        Self::new(title, text, &["OK"])
    }

    /// A question. The first button is the one that Enter chooses, the last
    /// one is the one that changes nothing; it is also what Escape chooses.
    pub fn confirm(title: &str, text: &str, buttons: &[&'static str]) -> Self {
        Self::new(title, text, buttons)
    }

    /// A question that is answered with a line of text. `action` is the
    /// word on the button that takes the text; the other one is "Cancel".
    pub fn prompt(title: &str, text: &str, value: &str, action: &'static str) -> Self {
        let mut dialog = Self::new(title, text, &[action, "Cancel"]);
        let mut field = TextField::new("");
        field.set_text(value);
        field.select_all();
        field.set_focused(true);
        dialog.field = Some(field);
        dialog.focus = dialog.buttons.len();
        dialog
    }

    /// A list of facts about something, each with its name in front, and
    /// an "OK" button.
    pub fn facts(title: &str, facts: &[(&str, String)]) -> Self {
        let text: Vec<String> = facts.iter().map(|(name, fact)| alloc::format!("{name}: {fact}")).collect();
        let mut dialog = Self::new(title, &text.join("
"), &["OK"]);
        dialog.facts = facts.iter().map(|(name, fact)| (String::from(*name), fact.clone())).collect();
        dialog
    }

    /// Shows the sign for something that went wrong or cannot be undone.
    pub fn warning(mut self) -> Self {
        self.icon = Icon::Warning;
        self
    }

    /// For the dialog that asks what to do with unsaved work before the
    /// window closes: it stays when the window is asked to close again.
    pub fn for_closing(mut self) -> Self {
        self.stays = true;
        self
    }

    /// In a prompt: selects the first `count` characters of the text
    /// instead of all of it.
    pub fn select_first(mut self, count: usize) -> Self {
        if let Some(field) = &mut self.field {
            field.select_first(count);
        }
        self
    }

    /// Adds a box to tick below the text, with these words next to it,
    /// ticked or not to begin with. [`Self::ticked`] says how the user
    /// left it.
    pub fn tick(mut self, words: &str, ticked: bool) -> Self {
        self.tick = Some(String::from(words));
        self.ticked = ticked;
        self
    }

    /// Whether the box is ticked.
    pub fn ticked(&self) -> bool {
        self.tick.is_some() && self.ticked
    }

    /// Shows the dialog in the window until the user has answered. Returns
    /// the number of the button that was chosen, counted from 0.
    pub fn run(&mut self, window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>)) -> usize {
        let mark = |ticked: bool| if ticked { 'x' } else { ' ' };
        test_line!(
            "dialog",
            "{}: {} [{}]{}",
            self.title,
            self.text.replace('\n', " "),
            self.buttons.join(" | "),
            self.tick.as_deref().map(|words| alloc::format!(" ({}) {words}", mark(self.ticked))).unwrap_or_default()
        );
        let stays = self.stays;
        run_panel(window, behind, self, stays);
        match &self.tick {
            Some(_) => test_line!("dialog", "answer: {}, box ({})", self.buttons[self.chosen], mark(self.ticked)),
            None => test_line!("dialog", "answer: {}", self.buttons[self.chosen]),
        }
        self.chosen
    }

    /// What the text field of a prompt holds.
    pub fn value(&self) -> String {
        self.field.as_ref().map(TextField::text).unwrap_or_default()
    }

    fn labels(&self) -> Vec<&str> {
        self.buttons.to_vec()
    }

    fn button_rect(&self, index: usize) -> Rect {
        let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
        button_rects(&self.labels(), self.rect.right() - PANEL_INSET, y)[index]
    }

    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.buttons.len()).find(|&index| self.button_rect(index).contains(x, y))
    }

    fn text_left(&self) -> i32 {
        self.rect.x + PANEL_INSET + icons::LARGE as i32 + 12
    }

    fn text_top(&self) -> i32 {
        self.rect.y + PANEL_INSET + CELL_H as i32 + 10
    }

    fn set_focus(&mut self, focus: usize) {
        self.focus = focus;
        if let Some(field) = &mut self.field {
            field.set_focused(focus == self.buttons.len());
        }
    }

    /// Moves the keyboard to the next thing, or to the one before.
    fn step_focus(&mut self, forward: bool) {
        let count = self.buttons.len() + usize::from(self.field.is_some()) + usize::from(self.tick.is_some());
        let focus = if forward { (self.focus + 1) % count } else { (self.focus + count - 1) % count };
        self.set_focus(focus);
    }

    fn on_field(&self) -> bool {
        self.field.is_some() && self.focus == self.buttons.len()
    }

    /// The number the box has for the keyboard: the last one.
    fn tick_stop(&self) -> usize {
        self.buttons.len() + usize::from(self.field.is_some())
    }

    fn on_tick(&self) -> bool {
        self.tick.is_some() && self.focus == self.tick_stop()
    }

    /// Where the box and its words are: below the text, and below the text
    /// field if there is one.
    fn tick_rect(&self) -> Rect {
        let words = self.tick.as_deref().map_or(0, font::text_width);
        let width = (TICK_BOX + 8 + words).min(self.rect.w - 2 * PANEL_INSET);
        let mut top = self.text_top() + self.lines.len() as i32 * DIALOG_LINE + 8;
        if self.field.is_some() {
            top += theme::CONTROL_HEIGHT + 8;
        }
        Rect::new(self.rect.x + PANEL_INSET, top, width, TICK_LINE)
    }

    fn over_tick(&self, x: i32, y: i32) -> bool {
        self.tick.is_some() && self.tick_rect().contains(x, y)
    }

    fn flip_tick(&mut self) {
        self.ticked = !self.ticked;
        test_line!("dialog", "box ({})", if self.ticked { 'x' } else { ' ' });
    }

    fn key(&mut self, key: KeyEvent) -> Handled {
        match key.key {
            Key::Escape => {
                self.cancel();
                return Handled::Done;
            }
            Key::Enter => {
                // On the text field and on the box, Enter is the first
                // button.
                self.chosen = if self.on_field() || self.on_tick() { 0 } else { self.focus };
                return Handled::Done;
            }
            Key::Tab => self.step_focus(!key.modifiers.shift),
            Key::Character(' ') if self.on_tick() => self.flip_tick(),
            _ if self.on_tick() => return Handled::Ignored,
            Key::Left | Key::Up if !self.on_field() => self.set_focus(self.focus.saturating_sub(1)),
            Key::Right | Key::Down if !self.on_field() => self.set_focus((self.focus + 1).min(self.buttons.len() - 1)),
            Key::Character(' ') if !self.on_field() => {
                self.chosen = self.focus;
                return Handled::Done;
            }
            _ => match &mut self.field {
                Some(field) if field.is_focused() => {
                    if field.key(&key) == Edited::No {
                        return Handled::Ignored;
                    }
                }
                _ => return Handled::Ignored,
            },
        }
        Handled::Changed
    }
}

impl Panel for Dialog {
    fn place(&mut self, client: Rect) {
        let width = (client.w - 2 * PANEL_MARGIN).clamp(200, DIALOG_WIDTH);
        let columns = (width - 2 * PANEL_INSET - icons::LARGE as i32 - 12) / CELL;
        self.lines = if self.facts.is_empty() {
            wrap(&self.text, columns.max(1) as usize)
        } else {
            // One line each; what does not fit is cut.
            self.facts.iter().map(|(_, fact)| fact.clone()).collect()
        };
        let mut height = PANEL_INSET + CELL_H as i32 + 10 + self.lines.len() as i32 * DIALOG_LINE;
        if self.field.is_some() {
            height += 8 + theme::CONTROL_HEIGHT;
        }
        if self.tick.is_some() {
            height += 8 + TICK_LINE;
        }
        height += 18 + theme::CONTROL_HEIGHT + PANEL_INSET - 2;
        self.rect = Rect::new(
            client.x + (client.w - width) / 2,
            (client.y + (client.h - height) / 2).max(client.y + 4),
            width,
            height,
        );
        let top = self.text_top() + self.lines.len() as i32 * DIALOG_LINE + 8;
        let (left, right) = (self.rect.x + PANEL_INSET, self.rect.right() - PANEL_INSET);
        if let Some(field) = &mut self.field {
            field.place(Rect::new(left, top, right - left, theme::CONTROL_HEIGHT));
        }
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        painter.panel(self.rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        let left = self.rect.x + PANEL_INSET;
        painter.text_fitted(
            left,
            self.rect.y + PANEL_INSET,
            &self.title,
            self.rect.w - 2 * PANEL_INSET,
            theme::TEXT,
            Weight::Bold,
        );
        painter.icon(self.icon, icons::LARGE, left, self.text_top(), theme::ACCENT);
        // The names of facts are as wide as the longest of them.
        let names = self.facts.iter().map(|(name, _)| font::text_width(name) + 2 * CELL).max().unwrap_or(0);
        for (index, line) in self.lines.iter().enumerate() {
            let y = self.text_top() + index as i32 * DIALOG_LINE + (DIALOG_LINE - CELL_H as i32) / 2;
            if let Some((name, _)) = self.facts.get(index) {
                painter.text(self.text_left(), y, name, theme::TEXT_MUTED);
            }
            let x = self.text_left() + names;
            painter.text_fitted(x, y, line, self.rect.right() - PANEL_INSET - x, theme::TEXT, Weight::Regular);
        }
        if let Some(field) = &self.field {
            field.paint(painter);
        }
        if let Some(words) = &self.tick {
            let right = self.rect.right() - PANEL_INSET;
            tick_box(painter, self.tick_rect(), right, words, self.ticked, self.tick_hovered, self.on_tick());
        }
        for (index, label) in self.buttons.iter().enumerate() {
            let look = if index == 0 { Look::Primary } else { Look::Plain };
            let touch = Touch::new(self.hovered == Some(index), self.pressed == Some(index))
                .focused(self.focus == index && self.buttons.len() > 1);
            button(painter, self.button_rect(index), label, look, touch);
        }
    }

    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled {
        match event {
            WindowEvent::Key(key) if key.pressed => return self.key(key),
            WindowEvent::MouseMove { x, y } => {
                let over_field = self.field.as_ref().is_some_and(|field| field.contains(x, y));
                window.set_cursor(if over_field { Cursor::Text } else { Cursor::Arrow });
                if let Some(field) = self.field.as_mut().filter(|field| field.is_selecting()) {
                    field.drag(x);
                    return Handled::Changed;
                }
                let hovered = self.button_at(x, y);
                let over_tick = self.over_tick(x, y);
                if hovered == self.hovered && over_tick == self.tick_hovered {
                    return Handled::Ignored;
                }
                self.hovered = hovered;
                self.tick_hovered = over_tick;
            }
            WindowEvent::MouseLeave => {
                let over_button = self.hovered.take().is_some();
                let over_tick = core::mem::take(&mut self.tick_hovered);
                if !over_button && !over_tick {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseDown {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => {
                let in_field = self.field.as_ref().is_some_and(|field| field.contains(x, y));
                if in_field {
                    self.set_focus(self.buttons.len());
                    if let Some(field) = &mut self.field {
                        match button {
                            MouseButton::Left => field.press(x, clicks, modifiers.shift),
                            MouseButton::Right => window.popup_menu(x, y, field.menu_items()),
                            MouseButton::Middle => {}
                        }
                    }
                } else if button == MouseButton::Left && self.over_tick(x, y) {
                    self.set_focus(self.tick_stop());
                    self.flip_tick();
                } else if button == MouseButton::Left {
                    match self.button_at(x, y) {
                        Some(index) => {
                            self.pressed = Some(index);
                            self.hovered = Some(index);
                            self.set_focus(index);
                        }
                        None => return Handled::Ignored,
                    }
                } else if button == MouseButton::Right {
                    // Beside the text field, the menu holds the answers.
                    let answers = self.buttons.iter().enumerate();
                    let items = answers.map(|(index, label)| MenuItem::new(MENU_ANSWER + index as u16, label)).collect();
                    window.popup_menu(x, y, items);
                    return Handled::Ignored;
                } else {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => {
                if let Some(field) = &mut self.field {
                    field.release();
                }
                match self.pressed.take() {
                    Some(index) if self.button_at(x, y) == Some(index) => {
                        self.chosen = index;
                        return Handled::Done;
                    }
                    Some(_) => {}
                    None => return Handled::Ignored,
                }
            }
            WindowEvent::Menu(Some(id)) => {
                let answer = id.checked_sub(MENU_ANSWER).map(usize::from);
                if let Some(index) = answer.filter(|&index| index < self.buttons.len()) {
                    self.chosen = index;
                    return Handled::Done;
                }
                if let Some(field) = &mut self.field {
                    field.menu(id);
                }
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn cancel(&mut self) {
        self.chosen = self.buttons.len() - 1;
    }
}

// --- Choosing one of a few things ---------------------------------------------

/// Height of a line of the list of a chooser.
const CHOICE_ROW: i32 = 30;
/// The most lines the list of a chooser shows at once.
const CHOICE_ROWS: usize = 6;
/// Side of the box that can be ticked.
pub const TICK_BOX: i32 = 18;
/// Height of the line the box is on.
pub const TICK_LINE: i32 = 22;

/// One of the things a [`Chooser`] offers: a picture and a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub icon: Icon,
    pub label: String,
}

/// The parts of a chooser the keyboard can be on, in the order of the Tab
/// key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChooserPart {
    List,
    Tick,
    Accept,
    Cancel,
}

/// A panel that offers a short list of things, each with its picture, and
/// lets the user take one: the program to open a file with, say. Below the
/// list there may be a box to tick, for a choice that is to hold from now
/// on.
pub struct Chooser {
    title: String,
    text: String,
    choices: Vec<Choice>,
    selected: usize,
    /// The first choice that is in view.
    top: usize,
    /// What the box says; no box without words.
    tick: Option<String>,
    ticked: bool,
    accept: &'static str,
    rect: Rect,
    lines: Vec<String>,
    list: Rect,
    scrollbar: Scrollbar,
    focus: ChooserPart,
    hovered: Option<ChooserPart>,
    hovered_row: Option<usize>,
    pressed: Option<ChooserPart>,
    taken: bool,
}

impl Chooser {
    /// A chooser with a title, a line or two that say what is asked, and
    /// the things to choose from. The first one is selected.
    pub fn new(title: &str, text: &str, choices: Vec<Choice>) -> Self {
        Self {
            title: String::from(title),
            text: String::from(text),
            choices,
            selected: 0,
            top: 0,
            tick: None,
            ticked: false,
            accept: "OK",
            rect: Rect::new(0, 0, 0, 0),
            lines: Vec::new(),
            list: Rect::new(0, 0, 0, 0),
            scrollbar: Scrollbar::new(true),
            focus: ChooserPart::List,
            hovered: None,
            hovered_row: None,
            pressed: None,
            taken: false,
        }
    }

    /// Selects another choice than the first to begin with.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index.min(self.choices.len().saturating_sub(1));
        self
    }

    /// The word on the button that takes the choice.
    pub fn accept(mut self, label: &'static str) -> Self {
        self.accept = label;
        self
    }

    /// Adds a box to tick, with these words next to it.
    pub fn tick(mut self, words: &str) -> Self {
        self.tick = Some(String::from(words));
        self
    }

    /// Shows the chooser in the window until the user has answered.
    /// Returns the number of the choice that was taken, counted from 0,
    /// and whether the box was ticked; `None` if the user thought better
    /// of it.
    pub fn run(&mut self, window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>)) -> Option<(usize, bool)> {
        let labels: Vec<&str> = self.choices.iter().map(|choice| choice.label.as_str()).collect();
        test_line!(
            "chooser",
            "{}: {} [{}]{}",
            self.title,
            self.text.replace('\n', " "),
            labels.join(" | "),
            self.tick.as_deref().map(|words| alloc::format!(" ( ) {words}")).unwrap_or_default()
        );
        run_panel(window, behind, self, false);
        let result = (self.taken && self.selected < self.choices.len()).then_some((self.selected, self.ticked));
        match result {
            Some((index, ticked)) => {
                test_line!("chooser", "chose {}{}", self.choices[index].label, if ticked { ", box ticked" } else { "" })
            }
            None => test_line!("chooser", "chose nothing"),
        }
        result
    }

    fn rows(&self) -> usize {
        ((self.list.h - 2) / CHOICE_ROW).max(1) as usize
    }

    fn row_rect(&self, row: usize) -> Rect {
        let width = self.list.w - 2 - if self.scrollbar.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(self.list.x + 1, self.list.y + 1 + row as i32 * CHOICE_ROW, width, CHOICE_ROW)
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.list.contains(x, y) || (self.scrollbar.needed() && self.scrollbar.contains(x, y)) {
            return None;
        }
        let row = ((y - self.list.y - 1).max(0) / CHOICE_ROW) as usize;
        let index = self.top + row;
        (row < self.rows() && index < self.choices.len()).then_some(index)
    }

    /// Where the box and its words are.
    fn tick_rect(&self) -> Rect {
        let words = self.tick.as_deref().map_or(0, font::text_width);
        let width = (TICK_BOX + 8 + words).min(self.rect.w - 2 * PANEL_INSET);
        Rect::new(self.rect.x + PANEL_INSET, self.list.bottom() + 10, width, TICK_LINE)
    }

    fn button_rect(&self, part: ChooserPart) -> Rect {
        let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
        let rects = button_rects(&[self.accept, "Cancel"], self.rect.right() - PANEL_INSET, y);
        rects[usize::from(part == ChooserPart::Cancel)]
    }

    /// The part at a place, the list aside.
    fn part_at(&self, x: i32, y: i32) -> Option<ChooserPart> {
        if self.tick.is_some() && self.tick_rect().contains(x, y) {
            return Some(ChooserPart::Tick);
        }
        [ChooserPart::Accept, ChooserPart::Cancel]
            .into_iter()
            .find(|&part| self.button_rect(part).contains(x, y))
    }

    fn set_scroll(&mut self, top: usize) {
        self.top = top.min(self.choices.len().saturating_sub(self.rows()));
    }

    fn select(&mut self, index: usize) {
        if self.choices.is_empty() {
            return;
        }
        self.selected = index.min(self.choices.len() - 1);
        self.focus = ChooserPart::List;
        // Into view.
        let rows = self.rows();
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + rows {
            self.top = self.selected + 1 - rows;
        }
    }

    fn step_focus(&mut self, forward: bool) {
        let mut parts = alloc::vec![ChooserPart::List];
        if self.tick.is_some() {
            parts.push(ChooserPart::Tick);
        }
        parts.extend([ChooserPart::Accept, ChooserPart::Cancel]);
        let at = parts.iter().position(|&part| part == self.focus).unwrap_or(0);
        let next = if forward { at + 1 } else { at + parts.len() - 1 } % parts.len();
        self.focus = parts[next];
    }

    /// Does what a part does when it is pressed.
    fn act(&mut self, part: ChooserPart) -> Handled {
        match part {
            ChooserPart::Tick => {
                self.ticked = !self.ticked;
                Handled::Changed
            }
            ChooserPart::List | ChooserPart::Accept if !self.choices.is_empty() => {
                self.taken = true;
                Handled::Done
            }
            ChooserPart::List | ChooserPart::Accept => Handled::Ignored,
            ChooserPart::Cancel => {
                self.cancel();
                Handled::Done
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Handled {
        let page = self.rows().saturating_sub(1).max(1);
        match key.key {
            Key::Escape => return self.act(ChooserPart::Cancel),
            // Enter takes what is selected, wherever the keyboard is,
            // except on the button that takes nothing.
            Key::Enter if self.focus == ChooserPart::Cancel => return self.act(ChooserPart::Cancel),
            Key::Enter => return self.act(ChooserPart::Accept),
            Key::Character(' ') if self.focus != ChooserPart::List => return self.act(self.focus),
            Key::Tab => self.step_focus(!key.modifiers.shift),
            Key::Up => self.select(self.selected.saturating_sub(1)),
            Key::Down => self.select(self.selected + 1),
            Key::PageUp => self.select(self.selected.saturating_sub(page)),
            Key::PageDown => self.select(self.selected + page),
            Key::Home => self.select(0),
            Key::End => self.select(usize::MAX),
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }
}

impl Panel for Chooser {
    fn place(&mut self, client: Rect) {
        let width = (client.w - 2 * PANEL_MARGIN).clamp(240, DIALOG_WIDTH);
        let columns = (width - 2 * PANEL_INSET) / CELL;
        self.lines = wrap(&self.text, columns.max(1) as usize);
        let above = PANEL_INSET + CELL_H as i32 + 10 + self.lines.len() as i32 * DIALOG_LINE + 8;
        let below = if self.tick.is_some() { 10 + TICK_LINE } else { 0 } + 18 + theme::CONTROL_HEIGHT + PANEL_INSET - 2;
        // As many lines as there are choices, up to a few; fewer in a
        // window that has no room for them.
        let mut rows = self.choices.len().clamp(1, CHOICE_ROWS) as i32;
        while rows > 2 && above + rows * CHOICE_ROW + 2 + below > client.h - 8 {
            rows -= 1;
        }
        let height = above + rows * CHOICE_ROW + 2 + below;
        self.rect = Rect::new(
            client.x + (client.w - width) / 2,
            (client.y + (client.h - height) / 2).max(client.y + 4),
            width,
            height,
        );
        self.list = Rect::new(
            self.rect.x + PANEL_INSET,
            self.rect.y + above,
            width - 2 * PANEL_INSET,
            rows * CHOICE_ROW + 2,
        );
        self.set_scroll(self.top);
        let selected = self.selected;
        let focus = self.focus;
        self.select(selected);
        self.focus = focus;
        self.scrollbar.set(
            Rect::new(self.list.right() - theme::SCROLLBAR - 1, self.list.y + 1, theme::SCROLLBAR, self.list.h - 2),
            self.choices.len(),
            self.rows(),
            self.top,
        );
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        painter.panel(self.rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        let left = self.rect.x + PANEL_INSET;
        let room = self.rect.w - 2 * PANEL_INSET;
        painter.text_fitted(left, self.rect.y + PANEL_INSET, &self.title, room, theme::TEXT, Weight::Bold);
        let text_top = self.rect.y + PANEL_INSET + CELL_H as i32 + 10;
        for (index, line) in self.lines.iter().enumerate() {
            let y = text_top + index as i32 * DIALOG_LINE + (DIALOG_LINE - CELL_H as i32) / 2;
            painter.text_fitted(left, y, line, room, theme::TEXT, Weight::Regular);
        }

        // The list.
        let line = if self.focus == ChooserPart::List { theme::ACCENT } else { theme::BORDER };
        painter.panel(self.list, theme::RADIUS_CONTROL, theme::SURFACE, line);
        for row in 0..self.rows() {
            let index = self.top + row;
            let Some(choice) = self.choices.get(index) else {
                break;
            };
            let area = self.row_rect(row);
            if self.selected == index {
                painter.round(area.inset(1), 4, theme::SELECTION);
            } else if self.hovered_row == Some(index) {
                painter.round(area.inset(1), 4, theme::HOVER);
            }
            let side = icons::SMALL as i32;
            painter.icon(choice.icon, icons::SMALL, area.x + 10, area.y + (area.h - side) / 2, theme::TEXT);
            let x = area.x + 10 + side + 10;
            painter.text_fitted(x, text_y(area), &choice.label, area.right() - 8 - x, theme::TEXT, Weight::Regular);
        }
        if self.choices.is_empty() {
            painter.text(self.list.x + 12, self.list.y + 10, "There is nothing to choose from.", theme::TEXT_MUTED);
        }
        self.scrollbar.paint(painter, false);

        // The box.
        if let Some(words) = &self.tick {
            let hovered = self.hovered == Some(ChooserPart::Tick);
            let focused = self.focus == ChooserPart::Tick;
            let right = self.rect.right() - PANEL_INSET;
            tick_box(painter, self.tick_rect(), right, words, self.ticked, hovered, focused);
        }

        for (part, label, look) in [
            (ChooserPart::Accept, self.accept, Look::Primary),
            (ChooserPart::Cancel, "Cancel", Look::Plain),
        ] {
            let touch = Touch::new(self.hovered == Some(part), self.pressed == Some(part))
                .disabled(part == ChooserPart::Accept && self.choices.is_empty())
                .focused(self.focus == part);
            button(painter, self.button_rect(part), label, look, touch);
        }
    }

    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled {
        match event {
            WindowEvent::Key(key) if key.pressed => return self.key(key),
            WindowEvent::Wheel { delta, .. } => {
                let top = self.top.saturating_add_signed(delta as isize * 3);
                self.set_scroll(top);
            }
            WindowEvent::MouseMove { x, y } => {
                if let Some(top) = self.scrollbar.drag(x, y) {
                    self.set_scroll(top);
                } else {
                    let (part, row) = (self.part_at(x, y), self.row_at(x, y));
                    if (part, row) == (self.hovered, self.hovered_row) {
                        return Handled::Ignored;
                    }
                    self.hovered = part;
                    self.hovered_row = row;
                }
            }
            WindowEvent::MouseLeave => {
                self.hovered = None;
                self.hovered_row = None;
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Right,
                ..
            } => {
                // On a line of the list the menu is about that line, and
                // everywhere it offers what the buttons do.
                if let Some(index) = self.row_at(x, y) {
                    self.select(index);
                }
                let items = alloc::vec![
                    MenuItem::new(MENU_ANSWER, self.accept).enabled(!self.choices.is_empty()),
                    MenuItem::separator(),
                    MenuItem::new(MENU_ANSWER + 1, "Cancel"),
                ];
                window.popup_menu(x, y, items);
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                ..
            } => {
                if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
                    if let Some(top) = self.scrollbar.press(x, y) {
                        self.set_scroll(top);
                    }
                } else if let Some(index) = self.row_at(x, y) {
                    self.select(index);
                    if clicks == 2 {
                        return self.act(ChooserPart::Accept);
                    }
                } else if let Some(part) = self.part_at(x, y) {
                    self.pressed = Some(part);
                    self.hovered = Some(part);
                    self.focus = part;
                } else {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => {
                self.scrollbar.release();
                match self.pressed.take() {
                    Some(part) if self.part_at(x, y) == Some(part) => return self.act(part),
                    Some(_) => {}
                    None => return Handled::Ignored,
                }
            }
            WindowEvent::Menu(Some(id)) => {
                return match id.checked_sub(MENU_ANSWER) {
                    Some(0) => self.act(ChooserPart::Accept),
                    Some(1) => self.act(ChooserPart::Cancel),
                    _ => Handled::Ignored,
                };
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn cancel(&mut self) {
        self.taken = false;
    }
}

// --- Choosing a file ---------------------------------------------------------

/// Height of a line of the list of a file picker.
const PICK_ROW: i32 = 24;
const PICKER_WIDTH: i32 = 500;
const PICKER_HEIGHT: i32 = 400;

/// The buttons of a file picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickButton {
    Up,
    Accept,
    Cancel,
}

/// The panel that lets the user choose a file to open, or a folder and a
/// name to save under.
struct FilePicker {
    save: bool,
    folder: String,
    entries: Vec<Metadata>,
    /// Why the folder cannot be shown.
    problem: Option<&'static str>,
    selected: Option<usize>,
    /// The first entry that is shown.
    top: usize,
    name: TextField,
    /// What is wrong with the name that was typed.
    remark: &'static str,
    scrollbar: Scrollbar,
    hovered: Option<PickButton>,
    pressed: Option<PickButton>,
    hovered_row: Option<usize>,
    result: Option<String>,
    rect: Rect,
    list: Rect,
}

impl FilePicker {
    fn new(save: bool, folder: &str, name: &str) -> Self {
        let mut field = TextField::new(if save { "Name of the file" } else { "" });
        field.set_text(name);
        // The part in front of the ending is what one most likely changes.
        match name.rfind('.') {
            Some(dot) if dot > 0 => field.select_first(name[..dot].chars().count()),
            _ => field.select_all(),
        }
        field.set_focused(save);
        let mut picker = Self {
            save,
            folder: String::new(),
            entries: Vec::new(),
            problem: None,
            selected: None,
            top: 0,
            name: field,
            remark: "",
            scrollbar: Scrollbar::new(true),
            hovered: None,
            pressed: None,
            hovered_row: None,
            result: None,
            rect: Rect::new(0, 0, 0, 0),
            list: Rect::new(0, 0, 0, 0),
        };
        picker.enter(folder);
        picker
    }

    fn title(&self) -> &'static str {
        if self.save { "Save as" } else { "Open" }
    }

    fn accept_label(&self) -> &'static str {
        if self.save { "Save" } else { "Open" }
    }

    /// Shows another folder.
    fn enter(&mut self, folder: &str) {
        self.folder = path::normalize(path::ROOT, folder);
        match fs::list(&self.folder) {
            Ok(mut entries) => {
                sort_entries(&mut entries);
                self.entries = entries;
                self.problem = None;
            }
            Err(error) => {
                self.entries = Vec::new();
                self.problem = Some(explain(error));
            }
        }
        self.selected = None;
        self.top = 0;
        self.remark = "";
        test_line!("picker", "{} in {}: {} items", self.title(), self.folder, self.entries.len());
    }

    fn rows(&self) -> usize {
        (self.list.h / PICK_ROW).max(1) as usize
    }

    fn row_rect(&self, row: usize) -> Rect {
        Rect::new(self.list.x + 1, self.list.y + 1 + row as i32 * PICK_ROW, self.list.w - 2, PICK_ROW)
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.list.contains(x, y) || self.scrollbar.contains(x, y) {
            return None;
        }
        let index = self.top + ((y - self.list.y - 1) / PICK_ROW).max(0) as usize;
        (index < self.entries.len()).then_some(index)
    }

    fn button_rect(&self, button: PickButton) -> Rect {
        let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
        let rects = button_rects(&[self.accept_label(), "Cancel"], self.rect.right() - PANEL_INSET, y);
        match button {
            PickButton::Up => Rect::new(
                self.rect.x + PANEL_INSET,
                self.rect.y + PANEL_INSET + CELL_H as i32 + 8,
                theme::CONTROL_HEIGHT,
                theme::CONTROL_HEIGHT,
            ),
            PickButton::Accept => rects[0],
            PickButton::Cancel => rects[1],
        }
    }

    fn button_at(&self, x: i32, y: i32) -> Option<PickButton> {
        [PickButton::Up, PickButton::Accept, PickButton::Cancel]
            .into_iter()
            .find(|&button| self.button_rect(button).contains(x, y))
    }

    fn at_the_top(&self) -> bool {
        self.folder == path::ROOT
    }

    fn go_up(&mut self) {
        if !self.at_the_top() {
            let from = self.folder.clone();
            self.enter(path::parent(&from));
            // The folder one came from is the one to go back into.
            self.selected = self
                .entries
                .iter()
                .position(|entry| Some(entry.name.as_str()) == path::file_name(&from));
            self.show_selected();
        }
    }

    fn set_scroll(&mut self, top: usize) {
        self.top = top.min(self.entries.len().saturating_sub(self.rows()));
    }

    fn show_selected(&mut self) {
        if let Some(selected) = self.selected {
            let rows = self.rows();
            if selected < self.top {
                self.top = selected;
            } else if selected >= self.top + rows {
                self.top = selected + 1 - rows;
            }
        }
    }

    /// Makes an entry the selected one. The name of a file goes into the
    /// text field.
    fn select(&mut self, index: usize) {
        if self.entries.is_empty() {
            return;
        }
        let index = index.min(self.entries.len() - 1);
        self.selected = Some(index);
        if !self.entries[index].is_dir {
            let name = self.entries[index].name.clone();
            self.name.set_text(&name);
        }
        self.remark = "";
        self.show_selected();
    }

    fn move_selection(&mut self, by: isize) {
        let index = match self.selected {
            Some(selected) => selected.saturating_add_signed(by),
            None if by < 0 => self.entries.len().saturating_sub(1),
            None => 0,
        };
        self.select(index);
    }

    /// The user is done choosing: opens the folder that is meant, or takes
    /// the file.
    fn accept(&mut self) -> Handled {
        let selected_folder = self.selected.filter(|&index| self.entries[index].is_dir);
        let typed = self.name.text();
        let typed = typed.trim();
        // With the keyboard in the list, a folder there is the one meant.
        if let Some(index) = selected_folder.filter(|_| !self.name.is_focused() || typed.is_empty()) {
            let folder = path::join(&self.folder, &self.entries[index].name);
            self.enter(&folder);
            return Handled::Changed;
        }
        if typed.is_empty() {
            self.remark = if self.save { "Type a name for the file first." } else { "Choose a file first." };
            return Handled::Changed;
        }
        let target = path::normalize(&self.folder, typed);
        match fs::metadata(&target) {
            Ok(found) if found.is_dir => {
                self.enter(&target);
                self.name.set_text("");
                Handled::Changed
            }
            Ok(_) => {
                self.result = Some(target);
                Handled::Done
            }
            Err(FsError::NotFound) if self.save => {
                if matches!(fs::metadata(path::parent(&target)), Ok(folder) if folder.is_dir) {
                    self.result = Some(target);
                    Handled::Done
                } else {
                    self.remark = "There is no such folder.";
                    Handled::Changed
                }
            }
            Err(FsError::NotFound) => {
                self.remark = "There is no file with this name here.";
                Handled::Changed
            }
            Err(error) => {
                self.remark = explain(error);
                Handled::Changed
            }
        }
    }

    fn press_button(&mut self, button: PickButton) -> Handled {
        match button {
            PickButton::Up => {
                self.go_up();
                Handled::Changed
            }
            PickButton::Accept => self.accept(),
            PickButton::Cancel => {
                self.cancel();
                Handled::Done
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Handled {
        let in_list = !self.name.is_focused();
        let rows = self.rows() as isize;
        match key.key {
            Key::Escape => {
                self.cancel();
                return Handled::Done;
            }
            Key::Enter => return self.accept(),
            Key::Tab => self.name.set_focused(in_list),
            Key::Up if key.modifiers.alt => self.go_up(),
            Key::Up => self.move_selection(-1),
            Key::Down => self.move_selection(1),
            Key::PageUp => self.move_selection(-rows),
            Key::PageDown => self.move_selection(rows),
            Key::Home if in_list => self.select(0),
            Key::End if in_list => self.select(usize::MAX),
            Key::Backspace if in_list => self.go_up(),
            _ => {
                // Typing goes to the name, wherever the keyboard was.
                if in_list && key.character.is_some_and(|ch| !ch.is_control()) && !key.modifiers.ctrl {
                    self.name.set_focused(true);
                }
                if !self.name.is_focused() || self.name.key(&key) == Edited::No {
                    return Handled::Ignored;
                }
                self.remark = "";
            }
        }
        Handled::Changed
    }
}

impl Panel for FilePicker {
    fn place(&mut self, client: Rect) {
        let width = (client.w - 2 * PANEL_MARGIN).clamp(240, PICKER_WIDTH);
        let height = (client.h - 2 * PANEL_MARGIN).clamp(200, PICKER_HEIGHT);
        self.rect = Rect::new(
            client.x + (client.w - width) / 2,
            (client.y + (client.h - height) / 2).max(client.y + 4),
            width,
            height,
        );
        let (left, right) = (self.rect.x + PANEL_INSET, self.rect.right() - PANEL_INSET);
        let buttons = self.button_rect(PickButton::Accept).y;
        let name = buttons - 12 - theme::CONTROL_HEIGHT;
        let top = self.button_rect(PickButton::Up).bottom() + 8;
        self.list = Rect::new(left, top, right - left, (name - 8 - top).max(PICK_ROW + 2));
        let label = font::text_width("Name") + 10;
        self.name
            .place(Rect::new(left + label, name, right - left - label, theme::CONTROL_HEIGHT));
        self.set_scroll(self.top);
        self.scrollbar.set(
            Rect::new(self.list.right() - theme::SCROLLBAR - 1, self.list.y + 1, theme::SCROLLBAR, self.list.h - 2),
            self.entries.len(),
            self.rows(),
            self.top,
        );
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        painter.panel(self.rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        let left = self.rect.x + PANEL_INSET;
        painter.bold(left, self.rect.y + PANEL_INSET, self.title(), theme::TEXT);

        // The folder and the way out of it.
        let up = self.button_rect(PickButton::Up);
        let touch = Touch::new(self.hovered == Some(PickButton::Up), self.pressed == Some(PickButton::Up))
            .disabled(self.at_the_top());
        icon_button(painter, up, Icon::Up, touch);
        painter.icon(Icon::Folder, icons::SMALL, up.right() + 8, up.y + (up.h - icons::SMALL as i32) / 2, theme::TEXT);
        // The way to the folder, in the words the File Explorer uses.
        let mut shown = String::from("Computer");
        for part in self.folder.split('/').filter(|part| !part.is_empty()) {
            shown.push_str(" > ");
            shown.push_str(part);
        }
        let x = up.right() + 8 + icons::SMALL as i32 + 6;
        painter.text_fitted(x, text_y(up), &shown, self.rect.right() - PANEL_INSET - x, theme::TEXT, Weight::Regular);

        // The list.
        painter.panel(self.list, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        let scrolling = self.scrollbar.needed();
        let room = self.list.w - 2 - if scrolling { theme::SCROLLBAR } else { 0 };
        for row in 0..self.rows() {
            let index = self.top + row;
            let Some(entry) = self.entries.get(index) else {
                break;
            };
            let area = self.row_rect(row);
            if area.bottom() > self.list.bottom() - 1 {
                break;
            }
            let area = Rect::new(area.x, area.y, room, area.h);
            if self.selected == Some(index) {
                let color = if self.name.is_focused() { theme::HOVER } else { theme::SELECTION };
                painter.round(area.inset(1), 4, color);
            } else if self.hovered_row == Some(index) {
                painter.round(area.inset(1), 4, theme::HOVER);
            }
            let icon = if entry.is_dir {
                Icon::Folder
            } else if looks_like_text(&entry.name) {
                Icon::TextFile
            } else {
                Icon::File
            };
            painter.icon(icon, icons::SMALL, area.x + 8, area.y + (area.h - icons::SMALL as i32) / 2, theme::TEXT);
            let x = area.x + 8 + icons::SMALL as i32 + 8;
            painter.text_fitted(x, text_y(area), &entry.name, area.right() - 8 - x, theme::TEXT, Weight::Regular);
        }
        if self.entries.is_empty() {
            let words = self.problem.unwrap_or("This folder is empty.");
            for (index, line) in wrap(words, ((self.list.w - 24) / CELL).max(1) as usize).iter().enumerate() {
                painter.text(
                    self.list.x + 12,
                    self.list.y + 10 + index as i32 * DIALOG_LINE,
                    line,
                    theme::TEXT_MUTED,
                );
            }
        }
        self.scrollbar.paint(painter, false);

        // The name and the buttons.
        let name = self.name.rect();
        painter.text(left, text_y(name), "Name", theme::TEXT_MUTED);
        self.name.paint(painter);
        let accept = self.button_rect(PickButton::Accept);
        if !self.remark.is_empty() {
            painter.text_fitted(
                left,
                text_y(accept),
                self.remark,
                accept.x - 10 - left,
                theme::DANGER,
                Weight::Regular,
            );
        }
        for (which, label, look) in [
            (PickButton::Accept, self.accept_label(), Look::Primary),
            (PickButton::Cancel, "Cancel", Look::Plain),
        ] {
            let touch = Touch::new(self.hovered == Some(which), self.pressed == Some(which));
            button(painter, self.button_rect(which), label, look, touch);
        }
    }

    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled {
        match event {
            WindowEvent::Key(key) if key.pressed => return self.key(key),
            WindowEvent::Wheel { delta, .. } => {
                let top = self.top.saturating_add_signed(delta as isize * 3);
                self.set_scroll(top);
            }
            WindowEvent::MouseMove { x, y } => {
                window.set_cursor(if self.name.contains(x, y) { Cursor::Text } else { Cursor::Arrow });
                if self.name.is_selecting() {
                    self.name.drag(x);
                } else if let Some(top) = self.scrollbar.drag(x, y) {
                    self.set_scroll(top);
                } else {
                    let (button, row) = (self.button_at(x, y), self.row_at(x, y));
                    if (button, row) == (self.hovered, self.hovered_row) {
                        return Handled::Ignored;
                    }
                    self.hovered = button;
                    self.hovered_row = row;
                }
            }
            WindowEvent::MouseLeave => {
                self.hovered = None;
                self.hovered_row = None;
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Right,
                ..
            } => {
                if self.name.contains(x, y) {
                    self.name.set_focused(true);
                    window.popup_menu(x, y, self.name.menu_items());
                } else {
                    // On a line of the list the menu is about that line,
                    // and everywhere it offers what the buttons do.
                    if let Some(index) = self.row_at(x, y) {
                        self.name.set_focused(false);
                        self.select(index);
                    }
                    let item = |button: PickButton, label: &str| MenuItem::new(MENU_ANSWER + button as u16, label);
                    let items = alloc::vec![
                        item(PickButton::Accept, self.accept_label()),
                        item(PickButton::Up, "Go up one folder").enabled(!self.at_the_top()),
                        MenuItem::separator(),
                        item(PickButton::Cancel, "Cancel"),
                    ];
                    window.popup_menu(x, y, items);
                }
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => {
                if self.name.contains(x, y) {
                    self.name.set_focused(true);
                    self.name.press(x, clicks, modifiers.shift);
                } else if self.scrollbar.contains(x, y) {
                    if let Some(top) = self.scrollbar.press(x, y) {
                        self.set_scroll(top);
                    }
                } else if let Some(index) = self.row_at(x, y) {
                    self.name.set_focused(false);
                    self.select(index);
                    if clicks == 2 {
                        return self.accept();
                    }
                } else if let Some(button) = self.button_at(x, y) {
                    self.pressed = Some(button);
                    self.hovered = Some(button);
                } else {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => {
                self.name.release();
                self.scrollbar.release();
                if let Some(button) = self.pressed.take()
                    && self.button_at(x, y) == Some(button)
                    && !(button == PickButton::Up && self.at_the_top())
                {
                    return self.press_button(button);
                }
            }
            WindowEvent::Menu(Some(id)) => {
                let buttons = [PickButton::Up, PickButton::Accept, PickButton::Cancel];
                match buttons.into_iter().find(|&button| MENU_ANSWER + button as u16 == id) {
                    Some(button) => return self.press_button(button),
                    None => {
                        self.name.menu(id);
                    }
                }
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn cancel(&mut self) {
        self.result = None;
    }
}

/// Whether the name of a file ends like that of a text file. Only for the
/// picture next to the name: what a file really holds shows when it is
/// opened.
pub fn looks_like_text(name: &str) -> bool {
    const ENDINGS: [&str; 12] = [
        "txt", "md", "log", "cfg", "ini", "csv", "rs", "toml", "json", "xml", "htm", "html",
    ];
    match name.rsplit_once('.') {
        Some((_, ending)) => ENDINGS.iter().any(|known| ending.eq_ignore_ascii_case(known)),
        None => false,
    }
}

/// Lets the user choose a file. With `save`, a file that does not exist yet
/// can be named, and `name` is the name that is offered; without, the file
/// has to exist. The panel starts in `folder`. Returns the full path of the
/// file, or `None` if the user thought better of it.
pub fn pick_file(
    window: &Window,
    behind: &mut dyn FnMut(&mut Canvas<'_>),
    save: bool,
    folder: &str,
    name: &str,
) -> Option<String> {
    let mut picker = FilePicker::new(save, folder, name);
    run_panel(window, behind, &mut picker, false);
    test_line!("picker", "chose {}", picker.result.as_deref().unwrap_or("nothing"));
    picker.result
}
