//! A box to type one line of text into.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use duffos_kcore::keyboard::KeyEvent;
use duffos_text::{Document, Position};

use super::edit::{self, Edited, cells_of, edit_key, edit_menu, edit_menu_items};
use super::secret::Secret;
use crate::canvas::Rect;
use crate::font::{CELL_H, CELL_W, Weight};
use crate::icons::{self, Icon};
use crate::menu::MenuItem;
use crate::painter::{Painter, text_y};
use crate::theme;

/// Width of a character in pixels.
const CELL: i32 = CELL_W as i32;
/// Blank space between the edge of a text field and its text.
const FIELD_INSET: i32 = 8;
/// Side of the dot that stands for a character in a masked field. A letter
/// is as wide.
const DOT: i32 = 6;

/// What a text field holds.
enum Content {
    /// A text that anybody may read.
    Open(Document),
    /// One that shows as dots.
    Masked(Secret),
}

/// Number of the characters that lie in the first `bytes` bytes of a line.
fn column_of(line: &[char], bytes: usize) -> usize {
    let mut end = 0;
    let lies_in = |ch: &&char| {
        end += ch.len_utf8();
        end <= bytes
    };
    line.iter().take_while(lies_in).count()
}

/// A box to type one line of text into.
pub struct TextField {
    content: Content,
    /// What a masked field holds shows as it is.
    is_readable: bool,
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
            content: Content::Open(Document::single_line()),
            is_readable: false,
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

    /// Says something else while the field is empty: the same in another
    /// language. What is typed, what is chosen and what can be undone stay.
    pub fn set_hint(&mut self, hint: &'static str) {
        self.hint = hint;
    }

    /// Whether the field is for a password: it shows a dot for each
    /// character, nothing can be copied out of it, and what it holds is
    /// wiped from memory when the field is emptied or done with. For a field
    /// that is empty: what it held is given up. It takes
    /// [`super::MAX_SECRET_BYTES`] bytes.
    pub fn masked(mut self, masked: bool) -> Self {
        self.content = if masked {
            Content::Masked(Secret::new())
        } else {
            Content::Open(Document::single_line())
        };
        self.first = 0;
        self
    }

