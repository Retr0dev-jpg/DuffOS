//! Editing of the command line, with a history of earlier commands.
//!
//! The editor only keeps the text and the cursor position; showing them is
//! up to the terminal that owns the editor.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_text::{joined, sign_at};

/// Longest command line, in characters.
pub const MAX_LINE: usize = 512;
/// Number of earlier commands that are remembered.
pub const MAX_HISTORY: usize = 50;

/// What a key did to the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Nothing changed.
    Nothing,
    /// The text or the cursor position changed.
    Changed,
    /// Enter was pressed: this is the finished line. The editor is empty again.
    Submitted(String),
    /// Ctrl+C was pressed: the line was thrown away. Holds what it was.
    Cancelled(String),
}

/// A line of text being typed.
#[derive(Default)]
pub struct LineEditor {
    line: Vec<char>,
    /// Position of the cursor: the index of the character it is in front of.
    cursor: usize,
    history: Vec<String>,
    /// While walking through the history: the index of the entry shown.
    browsing: Option<usize>,
    /// The line that was being typed before the walk through the history.
    stash: Vec<char>,
}

impl LineEditor {
    /// An empty line and an empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// The text typed so far.
    pub fn text(&self) -> String {
        self.line.iter().collect()
    }

    /// The cursor position, in characters from the start of the line.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Where the sign in front of the cursor begins: a letter and the accent
    /// behind it are one, also here. There is one.
    fn before(&self) -> usize {
        match self.line[..self.cursor] {
            [.., letter, accent] if joined(letter, accent).is_some() => self.cursor - 2,
            _ => self.cursor - 1,
        }
    }

    /// Where the sign behind the cursor ends. There is one.
    fn after(&self) -> usize {
        sign_at(&self.line, self.cursor).1
    }

    /// The remembered commands, oldest first.
    pub fn history(&self) -> &[String] {
        &self.history
    }

    fn replace_line(&mut self, text: Vec<char>) {
        self.cursor = text.len();
        self.line = text;
    }

    fn take_line(&mut self) -> String {
        let text = self.text();
        self.line.clear();
        self.cursor = 0;
        self.browsing = None;
        self.stash.clear();
        text
    }

    /// Has the arrow keys bring back a command. Every line that is entered is remembered by itself.
    pub fn remember(&mut self, command: &str) {
        if command.trim().is_empty() || self.history.last().is_some_and(|last| last == command) {
            return;
        }
        if self.history.len() == MAX_HISTORY {
            self.history.remove(0);
        }
        self.history.push(command.into());
    }

    /// Shows the history entry `steps` away from the current position.
    fn browse(&mut self, older: bool) -> Edit {
        let target = match (self.browsing, older) {
            (None, true) => self.history.len().checked_sub(1),
            (Some(index), true) => Some(index.saturating_sub(1)),
            (Some(index), false) if index + 1 < self.history.len() => Some(index + 1),
            // Past the newest entry: back to what was being typed.
            (Some(_), false) => {
                self.browsing = None;
                let stash = core::mem::take(&mut self.stash);
                self.replace_line(stash);
                return Edit::Changed;
            }
            (None, false) => None,
        };
        let Some(index) = target else {
            return Edit::Nothing;
        };
        if self.browsing == Some(index) {
            return Edit::Nothing;
        }
        if self.browsing.is_none() {
            self.stash = core::mem::take(&mut self.line);
        }
        self.browsing = Some(index);
        let entry = self.history[index].chars().collect();
        self.replace_line(entry);
        Edit::Changed
    }

    /// Puts text into the line at the cursor, as if it had been typed. Of
    /// several lines only the first is taken; tabs become blanks and
    /// control characters are left out.
    pub fn insert(&mut self, text: &str) -> Edit {
        let mut changed = false;
        for ch in text.chars().take_while(|&ch| ch != '\n' && ch != '\r') {
            let ch = if ch == '\t' { ' ' } else { ch };
            if !ch.is_control() && self.line.len() < MAX_LINE {
                self.line.insert(self.cursor, ch);
                self.cursor += 1;
                changed = true;
            }
        }
        if changed { Edit::Changed } else { Edit::Nothing }
    }

