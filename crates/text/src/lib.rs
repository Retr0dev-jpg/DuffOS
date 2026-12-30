//! Editing text: the document behind Notepad and behind every text field.
//!
//! A [`Document`] holds lines of text, the caret (the place where typing
//! goes) and the selection, and can take back and repeat what was done to
//! it. It knows nothing about pixels, files or the clipboard: whoever shows
//! it asks for the lines and the caret, and hands it the text to insert.
//!
//! Places in the text are counted in lines and characters. Where something
//! is on the screen also depends on the tabs before it; [`Document::cell`]
//! and [`Document::column_at_cell`] translate between the two. A letter and
//! the accent behind it are two characters and one sign ([`signs()`]): they
//! take one cell, and nothing here ever stops between them.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod signs;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use signs::belongs_to_the_one_before;
pub use signs::{Signs, apart, joined, sign_at, signs, width};

/// Distance between tab stops, in character cells.
pub const TAB_WIDTH: usize = 4;
/// Steps that can be taken back at most; older ones are forgotten.
pub const MAX_UNDO: usize = 1000;
/// The most characters a document takes. Whatever would make it longer is
/// refused, so that a document cannot use up the memory.
pub const MAX_CHARS: usize = 4 << 20;

/// A place in a document: between two characters, or at an end of a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    /// Number of the line, counted from 0.
    pub line: usize,
    /// Number of characters of the line that are in front of the place.
    pub column: usize,
}

impl Position {
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// What ends the lines of a document when it is written to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    /// A line feed, as on Unix.
    Lf,
    /// A carriage return and a line feed, as on DOS and Windows.
    CrLf,
}

/// Something that was done to the text, kept so that it can be taken back.
struct Change {
    /// Where text was taken out and put in.
    at: Position,
    removed: Vec<char>,
    inserted: Vec<char>,
    /// The caret and the other end of the selection before the change.
    caret_before: Position,
    anchor_before: Option<Position>,
    /// The numbers of the state of the text before and after the change.
    revision_before: u64,
    revision_after: u64,
    /// Whether typing that follows directly may be added to this change.
    open: bool,
}

/// A text that is being edited.
pub struct Document {
    /// The lines, without their ends. Never empty.
    lines: Vec<Vec<char>>,
    caret: Position,
    /// The other end of the selection, if there is one. The selection
    /// reaches from here to the caret.
    anchor: Option<Position>,
    /// The cell the caret tries to stay in while it moves up and down.
    wanted_cell: Option<usize>,
    /// Whether the document is a single line, as in a text field.
    single_line: bool,
    line_ending: LineEnding,
    /// Number of characters in all lines, line ends counted as one each.
    chars: usize,
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// A number for the current state of the text. Every change gives the
    /// text a state with a number of its own; taking the change back
    /// returns to the number before.
    revision: u64,
    next_revision: u64,
    saved_revision: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether the character at that place of a line is a part of a word.
fn is_word(line: &[char], at: usize) -> bool {
    line[at].is_alphanumeric() || line[at] == '_' || belongs_to_the_one_before(line, at)
}

impl Document {
    /// An empty document.
    pub fn new() -> Self {
        Self {
            lines: alloc::vec![Vec::new()],
            caret: Position::default(),
            anchor: None,
            wanted_cell: None,
            single_line: false,
            line_ending: LineEnding::Lf,
            chars: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            next_revision: 1,
            saved_revision: 0,
        }
    }

    /// An empty document that only ever has one line: line breaks in what
    /// is inserted become blanks.
    pub fn single_line() -> Self {
        Self {
            single_line: true,
            ..Self::new()
        }
    }

    /// A document with the given text, the caret at its start. Lines may
    /// end with a line feed or with a carriage return and a line feed; the
    /// first line end decides which of the two [`Self::text`] writes.
    /// Returns `None` if the text is longer than [`MAX_CHARS`].
    pub fn from_text(text: &str) -> Option<Self> {
        let mut document = Self::new();
        if text.contains("\r\n") && text.find('\n') == text.find("\r\n").map(|index| index + 1) {
            document.line_ending = LineEnding::CrLf;
        }
        let chars: Vec<char> = text.chars().filter(|&ch| ch != '\r').collect();
        if chars.len() > MAX_CHARS {
            return None;
        }
        document.chars = chars.len();
        document.lines = chars.split(|&ch| ch == '\n').map(<[char]>::to_vec).collect();
        Some(document)
    }

    // --- Reading ------------------------------------------------------------

