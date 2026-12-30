//! Editing text with the keyboard and with a menu, the same way in every
//! place where text is typed.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_lang::tr;
use duffos_text::{Document, TAB_WIDTH, sign_at};

use crate::menu::MenuItem;
use crate::once::InitCell;

/// Numbers of the menu items for editing text. Programs number their own
/// items below these.
pub const MENU_UNDO: u16 = 0xFF00;
pub const MENU_REDO: u16 = 0xFF01;
pub const MENU_CUT: u16 = 0xFF02;
pub const MENU_COPY: u16 = 0xFF03;
pub const MENU_PASTE: u16 = 0xFF04;
pub const MENU_SELECT_ALL: u16 = 0xFF05;

/// What a key or a menu item did to a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edited {
    /// Nothing: it was not about the text.
    No,
    /// The caret or the selection moved.
    Caret,
    /// The text changed.
    Text,
    /// It could not be done, for the reason given: a sentence in the language
    /// in use.
    Refused(&'static str),
}

/// What is said of a selection the clipboard does not take.
fn too_much_to_copy() -> Edited {
    Edited::Refused(tr("There is too much text selected to copy it."))
}

/// What is said of a text the field does not take.
pub(super) fn too_much_to_paste() -> Edited {
    Edited::Refused(tr("There is no room for that much text."))
}

// --- The clipboard -----------------------------------------------------------

/// Where text goes that is copied, and where text comes from that is
/// pasted. Editing works without one: nothing is copied or pasted then.
#[derive(Clone, Copy)]
pub struct Clipboard {
    /// The text it holds, if it holds text.
    pub text: fn() -> Option<String>,
    /// Puts text on it. `false` if that is more than it takes.
    pub set_text: fn(&str) -> bool,
    /// Whether there is text on it.
    pub has_text: fn() -> bool,
}

static CLIPBOARD: InitCell<Clipboard> = InitCell::new();

/// Says which clipboard the text fields use. The first that is named here
/// stays.
pub fn use_clipboard(clipboard: Clipboard) {
    let _ = CLIPBOARD.set(clipboard);
}

/// The text on the clipboard, if there is any.
pub(super) fn clipboard_text() -> Option<String> {
    (CLIPBOARD.get()?.text)().filter(|text| !text.is_empty())
}

/// Whether there is something to paste.
pub(super) fn can_paste() -> bool {
    CLIPBOARD.get().is_some_and(|clipboard| (clipboard.has_text)())
}

// --- Keys and menu items -----------------------------------------------------

/// Puts the selected text on the clipboard.
fn copy(document: &Document) -> Edited {
    let (Some(text), Some(clipboard)) = (document.selected_text(), CLIPBOARD.get()) else {
        return Edited::No;
    };
    if (clipboard.set_text)(&text) { Edited::Caret } else { too_much_to_copy() }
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
    match clipboard_text() {
        Some(text) => insert(document, &text),
        None => Edited::No,
    }
}

pub(super) fn changed(done: bool) -> Edited {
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
        too_much_to_paste()
    }
}

/// The items for editing text, for a menu. `history` adds the two for
/// taking changes back.
pub fn edit_menu_items(document: &Document, history: bool) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if history {
        items.push(MenuItem::new(MENU_UNDO, tr("Undo")).shortcut("Ctrl+Z").enabled(document.can_undo()));
        items.push(MenuItem::new(MENU_REDO, tr("Redo")).shortcut("Ctrl+Y").enabled(document.can_redo()));
        items.push(MenuItem::separator());
    }
    items.extend(items_for(document.selection().is_some(), !document.is_empty()));
    items
}

/// The items for the clipboard and the selection: whether something can be
/// copied, and whether there is something to select.
pub(super) fn items_for(copies: bool, selects: bool) -> [MenuItem; 5] {
    [
        MenuItem::new(MENU_CUT, tr("Cut")).shortcut("Ctrl+X").enabled(copies),
        MenuItem::new(MENU_COPY, tr("Copy")).shortcut("Ctrl+C").enabled(copies),
        MenuItem::new(MENU_PASTE, tr("Paste")).shortcut("Ctrl+V").enabled(can_paste()),
        MenuItem::separator(),
        MenuItem::new(MENU_SELECT_ALL, tr("Select all")).shortcut("Ctrl+A").enabled(selects),
    ]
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
    let (mut cell, mut at) = (0, 0);
    while at < line.len() && cell < first + cells {
        let (ch, next) = sign_at(line, at);
        at = next;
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