    /// For a masked field whose secret is typed off a piece of paper, forty letters and digits
    /// for instance: it shows what it holds, so that one can compare. All else stays: nothing
    /// can be copied out of it, and what it holds is wiped.
    pub fn readable(mut self) -> Self {
        self.is_readable = true;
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

    /// The text of the field. A masked field does not hand out copies of
    /// what it holds, so there it is empty: [`Self::secret`] shows it.
    pub fn text(&self) -> String {
        match &self.content {
            Content::Open(document) => document.text(),
            Content::Masked(_) => String::new(),
        }
    }

    /// What a masked field holds, in the one place where it is kept;
    /// `None` for every other field. A copy of it is for whoever makes it to
    /// wipe.
    pub fn secret(&self) -> Option<&str> {
        match &self.content {
            Content::Open(_) => None,
            Content::Masked(secret) => Some(secret.text()),
        }
    }

    pub fn is_empty(&self) -> bool {
        match &self.content {
            Content::Open(document) => document.is_empty(),
            Content::Masked(secret) => secret.is_empty(),
        }
    }

    /// Replaces what the field holds; the caret goes to the end.
    pub fn set_text(&mut self, text: &str) {
        match &mut self.content {
            Content::Open(document) => {
                *document = Document::single_line();
                document.insert(text);
            }
            Content::Masked(secret) => {
                secret.clear();
                secret.insert(text);
            }
        }
        self.first = 0;
        self.follow_caret();
    }

    pub fn select_all(&mut self) {
        match &mut self.content {
            Content::Open(document) => document.select_all(),
            Content::Masked(secret) => secret.select_all(),
        }
        self.follow_caret();
    }

    /// Selects the first `count` characters: the name of a file without
    /// its ending, for instance.
    pub fn select_first(&mut self, count: usize) {
        self.move_to(0, false);
        self.move_to(count, true);
        self.first = 0;
    }

    /// The bytes of [`Self::text`] that are chosen, or the place of the caret
    /// if none are. Nothing in a masked field.
    pub fn selected(&self) -> Range<usize> {
        let Content::Open(document) = &self.content else { return 0..0 };
        let (start, end) = document.selection().unwrap_or((document.caret(), document.caret()));
        let line = document.line(0);
        let bytes = |column: usize| line[..column].iter().map(|ch| ch.len_utf8()).sum();
        bytes(start.column)..bytes(end.column)
    }

    /// Puts a text in the place of these bytes of [`Self::text`], and the caret
    /// behind it: for keys on the screen that write into the field. It can be
    /// undone like what is typed. A masked field stays as it is.
    pub fn replace(&mut self, bytes: Range<usize>, text: &str) {
        if let Content::Open(document) = &mut self.content {
            let place = |byte: usize| Position::new(0, column_of(document.line(0), byte));
            let (start, end) = (place(bytes.start), place(bytes.end));
            document.move_to(start, false);
            document.move_to(end, true);
            if text.is_empty() {
                document.delete_selection();
                // Nothing may have been there to take away.
                document.move_to(start, false);
            } else {
                document.insert(text);
            }
        }
        self.follow_caret();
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

    /// Puts the caret in front of a character.
    fn move_to(&mut self, column: usize, extend: bool) {
        match &mut self.content {
            Content::Open(document) => document.move_to(Position::new(0, column), extend),
            Content::Masked(secret) => secret.move_to(column, extend),
        }
    }

    /// The cell the caret is in front of.
    fn caret_cell(&self) -> usize {
        match &self.content {
            Content::Open(document) => document.cell(0, document.caret().column),
            Content::Masked(secret) => secret.caret(),
        }
    }

    /// Number of cells the text takes.
    fn cells(&self) -> usize {
        match &self.content {
            Content::Open(document) => document.cell(0, usize::MAX),
            Content::Masked(secret) => secret.len(),
        }
    }

    /// The cells the selection begins and ends in front of.
    fn selected_cells(&self) -> Option<(usize, usize)> {
        match &self.content {
            Content::Open(document) => {
                let (start, end) = document.selection()?;
                Some((document.cell(0, start.column), document.cell(0, end.column)))
            }
            Content::Masked(secret) => secret.selection(),
        }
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
        let caret = self.caret_cell();
        let columns = self.columns();
        if caret < self.first {
            self.first = caret;
        } else if caret >= self.first + columns {
            self.first = caret + 1 - columns;
        }
        // No blank space behind the text while there is text in front.
        self.first = self.first.min((self.cells() + 1).saturating_sub(columns));
    }

    /// The character that the place `x` is nearest to the front of.
    fn column_at(&self, x: i32) -> usize {
        let cell = self.first as i32 + (x - self.text_x() + CELL / 2).div_euclid(CELL);
        let cell = cell.max(0) as usize;
        match &self.content {
            Content::Open(document) => document.column_at_cell(0, cell),
            Content::Masked(_) => cell,
        }
    }

    /// A key for the field. The keys that go up and down, Enter, Tab and
    /// Escape are not for it.
    pub fn key(&mut self, key: &KeyEvent) -> Edited {
        let edited = match &mut self.content {
            Content::Open(document) => edit_key(document, key, false, 1),
            Content::Masked(secret) => secret.key(key),
        };
        self.follow_caret();
        edited
    }

    /// The left mouse button went down in the field at `x`.
    pub fn press(&mut self, x: i32, clicks: u8, extend: bool) {
        let column = self.column_at(x);
        match (clicks, &mut self.content) {
            (1, _) => self.move_to(column, extend),
            (2, Content::Open(document)) => document.select_word(Position::new(0, column)),
            // Where the words of a password end is nobody's business.
            _ => self.select_all(),
        }
        self.selecting = true;
        self.follow_caret();
    }

    /// The pointer moved to `x` while the button is held.
    pub fn drag(&mut self, x: i32) {
        if self.selecting {
            self.move_to(self.column_at(x), true);
            self.follow_caret();
        }
    }

    pub fn release(&mut self) {
        self.selecting = false;
    }

    /// The items for the menu of the right mouse button.
    pub fn menu_items(&self) -> Vec<MenuItem> {
        match &self.content {
            Content::Open(document) => edit_menu_items(document, false),
            Content::Masked(secret) => edit::items_for(false, !secret.is_empty()).into(),
        }
    }

    /// Carries out an item of that menu.
    pub fn menu(&mut self, id: u16) -> Edited {
        let edited = match &mut self.content {
            Content::Open(document) => edit_menu(document, id),
            Content::Masked(secret) => secret.menu(id),
        };
        self.follow_caret();
        edited
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>) {
        let line = if self.focused { theme::ACCENT_MARK } else { theme::BORDER };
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
        if self.is_empty() {
            painter.text_fitted(x, y, self.hint, columns as i32 * CELL, theme::TEXT_FAINT, Weight::Regular);
        }
        let cell_x = |cell: usize| x + (cell.clamp(self.first, self.first + columns) - self.first) as i32 * CELL;
        if let Some((start, end)) = self.selected_cells() {
            let (from, to) = (cell_x(start), cell_x(end));
            let color = if self.focused { theme::SELECTION } else { theme::HOVER };
            painter.fill(Rect::new(from, y - 2, to - from, CELL_H as i32 + 4), color);
        }
        match &self.content {
            Content::Open(document) => {
                painter.text(x, y, &cells_of(document.line(0), self.first, columns), theme::TEXT);
            }
            Content::Masked(secret) if self.is_readable => {
                let mut bytes = [0; 4];
                for (cell, sign) in secret.text().chars().enumerate().skip(self.first).take(columns) {
                    painter.text(cell_x(cell), y, sign.encode_utf8(&mut bytes), theme::TEXT);
                }
            }
            Content::Masked(secret) => {
                for cell in self.first..secret.len().min(self.first + columns) {
                    // The last column of a cell is the space between two
                    // letters.
                    let dot = Rect::new(cell_x(cell) + (CELL - 1 - DOT) / 2, y + (CELL_H as i32 - DOT) / 2, DOT, DOT);
                    painter.round(dot, DOT / 2, theme::TEXT);
                }
            }
        }
        if self.focused {
            let caret = cell_x(self.caret_cell());
            painter.fill(Rect::new(caret - 1, y - 1, 2, CELL_H as i32 + 2), theme::TEXT);
        }
    }
}