    /// Number of lines; at least one.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The characters of a line; none if there is no such line.
    pub fn line(&self, line: usize) -> &[char] {
        self.lines.get(line).map_or(&[], Vec::as_slice)
    }

    /// Number of characters in the document, line ends counted as one each.
    pub fn len(&self) -> usize {
        self.chars
    }

    pub fn is_empty(&self) -> bool {
        self.chars == 0
    }

    /// The whole text, with the line ends the document was read with.
    pub fn text(&self) -> String {
        let end = match self.line_ending {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        };
        let mut text = String::with_capacity(self.chars + self.lines.len());
        for (index, line) in self.lines.iter().enumerate() {
            if index > 0 {
                text.push_str(end);
            }
            text.extend(line.iter());
        }
        text
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Where the caret is.
    pub fn caret(&self) -> Position {
        self.caret
    }

    /// The start and the end of the selection, if anything is selected.
    pub fn selection(&self) -> Option<(Position, Position)> {
        let anchor = self.anchor?;
        (anchor != self.caret).then_some((anchor.min(self.caret), anchor.max(self.caret)))
    }

    /// The selected text, lines separated by line feeds.
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        Some(self.range(start, end).into_iter().collect())
    }

    /// Whether the text differs from what it was when [`Self::mark_saved`]
    /// was last called (or from the start).
    pub fn is_modified(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Takes note that the text as it is now has been saved.
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
        // Typing after saving starts a step of its own.
        self.close_step();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The nearest place that exists in the document, and is not in the
    /// middle of a sign.
    pub fn clamp(&self, place: Position) -> Position {
        let line = place.line.min(self.lines.len() - 1);
        let column = place.column.min(self.lines[line].len());
        Position::new(line, column - usize::from(belongs_to_the_one_before(&self.lines[line], column)))
    }

    /// The cell of a line that the place in front of character `column`
    /// is shown in: the same number, plus the room that tabs take.
    pub fn cell(&self, line: usize, column: usize) -> usize {
        let line = self.line(line);
        let mut cell = 0;
        for (at, &ch) in line.iter().enumerate().take(column) {
            if !belongs_to_the_one_before(line, at) {
                cell = if ch == '\t' { (cell / TAB_WIDTH + 1) * TAB_WIDTH } else { cell + 1 };
            }
        }
        cell
    }

    /// How many signs of its line are in front of a place. A letter and the accent behind it
    /// are one.
    pub fn signs_before(&self, at: Position) -> usize {
        let line = self.line(at.line);
        (0..at.column.min(line.len())).filter(|&column| !belongs_to_the_one_before(line, column)).count()
    }

    /// The place in a line that is nearest to a cell: the opposite of
    /// [`Self::cell`].
    pub fn column_at_cell(&self, line: usize, cell: usize) -> usize {
        let line = self.line(line);
        let mut at = 0;
        for (column, &ch) in line.iter().enumerate() {
            if belongs_to_the_one_before(line, column) {
                continue;
            }
            let next = if ch == '\t' { (at / TAB_WIDTH + 1) * TAB_WIDTH } else { at + 1 };
            // Nearer to the front of the character than to its end.
            if cell * 2 < at + next {
                return column;
            }
            at = next;
        }
        line.len()
    }

    /// Number of cells the longest line takes.
    pub fn widest_line(&self) -> usize {
        (0..self.lines.len()).map(|line| self.cell(line, self.lines[line].len())).max().unwrap_or(0)
    }

    // --- The text between two places ------------------------------------------

    /// The text from `start` to `end`, lines separated by line feeds.
    fn range(&self, start: Position, end: Position) -> Vec<char> {
        let mut text = Vec::new();
        for line in start.line..=end.line {
            let chars = &self.lines[line];
            let from = if line == start.line { start.column } else { 0 };
            let to = if line == end.line { end.column } else { chars.len() };
            text.extend_from_slice(&chars[from..to]);
            if line != end.line {
                text.push('\n');
            }
        }
        text
    }

    /// Where text ends that is inserted at `at`.
    fn end_of(at: Position, text: &[char]) -> Position {
        let breaks = text.iter().filter(|&&ch| ch == '\n').count();
        let last = text.rsplit(|&ch| ch == '\n').next().map_or(0, <[char]>::len);
        if breaks == 0 {
            Position::new(at.line, at.column + last)
        } else {
            Position::new(at.line + breaks, last)
        }
    }

    /// Behind text that ends at `end`. If an accent follows that goes onto the
    /// last letter of it, that is behind the accent.
    fn behind(&self, end: Position) -> Position {
        Position::new(end.line, end.column + usize::from(belongs_to_the_one_before(&self.lines[end.line], end.column)))
    }

    /// Takes the text from `start` to `end` out of the lines.
    fn take_out(&mut self, start: Position, end: Position) {
        if start.line == end.line {
            self.lines[start.line].drain(start.column..end.column);
        } else {
            let tail = self.lines[end.line].split_off(end.column);
            self.lines[start.line].truncate(start.column);
            self.lines[start.line].extend(tail);
            self.lines.drain(start.line + 1..=end.line);
        }
    }

    /// Puts text into the lines at `at`.
    fn put_in(&mut self, at: Position, text: &[char]) {
        let mut parts = text.split(|&ch| ch == '\n');
        let first = parts.next().unwrap_or(&[]);
        let rest: Vec<&[char]> = parts.collect();
        if rest.is_empty() {
            self.lines[at.line].splice(at.column..at.column, first.iter().copied());
            return;
        }
        let tail = self.lines[at.line].split_off(at.column);
        self.lines[at.line].extend_from_slice(first);
        let mut new_lines: Vec<Vec<char>> = rest.iter().map(|part| part.to_vec()).collect();
        if let Some(last) = new_lines.last_mut() {
            last.extend(tail);
        }
        self.lines.splice(at.line + 1..at.line + 1, new_lines);
    }

    /// Replaces the text from `start` to `end` with `text`, and remembers
    /// it as a step that can be taken back. The caret ends up behind the
    /// new text. Returns `false`, and changes nothing, if the document
    /// would become too long.
    fn replace(&mut self, start: Position, end: Position, text: &[char], open: bool) -> bool {
        let removed = self.range(start, end);
        if removed.is_empty() && text.is_empty() {
            return true;
        }
        if self.chars - removed.len() + text.len() > MAX_CHARS {
            return false;
        }
        let (caret_before, anchor_before) = (self.caret, self.anchor);
        self.take_out(start, end);
        self.put_in(start, text);
        self.chars = self.chars - removed.len() + text.len();
        self.caret = self.behind(Self::end_of(start, text));
        self.anchor = None;
        self.wanted_cell = None;
        self.redo.clear();

        // Typing one character after the other is one step.
        let joins = open
            && removed.is_empty()
            && self.undo.last().is_some_and(|last| {
                last.open && last.removed.is_empty() && Self::end_of(last.at, &last.inserted) == start
            });
        let revision = self.next_revision;
        self.next_revision += 1;
        if joins {
            if let Some(last) = self.undo.last_mut() {
                last.inserted.extend_from_slice(text);
                last.revision_after = revision;
            }
        } else {
            self.undo.push(Change {
                at: start,
                removed,
                inserted: text.to_vec(),
                caret_before,
                anchor_before,
                revision_before: self.revision,
                revision_after: revision,
                open,
            });
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.revision = revision;
        true
    }

    /// Ends the step that typing adds to: what is typed next can be taken
    /// back on its own.
    fn close_step(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.open = false;
        }
    }

    // --- Editing ------------------------------------------------------------

    /// Puts text where the caret is, in place of the selection if there is
    /// one. Carriage returns are left out; in a single-line document line
    /// feeds become blanks. Returns `false` if the document would become
    /// too long: nothing changes then.
    pub fn insert(&mut self, text: &str) -> bool {
        let chars: Vec<char> = text
            .chars()
            .filter(|&ch| ch != '\r')
            .map(|ch| if self.single_line && ch == '\n' { ' ' } else { ch })
            .collect();
        let (start, end) = self.selection().unwrap_or((self.caret, self.caret));
        // Characters that are typed one after the other are one step, up to
        // and including the blank behind a word. Everything else (a line
        // break, pasted text, typing over a selection) is a step of its own.
        let typed = chars.len() == 1 && start == end && chars[0] != '\n';
        if !typed {
            self.close_step();
        }
        let done = self.replace(start, end, &chars, typed);
        if !typed || chars[0].is_whitespace() {
            self.close_step();
        }
        done
    }

    /// Removes the selection. Returns whether there was one.
    pub fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        self.close_step();
        self.replace(start, end, &[], false)
    }