    /// Applies a key press to the line. Key releases do nothing.
    pub fn handle(&mut self, event: &KeyEvent) -> Edit {
        if !event.pressed {
            return Edit::Nothing;
        }
        if event.is_ctrl('c') {
            return Edit::Cancelled(self.take_line());
        }
        if event.modifiers.ctrl || event.modifiers.alt {
            return Edit::Nothing;
        }
        match event.key {
            Key::Enter => {
                let line = self.take_line();
                self.remember(&line);
                return Edit::Submitted(line);
            }
            Key::Backspace if self.cursor > 0 => {
                let from = self.before();
                self.line.drain(from..self.cursor);
                self.cursor = from;
            }
            Key::Delete if self.cursor < self.line.len() => {
                self.line.drain(self.cursor..self.after());
            }
            Key::Left if self.cursor > 0 => self.cursor = self.before(),
            Key::Right if self.cursor < self.line.len() => self.cursor = self.after(),
            Key::Home if self.cursor > 0 => self.cursor = 0,
            Key::End if self.cursor < self.line.len() => self.cursor = self.line.len(),
            Key::Up => return self.browse(true),
            Key::Down => return self.browse(false),
            Key::Character(_) => match event.character {
                Some(ch) if !ch.is_control() && self.line.len() < MAX_LINE => {
                    self.line.insert(self.cursor, ch);
                    self.cursor += 1;
                }
                _ => return Edit::Nothing,
            },
            _ => return Edit::Nothing,
        }
        Edit::Changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use duffos_kcore::keyboard::Modifiers;

    fn press(key: Key) -> KeyEvent {
        let character = match key {
            Key::Character(ch) => Some(ch),
            _ => None,
        };
        KeyEvent {
            key,
            pressed: true,
            modifiers: Modifiers::default(),
            character,
        }
    }

    fn type_text(editor: &mut LineEditor, text: &str) {
        for ch in text.chars() {
            // The key is named after its lower-case character.
            let event = KeyEvent {
                character: Some(ch),
                ..press(Key::Character(ch.to_ascii_lowercase()))
            };
            assert_eq!(editor.handle(&event), Edit::Changed);
        }
    }

    fn submit(editor: &mut LineEditor, text: &str) {
        type_text(editor, text);
        assert_eq!(editor.handle(&press(Key::Enter)), Edit::Submitted(text.into()));
    }

    #[test]
    fn typing_and_submitting() {
        let mut editor = LineEditor::new();
        type_text(&mut editor, "ls /Docs");
        assert_eq!((editor.text().as_str(), editor.cursor()), ("ls /Docs", 8));
        assert_eq!(editor.handle(&press(Key::Enter)), Edit::Submitted("ls /Docs".into()));
        assert_eq!((editor.text().as_str(), editor.cursor()), ("", 0));
        // An empty line can be submitted too.
        assert_eq!(editor.handle(&press(Key::Enter)), Edit::Submitted(String::new()));
    }

    #[test]
    fn cursor_movement_and_deletion() {
        let mut editor = LineEditor::new();
        type_text(&mut editor, "abcd");
        assert_eq!(editor.handle(&press(Key::Left)), Edit::Changed);
        assert_eq!(editor.handle(&press(Key::Left)), Edit::Changed);
        type_text(&mut editor, "X");
        assert_eq!((editor.text().as_str(), editor.cursor()), ("abXcd", 3));
        assert_eq!(editor.handle(&press(Key::Backspace)), Edit::Changed);
        assert_eq!(editor.handle(&press(Key::Delete)), Edit::Changed);
        assert_eq!((editor.text().as_str(), editor.cursor()), ("abd", 2));
        assert_eq!(editor.handle(&press(Key::Home)), Edit::Changed);
        assert_eq!(editor.cursor(), 0);
        // At the edges the keys do nothing.
        assert_eq!(editor.handle(&press(Key::Home)), Edit::Nothing);
        assert_eq!(editor.handle(&press(Key::Left)), Edit::Nothing);
        assert_eq!(editor.handle(&press(Key::Backspace)), Edit::Nothing);
        assert_eq!(editor.handle(&press(Key::End)), Edit::Changed);
        assert_eq!(editor.handle(&press(Key::Right)), Edit::Nothing);
        assert_eq!(editor.handle(&press(Key::Delete)), Edit::Nothing);
        assert_eq!(editor.text(), "abd");
    }

    #[test]
    fn a_letter_and_its_accent_are_one() {
        let mut editor = LineEditor::new();
        // The name of a file from a Mac, as it is pasted.
        editor.insert("ae\u{301}b");
        assert_eq!(editor.cursor(), 4);
        editor.handle(&press(Key::Left));
        editor.handle(&press(Key::Left));
        assert_eq!(editor.cursor(), 1);
        editor.handle(&press(Key::Right));
        assert_eq!(editor.cursor(), 3);
        editor.handle(&press(Key::Backspace));
        assert_eq!((editor.text().as_str(), editor.cursor()), ("ab", 1));
        editor.insert("e\u{301}");
        editor.handle(&press(Key::Left));
        editor.handle(&press(Key::Delete));
        assert_eq!((editor.text().as_str(), editor.cursor()), ("ab", 1));
    }

    #[test]
    fn history_walk() {
        let mut editor = LineEditor::new();
        submit(&mut editor, "first");
        submit(&mut editor, "second");
        submit(&mut editor, "second");
        submit(&mut editor, "   ");
        assert_eq!(editor.history(), ["first", "second"], "blank lines and repeats are not remembered");

        type_text(&mut editor, "draft");
        assert_eq!(editor.handle(&press(Key::Up)), Edit::Changed);
        assert_eq!((editor.text().as_str(), editor.cursor()), ("second", 6));
        assert_eq!(editor.handle(&press(Key::Up)), Edit::Changed);
        assert_eq!(editor.text(), "first");
        assert_eq!(editor.handle(&press(Key::Up)), Edit::Nothing, "already at the oldest entry");
        assert_eq!(editor.handle(&press(Key::Down)), Edit::Changed);
        assert_eq!(editor.text(), "second");
        // Past the newest entry the unfinished line comes back.
        assert_eq!(editor.handle(&press(Key::Down)), Edit::Changed);
        assert_eq!(editor.text(), "draft");
        assert_eq!(editor.handle(&press(Key::Down)), Edit::Nothing);

        // An entry from the history can be edited and submitted.
        editor.handle(&press(Key::Up));
        editor.handle(&press(Key::Up));
        type_text(&mut editor, "!");
        assert_eq!(editor.handle(&press(Key::Enter)), Edit::Submitted("first!".into()));
        assert_eq!(editor.history(), ["first", "second", "first!"]);
    }

    #[test]
    fn history_is_bounded() {
        let mut editor = LineEditor::new();
        for index in 0..MAX_HISTORY + 10 {
            submit(&mut editor, &format!("command {index}"));
        }
        assert_eq!(editor.history().len(), MAX_HISTORY);
        assert_eq!(editor.history()[0], "command 10");
        // Without a history, the arrow keys do nothing.
        assert_eq!(LineEditor::new().handle(&press(Key::Up)), Edit::Nothing);
        assert_eq!(LineEditor::new().handle(&press(Key::Down)), Edit::Nothing);
    }

    #[test]
    fn ctrl_c_cancels_the_line() {
        let mut editor = LineEditor::new();
        type_text(&mut editor, "rm -r /");
        let ctrl_c = KeyEvent {
            modifiers: Modifiers { ctrl: true, ..Modifiers::default() },
            ..press(Key::Character('c'))
        };
        assert_eq!(editor.handle(&ctrl_c), Edit::Cancelled("rm -r /".into()));
        assert_eq!(editor.text(), "");
        assert!(editor.history().is_empty(), "a cancelled line is not remembered");
        // Other Ctrl and Alt combinations type nothing.
        let ctrl_x = KeyEvent {
            modifiers: Modifiers { ctrl: true, ..Modifiers::default() },
            ..press(Key::Character('x'))
        };
        assert_eq!(editor.handle(&ctrl_x), Edit::Nothing);
        let alt_x = KeyEvent {
            modifiers: Modifiers { alt: true, ..Modifiers::default() },
            ..press(Key::Character('x'))
        };
        assert_eq!(editor.handle(&alt_x), Edit::Nothing);
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn ignores_what_it_cannot_use() {
        let mut editor = LineEditor::new();
        let release = KeyEvent { pressed: false, ..press(Key::Character('a')) };
        assert_eq!(editor.handle(&release), Edit::Nothing);
        for key in [Key::Tab, Key::Escape, Key::Function(1), Key::PageUp, Key::Shift, Key::Insert] {
            assert_eq!(editor.handle(&press(key)), Edit::Nothing);
        }
        // Control characters are not accepted, nor is a key that types nothing: an
        // accent that waits for its letter.
        for character in [Some('\u{7f}'), Some('\u{85}'), None] {
            let odd = KeyEvent { character, ..press(Key::Character('a')) };
            assert_eq!(editor.handle(&odd), Edit::Nothing);
        }
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn letters_of_other_languages_are_letters() {
        let mut editor = LineEditor::new();
        for ch in "cd città/€".chars() {
            assert_eq!(editor.handle(&KeyEvent { character: Some(ch), ..press(Key::Character('x')) }), Edit::Changed);
        }
        // The cursor counts characters and not bytes.
        assert_eq!((editor.text().as_str(), editor.cursor()), ("cd città/€", 10));
        editor.handle(&press(Key::Left));
        editor.handle(&press(Key::Left));
        editor.handle(&press(Key::Backspace));
        editor.insert("à è");
        assert_eq!((editor.text().as_str(), editor.cursor()), ("cd città è/€", 10));
    }

    #[test]
    fn line_length_is_bounded() {
        let mut editor = LineEditor::new();
        type_text(&mut editor, &"x".repeat(MAX_LINE));
        assert_eq!(editor.handle(&press(Key::Character('y'))), Edit::Nothing);
        assert_eq!(editor.text().len(), MAX_LINE);
    }
}
