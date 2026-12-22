//! A line of text that is not to be read: a password.
//!
//! It is kept in one place that never grows, so that no part of it is left
//! behind somewhere else in the memory, and that place is wiped when the
//! line is done with. There is nothing to take back: a step that can be
//! taken back is a copy.

use alloc::boxed::Box;

use duffos_kcore::keyboard::{Key, KeyEvent};
use zeroize::{Zeroize, Zeroizing};

use super::edit::{self, Edited};

/// The most bytes a masked text field takes.
pub const MAX_SECRET_BYTES: usize = 128;

pub(super) struct Secret {
    /// The text as UTF-8; what lies behind it is zero. In a box, because
    /// what is moved leaves a copy where it was.
    bytes: Box<Zeroizing<[u8; MAX_SECRET_BYTES]>>,
    /// How many of the bytes are the text.
    length: usize,
    /// The place of the caret, counted in characters.
    caret: usize,
    /// The other end of the selection, if there is one.
    anchor: Option<usize>,
}

impl Secret {
    pub fn new() -> Self {
        Self {
            bytes: Box::new(Zeroizing::new([0; MAX_SECRET_BYTES])),
            length: 0,
            caret: 0,
            anchor: None,
        }
    }

    pub fn text(&self) -> &str {
        // Only whole characters are put in and taken out.
        core::str::from_utf8(&self.bytes[..self.length]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Number of characters.
    pub fn len(&self) -> usize {
        self.text().chars().count()
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Where the selection begins and ends, if anything is selected.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor.filter(|&anchor| anchor != self.caret)?;
        Some((anchor.min(self.caret), anchor.max(self.caret)))
    }

    /// All the bytes there are for the text.
    #[cfg(test)]
    pub fn kept(&self) -> &[u8] {
        &self.bytes[..]
    }

    /// Wipes the text.
    pub fn clear(&mut self) {
        self.bytes.zeroize();
        self.length = 0;
        self.caret = 0;
        self.anchor = None;
    }

    pub fn move_to(&mut self, place: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = place.min(self.len());
    }

    pub fn select_all(&mut self) {
        self.move_to(0, false);
        self.move_to(usize::MAX, true);
    }

    /// The byte at which a character begins.
    fn byte_of(&self, place: usize) -> usize {
        self.text().char_indices().nth(place).map_or(self.length, |(byte, _)| byte)
    }

    /// Takes the characters from `start` to `end` out. Returns whether
    /// there were any.
    fn remove(&mut self, start: usize, end: usize) -> bool {
        let (from, to) = (self.byte_of(start), self.byte_of(end));
        self.bytes.copy_within(to..self.length, from);
        let length = self.length - (to - from);
        self.bytes[length..self.length].zeroize();
        self.length = length;
        self.caret = start;
        self.anchor = None;
        from != to
    }

    fn remove_selection(&mut self) -> bool {
        self.selection().is_some_and(|(start, end)| self.remove(start, end))
    }

    /// Puts text where the caret is, in place of the selection. What is no
    /// character that shows is left out: a line break at the end of a
    /// password that is pasted is hardly a part of it. Returns `false`, and
    /// changes nothing, if there is no room for all of it.
    pub fn insert(&mut self, text: &str) -> bool {
        let typed = || text.chars().filter(|ch| !ch.is_control());
        let more: usize = typed().map(char::len_utf8).sum();
        let selected = self.selection().map_or(0, |(start, end)| self.byte_of(end) - self.byte_of(start));
        if self.length - selected + more > MAX_SECRET_BYTES {
            return false;
        }
        self.remove_selection();
        self.anchor = None;
        let mut at = self.byte_of(self.caret);
        self.bytes.copy_within(at..self.length, at + more);
        self.length += more;
        for ch in typed() {
            let end = at + ch.len_utf8();
            ch.encode_utf8(&mut self.bytes[at..end]);
            at = end;
            self.caret += 1;
        }
        true
    }

    /// A key for the line, as [`edit::edit_key`] takes one for a text that
    /// can be read. Nothing here copies or cuts, and nothing tells where a
    /// word ends: the keys that go from word to word go to the ends.
    pub fn key(&mut self, key: &KeyEvent) -> Edited {
        if !key.pressed || key.modifiers.alt {
            return Edited::No;
        }
        let (ctrl, shift) = (key.modifiers.ctrl, key.modifiers.shift);
        match key.key {
            Key::Character('a') if ctrl => self.select_all(),
            Key::Character('v') if ctrl => return self.paste(),
            Key::Insert if shift => return self.paste(),
            Key::Left if ctrl => self.move_to(0, shift),
            Key::Right if ctrl => self.move_to(usize::MAX, shift),
            Key::Home => self.move_to(0, shift),
            Key::End => self.move_to(usize::MAX, shift),
            // Without Shift, a selection collapses to its end on that side.
            Key::Left => match self.selection() {
                Some((start, _)) if !shift => self.move_to(start, false),
                _ => self.move_to(self.caret.saturating_sub(1), shift),
            },
            Key::Right => match self.selection() {
                Some((_, end)) if !shift => self.move_to(end, false),
                _ => self.move_to(self.caret + 1, shift),
            },
            Key::Backspace => {
                let start = if ctrl { 0 } else { self.caret.saturating_sub(1) };
                return edit::changed(self.remove_selection() || self.remove(start, self.caret));
            }
            // With Shift that is the key for cutting.
            Key::Delete if !shift => {
                let end = if ctrl { usize::MAX } else { self.caret + 1 };
                return edit::changed(self.remove_selection() || self.remove(self.caret, end));
            }
            Key::Character(_) if !ctrl => {
                let Some(ch) = key.character.filter(|ch| !ch.is_control()) else {
                    return Edited::No;
                };
                return self.type_in(ch.encode_utf8(&mut [0; 4]));
            }
            _ => return Edited::No,
        }
        Edited::Caret
    }

    /// Carries out an item of the menu of the right mouse button.
    pub fn menu(&mut self, id: u16) -> Edited {
        match id {
            edit::MENU_PASTE => self.paste(),
            edit::MENU_SELECT_ALL => {
                self.select_all();
                Edited::Caret
            }
            _ => Edited::No,
        }
    }

    fn paste(&mut self) -> Edited {
        match edit::clipboard_text() {
            // The clipboard keeps what it holds; the copy that was made for
            // the field is wiped.
            Some(text) => self.type_in(&Zeroizing::new(text)),
            None => Edited::No,
        }
    }

    fn type_in(&mut self, text: &str) -> Edited {
        if self.insert(text) { Edited::Text } else { Edited::Refused(edit::TOO_MUCH_TO_PASTE) }
    }
}