    /// The Backspace key: removes the selection, or the sign in front of the
    /// caret. Returns whether anything was removed.
    pub fn backspace(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        let end = self.caret;
        let start = self.before(end);
        self.close_step();
        start != end && self.replace(start, end, &[], false)
    }

    /// The Delete key: removes the selection, or the sign behind the caret.
    /// Returns whether anything was removed.
    pub fn delete(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        let start = self.caret;
        let end = self.after(start);
        self.close_step();
        start != end && self.replace(start, end, &[], false)
    }

    /// Removes the selection and returns the text it held.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.selected_text()?;
        self.delete_selection();
        Some(text)
    }

    fn apply(&mut self, at: Position, out: &[char], into: &[char]) {
        let end = Self::end_of(at, out);
        self.take_out(at, end);
        self.put_in(at, into);
        self.chars = self.chars - out.len() + into.len();
        self.wanted_cell = None;
    }

    /// Takes the last step back. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        let Some(mut change) = self.undo.pop() else {
            return false;
        };
        change.open = false;
        self.apply(change.at, &change.inserted, &change.removed);
        self.caret = change.caret_before;
        self.anchor = change.anchor_before;
        self.revision = change.revision_before;
        self.redo.push(change);
        true
    }

    /// Does the step again that was last taken back. Returns whether there
    /// was one.
    pub fn redo(&mut self) -> bool {
        let Some(change) = self.redo.pop() else {
            return false;
        };
        self.apply(change.at, &change.removed, &change.inserted);
        self.caret = self.behind(Self::end_of(change.at, &change.inserted));
        self.anchor = None;
        self.revision = change.revision_after;
        self.undo.push(change);
        true
    }

    // --- Moving the caret -------------------------------------------------------

    /// The place one sign in front of `place`.
    fn before(&self, place: Position) -> Position {
        if place.column > 0 {
            self.clamp(Position::new(place.line, place.column - 1))
        } else if place.line > 0 {
            Position::new(place.line - 1, self.lines[place.line - 1].len())
        } else {
            place
        }
    }

    /// The place one sign behind `place`.
    fn after(&self, place: Position) -> Position {
        let line = &self.lines[place.line];
        if place.column < line.len() {
            Position::new(place.line, sign_at(line, place.column).1)
        } else if place.line + 1 < self.lines.len() {
            Position::new(place.line + 1, 0)
        } else {
            place
        }
    }

    /// Puts the caret somewhere. With `extend` the selection reaches from
    /// where it began to the new place; without, nothing is selected.
    pub fn move_to(&mut self, place: Position, extend: bool) {
        let place = self.clamp(place);
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = place;
        self.wanted_cell = None;
        self.close_step();
    }

    pub fn move_left(&mut self, extend: bool) {
        // Without Shift, a selection collapses to its start.
        let target = match self.selection() {
            Some((start, _)) if !extend => start,
            _ => self.before(self.caret),
        };
        self.move_to(target, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        let target = match self.selection() {
            Some((_, end)) if !extend => end,
            _ => self.after(self.caret),
        };
        self.move_to(target, extend);
    }

    /// Moves the caret up (negative) or down by lines. It stays in the cell
    /// it started from as far as the lines are long enough.
    pub fn move_lines(&mut self, lines: isize, extend: bool) {
        let cell = self.wanted_cell.unwrap_or_else(|| self.cell(self.caret.line, self.caret.column));
        let line = self.caret.line.saturating_add_signed(lines).min(self.lines.len() - 1);
        let target = if line == self.caret.line && lines < 0 {
            Position::new(0, 0)
        } else if line == self.caret.line && lines > 0 {
            Position::new(line, self.lines[line].len())
        } else {
            Position::new(line, self.column_at_cell(line, cell))
        };
        self.move_to(target, extend);
        self.wanted_cell = Some(cell);
    }

    /// The Home key: to the start of the line.
    pub fn move_home(&mut self, extend: bool) {
        self.move_to(Position::new(self.caret.line, 0), extend);
    }

    /// The End key: to the end of the line.
    pub fn move_end(&mut self, extend: bool) {
        self.move_to(Position::new(self.caret.line, self.lines[self.caret.line].len()), extend);
    }

    pub fn move_to_start(&mut self, extend: bool) {
        self.move_to(Position::new(0, 0), extend);
    }

    pub fn move_to_end(&mut self, extend: bool) {
        let last = self.lines.len() - 1;
        self.move_to(Position::new(last, self.lines[last].len()), extend);
    }

    /// The start of the word in front of a place.
    fn word_start(&self, mut place: Position) -> Position {
        // Over what is between words, then over the word.
        loop {
            let previous = self.before(place);
            if previous == place || (place.column > 0 && is_word(&self.lines[place.line], place.column - 1)) {
                break;
            }
            place = previous;
        }
        while place.column > 0 && is_word(&self.lines[place.line], place.column - 1) {
            place.column -= 1;
        }
        place
    }

    /// The end of the word behind a place.
    fn word_end(&self, mut place: Position) -> Position {
        loop {
            let line = &self.lines[place.line];
            if place.column < line.len() && is_word(line, place.column) {
                break;
            }
            let next = self.after(place);
            if next == place {
                return place;
            }
            place = next;
        }
        while place.column < self.lines[place.line].len() && is_word(&self.lines[place.line], place.column) {
            place.column += 1;
        }
        place
    }

    /// Ctrl+Left: to the start of the word.
    pub fn move_word_left(&mut self, extend: bool) {
        self.move_to(self.word_start(self.caret), extend);
    }

    /// Ctrl+Right: to the end of the word.
    pub fn move_word_right(&mut self, extend: bool) {
        self.move_to(self.word_end(self.caret), extend);
    }

    pub fn select_all(&mut self) {
        self.move_to_start(false);
        self.move_to_end(true);
    }

    /// Selects the word at a place: the letters and digits around it, or
    /// else the one character behind it.
    pub fn select_word(&mut self, place: Position) {
        let place = self.clamp(place);
        let line = &self.lines[place.line];
        let (mut start, mut end) = (place.column, place.column);
        while start > 0 && is_word(line, start - 1) {
            start -= 1;
        }
        while end < line.len() && is_word(line, end) {
            end += 1;
        }
        if start == end && end < line.len() {
            end += 1;
        }
        self.move_to(Position::new(place.line, start), false);
        self.move_to(Position::new(place.line, end), true);
    }

    /// Selects a whole line, with its end if it has one.
    pub fn select_line(&mut self, line: usize) {
        let line = line.min(self.lines.len() - 1);
        self.move_to(Position::new(line, 0), false);
        if line + 1 < self.lines.len() {
            self.move_to(Position::new(line + 1, 0), true);
        } else {
            self.move_to(Position::new(line, self.lines[line].len()), true);
        }
    }

    /// Drops the selection and leaves the caret where it is.
    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    // --- Finding ------------------------------------------------------------

    /// Where these signs are in a line at or after `from`, if they are.
    /// Letters match without regard to case.
    fn find_in_line(&self, line: usize, needle: &[char], from: usize) -> Option<Range<usize>> {
        let line = &self.lines[line];
        let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
        (from..line.len()).filter(|&start| !belongs_to_the_one_before(line, start)).find_map(|start| {
            let mut at = start;
            for &wanted in needle {
                let (sign, next) = if at < line.len() { sign_at(line, at) } else { return None };
                if !same(sign, wanted) {
                    return None;
                }
                at = next;
            }
            Some(start..at)
        })
    }

    /// Looks for `needle` (which holds no line breaks) from the caret on,
    /// forwards or backwards, going around the ends of the document, and
    /// selects what it finds. How an accent is written makes no difference.
    /// Returns whether it found anything.
    pub fn find(&mut self, needle: &str, forward: bool) -> bool {
        let needle: Vec<char> = signs(needle).collect();
        if needle.is_empty() {
            return false;
        }
        let count = self.lines.len();
        let (selection_start, selection_end) = self.selection().unwrap_or((self.caret, self.caret));
        // All the places where the text is, in the order of the search
        // from the caret: every line once, the caret's own line twice (the
        // part behind the caret first, the part in front of it last).
        let found = if forward {
            (0..=count).find_map(|step| {
                let line = (selection_end.line + step) % count;
                let from = if step == 0 { selection_end.column } else { 0 };
                let found = self.find_in_line(line, &needle, from)?;
                (step < count || found.start < selection_end.column).then_some((line, found))
            })
        } else {
            // The last place in a line where the text is and ends at
            // `limit` or in front of it.
            let last_in_line = |line: usize, limit: usize| -> Option<Range<usize>> {
                let mut last = None;
                let mut from = 0;
                while let Some(found) = self.find_in_line(line, &needle, from) {
                    if found.end > limit {
                        break;
                    }
                    from = found.start + 1;
                    last = Some(found);
                }
                last
            };
            (0..=count).find_map(|step| {
                let line = (selection_start.line + count - step % count) % count;
                let limit = if step == 0 { selection_start.column } else { usize::MAX };
                last_in_line(line, limit).map(|found| (line, found))
            })
        };
        match found {
            Some((line, found)) => {
                self.move_to(Position::new(line, found.start), false);
                self.move_to(Position::new(line, found.end), true);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests;
