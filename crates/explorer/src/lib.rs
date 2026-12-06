//! The DuffOS file explorer: what it shows and how it reacts.
//!
//! An [`Explorer`] holds the folder that is shown, its entries, which entry
//! is selected and how far the list is scrolled. It reacts to keys and
//! clicks and gets its listings through the [`Source`] trait. It knows
//! nothing about pixels or windows, so all of it is tested on the host; the
//! kernel adds the drawing.
//!
//! The explorer only looks: it browses folders and shows names, types and
//! sizes. It does not open, create, rename or remove anything.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, Metadata, path, sort_entries};
use duffos_kcore::keyboard::{Key, KeyEvent};

/// Where the explorer gets its folder listings from.
pub trait Source {
    /// Lists a folder, given as a normalized absolute path.
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError>;
}

/// The state of a file explorer window.
pub struct Explorer {
    /// The folder that is shown: a normalized absolute path.
    path: String,
    /// Its entries, folders first, each group in alphabetical order.
    entries: Vec<Metadata>,
    /// Why the folder could not be read, if it could not.
    error: Option<FsError>,
    /// Index of the selected entry.
    selected: Option<usize>,
    /// Index of the entry in the first row of the list.
    top: usize,
    /// Number of rows the list has room for.
    rows: usize,
}

impl Explorer {
    /// An explorer whose list has room for `rows` entries. It shows nothing
    /// until [`Self::refresh`] is called for the first time.
    pub fn new(rows: usize) -> Self {
        Self {
            path: String::from(path::ROOT),
            entries: Vec::new(),
            error: None,
            selected: None,
            top: 0,
            rows: rows.max(1),
        }
    }

    /// The folder that is shown.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The entries of the folder, in the order in which they are listed.
    pub fn entries(&self) -> &[Metadata] {
        &self.entries
    }

    /// Why the folder could not be read, if it could not.
    pub fn error(&self) -> Option<FsError> {
        self.error
    }

    /// Index of the selected entry.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Index of the entry shown in the first row of the list.
    pub fn top(&self) -> usize {
        self.top
    }

    /// Number of rows the list has room for.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Whether the folder has a parent to go up to.
    pub fn can_go_up(&self) -> bool {
        self.path != path::ROOT
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.name == name)
    }

    /// The largest value `top` can have: the list never scrolls further
    /// than its last entry.
    fn max_top(&self) -> usize {
        self.entries.len().saturating_sub(self.rows)
    }

    /// Shows a folder that was read successfully, with its first entry
    /// selected.
    fn show(&mut self, folder: String, mut entries: Vec<Metadata>) {
        sort_entries(&mut entries);
        self.path = folder;
        self.selected = if entries.is_empty() { None } else { Some(0) };
        self.entries = entries;
        self.error = None;
        self.top = 0;
    }

    /// Shows that a folder could not be read.
    fn fail(&mut self, folder: String, error: FsError) {
        self.path = folder;
        self.entries.clear();
        self.error = Some(error);
        self.selected = None;
        self.top = 0;
    }

    /// Reads `folder` and shows it. If it does not exist (any more), the
    /// closest folder above it that does is shown instead.
    fn load(&mut self, mut folder: String, source: &mut dyn Source) {
        loop {
            match source.list(&folder) {
                Ok(entries) => return self.show(folder, entries),
                Err(FsError::NotFound | FsError::NotAFolder) if folder != path::ROOT => {
                    folder = String::from(path::parent(&folder));
                }
                Err(error) => return self.fail(folder, error),
            }
        }
    }

    /// Reads the shown folder again, because its contents may have changed.
    /// The selection stays on the entry it was on and the list stays
    /// scrolled as it was, as far as the new contents allow.
    pub fn refresh(&mut self, source: &mut dyn Source) {
        let folder = self.path.clone();
        let selected_name = self.selected.and_then(|index| self.entries.get(index)).map(|entry| entry.name.clone());
        let (selected, top) = (self.selected, self.top);
        let had_entries = !self.entries.is_empty();
        self.load(folder.clone(), source);
        // A folder that is new to the view, or that had nothing in it to
        // select, starts out like a freshly opened one.
        if self.path != folder || self.entries.is_empty() || !had_entries {
            return;
        }
        let last = self.entries.len() - 1;
        self.selected = match selected_name.and_then(|name| self.index_of(&name)) {
            Some(index) => Some(index),
            // The entry is gone: the selection stays where it was in the list.
            None => selected.map(|index| index.min(last)),
        };
        self.top = top.min(self.max_top());
    }

    /// Opens entry number `index` if it is a folder. Returns whether
    /// anything changed.
    pub fn open(&mut self, index: usize, source: &mut dyn Source) -> bool {
        let Some(entry) = self.entries.get(index) else {
            return false;
        };
        if !entry.is_dir {
            return false;
        }
        let target = path::join(&self.path, &entry.name);
        match source.list(&target) {
            Ok(entries) => self.show(target, entries),
            // The folder was removed after it was listed: show what is
            // there now.
            Err(FsError::NotFound | FsError::NotAFolder) => self.refresh(source),
            Err(error) => self.fail(target, error),
        }
        true
    }

    /// Opens the selected entry if it is a folder. Returns whether anything
    /// changed.
    pub fn open_selected(&mut self, source: &mut dyn Source) -> bool {
        match self.selected {
            Some(index) => self.open(index, source),
            None => false,
        }
    }

    /// Goes to the parent folder and selects the folder that was shown
    /// before. Returns whether anything changed.
    pub fn go_up(&mut self, source: &mut dyn Source) -> bool {
        if !self.can_go_up() {
            return false;
        }
        let came_from = path::file_name(&self.path).map(String::from);
        let parent = String::from(path::parent(&self.path));
        self.load(parent.clone(), source);
        if self.path == parent
            && let Some(index) = came_from.and_then(|name| self.index_of(&name)) {
                self.select(index);
            }
        true
    }

    /// Selects entry number `index` (or the last one, if there are fewer)
    /// and scrolls the list so that it is in view.
    pub fn select(&mut self, index: usize) {
        let Some(last) = self.entries.len().checked_sub(1) else {
            self.selected = None;
            return;
        };
        let index = index.min(last);
        self.selected = Some(index);
        if index < self.top {
            self.top = index;
        } else if index >= self.top + self.rows {
            self.top = index + 1 - self.rows;
        }
    }

    /// Moves the selection by `delta` entries, stopping at the ends of the
    /// list. Without a selection, moving down selects the first entry and
    /// moving up the last one.
    pub fn move_selection(&mut self, delta: isize) {
        let target = match self.selected {
            Some(index) => index.saturating_add_signed(delta),
            None if delta < 0 => usize::MAX,
            None => 0,
        };
        self.select(target);
    }

    /// Scrolls the list by `rows` (positive: towards its end) without
    /// touching the selection.
    pub fn scroll(&mut self, rows: isize) {
        self.top = self.top.saturating_add_signed(rows).min(self.max_top());
    }

    /// Reacts to a click on row number `row` of the list (zero is the first
    /// row that is visible). A click selects the entry in that row, a
    /// double click on a folder opens it and a click below the last entry
    /// removes the selection. Returns whether anything changed.
    pub fn click_row(&mut self, row: usize, double: bool, source: &mut dyn Source) -> bool {
        let index = self.top.saturating_add(row);
        if row >= self.rows || index >= self.entries.len() {
            return self.selected.take().is_some();
        }
        // The first press of a double click has selected the entry. If the
        // list changed in between, the second press counts as a new click.
        if double && self.selected == Some(index) && self.open(index, source) {
            return true;
        }
        let changed = self.selected != Some(index);
        self.select(index);
        changed
    }

    /// Reacts to a key press. Returns whether anything changed.
    pub fn handle_key(&mut self, event: &KeyEvent, source: &mut dyn Source) -> bool {
        if !event.pressed || event.modifiers.ctrl || event.modifiers.alt {
            return false;
        }
        // One row stays in view when moving by a page.
        let page = (self.rows - 1).max(1) as isize;
        let before = (self.selected, self.top);
        match event.key {
            Key::Up => self.move_selection(-1),
            Key::Down => self.move_selection(1),
            Key::PageUp => self.move_selection(-page),
            Key::PageDown => self.move_selection(page),
            Key::Home => self.select(0),
            Key::End => self.select(usize::MAX),
            Key::Enter => return self.open_selected(source),
            Key::Backspace => return self.go_up(source),
            _ => return false,
        }
        before != (self.selected, self.top)
    }

    /// One line that sums up what is shown.
    pub fn status(&self) -> String {
        if let Some(error) = self.error {
            return format!("This folder cannot be shown: {error}");
        }
        if self.entries.is_empty() {
            return String::from("This folder is empty");
        }
        let folders = self.entries.iter().filter(|entry| entry.is_dir).count();
        let files = self.entries.len() - folders;
        let mut text = format!(
            "{folders} {}, {files} {}",
            if folders == 1 { "folder" } else { "folders" },
            if files == 1 { "file" } else { "files" }
        );
        if self.entries.len() > self.rows {
            let last = (self.top + self.rows).min(self.entries.len());
            text.push_str(&format!(" (showing {} to {last})", self.top + 1));
        }
        text
    }
}

/// A size in bytes, written with a comma between groups of three digits.
pub fn format_size(bytes: u64) -> String {
    let digits = format!("{bytes}");
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// What stands for the part of a text that had to be left out.
const DOTS: &str = "...";

/// `text` shortened to at most `width` characters by cutting off its end.
/// Three dots stand for what was cut off. For names.
pub fn fit(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return String::from(text);
    }
    if width <= DOTS.len() {
        return text.chars().take(width).collect();
    }
    let mut shortened: String = text.chars().take(width - DOTS.len()).collect();
    shortened.push_str(DOTS);
    shortened
}

/// `text` shortened to at most `width` characters by cutting off its
/// beginning. Three dots stand for what was cut off. For paths, whose end
/// says more than their beginning.
pub fn fit_end(text: &str, width: usize) -> String {
    let length = text.chars().count();
    if length <= width {
        return String::from(text);
    }
    if width <= DOTS.len() {
        return text.chars().skip(length - width).collect();
    }
    let mut shortened = String::from(DOTS);
    shortened.extend(text.chars().skip(length - (width - DOTS.len())));
    shortened
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use duffos_kcore::keyboard::Modifiers;

    use super::*;

    /// Folders in memory. A folder exists if it has a listing.
    #[derive(Default)]
    struct Tree {
        folders: BTreeMap<String, Vec<Metadata>>,
        /// An error that every listing fails with.
        broken: Option<FsError>,
        listings: usize,
    }

    impl Tree {
        fn add_folder(&mut self, folder: &str) {
            self.folders.entry(folder.to_string()).or_default();
            if folder != "/" {
                let parent = path::parent(folder).to_string();
                self.add_folder(&parent);
                self.add_entry(&parent, path::file_name(folder).unwrap(), true, 0);
            }
        }

        fn add_entry(&mut self, folder: &str, name: &str, is_dir: bool, size: u64) {
            let entries = self.folders.entry(folder.to_string()).or_default();
            if entries.iter().all(|entry| entry.name != name) {
                entries.push(Metadata {
                    name: name.to_string(),
                    is_dir,
                    size,
                    modified: None,
                });
            }
        }

        fn add_file(&mut self, folder: &str, name: &str, size: u64) {
            self.add_folder(folder);
            self.add_entry(folder, name, false, size);
        }

        /// Removes a file, or a folder with everything in it.
        fn remove(&mut self, target: &str) {
            let inside = format!("{target}/");
            self.folders.retain(|folder, _| folder != target && !folder.starts_with(&inside));
            let name = path::file_name(target).unwrap().to_string();
            if let Some(entries) = self.folders.get_mut(path::parent(target)) {
                entries.retain(|entry| entry.name != name);
            }
        }
    }

    impl Source for Tree {
        fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
            self.listings += 1;
            if let Some(error) = self.broken {
                return Err(error);
            }
            self.folders.get(path).cloned().ok_or(FsError::NotFound)
        }
    }

    /// The volume the tests browse:
    ///
    /// ```text
    /// /docs/shell.txt, /docs/explorer.txt
    /// /samples/nested/deeper/deepest.txt, /samples/hello.txt, /samples/numbers.txt
    /// /tmp
    /// /readme.txt, /Zebra.txt, /apple.txt
    /// ```
    fn sample_tree() -> Tree {
        let mut tree = Tree::default();
        tree.add_file("/docs", "shell.txt", 1200);
        tree.add_file("/docs", "explorer.txt", 800);
        tree.add_file("/samples/nested/deeper", "deepest.txt", 28);
        tree.add_file("/samples", "hello.txt", 19);
        tree.add_file("/samples", "numbers.txt", 55_000);
        tree.add_folder("/tmp");
        tree.add_file("/", "readme.txt", 573);
        tree.add_file("/", "Zebra.txt", 1);
        tree.add_file("/", "apple.txt", 2);
        tree
    }

    fn opened(rows: usize, tree: &mut Tree) -> Explorer {
        let mut explorer = Explorer::new(rows);
        explorer.refresh(tree);
        explorer
    }

    fn names(explorer: &Explorer) -> Vec<&str> {
        explorer.entries().iter().map(|entry| entry.name.as_str()).collect()
    }

    fn selected_name(explorer: &Explorer) -> Option<&str> {
        explorer.selected().map(|index| explorer.entries()[index].name.as_str())
    }

    fn press(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            pressed: true,
            modifiers: Modifiers::default(),
            character: None,
        }
    }

    /// A folder with the files `file00.txt` to `file<count - 1>.txt`.
    fn long_folder(count: usize) -> Tree {
        let mut tree = Tree::default();
        for number in 0..count {
            tree.add_file("/", &format!("file{number:02}.txt"), number as u64);
        }
        tree
    }

    #[test]
    fn the_root_is_listed_folders_first() {
        let mut tree = sample_tree();
        let explorer = opened(10, &mut tree);
        assert_eq!(explorer.path(), "/");
        assert_eq!(names(&explorer), ["docs", "samples", "tmp", "apple.txt", "readme.txt", "Zebra.txt"]);
        assert_eq!(explorer.selected(), Some(0));
        assert_eq!(explorer.top(), 0);
        assert!(!explorer.can_go_up());
        assert_eq!(explorer.status(), "3 folders, 3 files");
    }

    #[test]
    fn folders_are_opened_and_left_again() {
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        explorer.select(1);
        assert!(explorer.open_selected(&mut tree));
        assert_eq!(explorer.path(), "/samples");
        assert_eq!(names(&explorer), ["nested", "hello.txt", "numbers.txt"]);
        assert_eq!(selected_name(&explorer), Some("nested"));
        assert!(explorer.can_go_up());
        assert_eq!(explorer.status(), "1 folder, 2 files");

        assert!(explorer.open(0, &mut tree));
        assert!(explorer.open(0, &mut tree));
        assert_eq!(explorer.path(), "/samples/nested/deeper");
        assert_eq!(explorer.status(), "0 folders, 1 file");

        // Going up selects the folder that was just left.
        assert!(explorer.go_up(&mut tree));
        assert_eq!(explorer.path(), "/samples/nested");
        assert_eq!(selected_name(&explorer), Some("deeper"));
        assert!(explorer.go_up(&mut tree));
        assert!(explorer.go_up(&mut tree));
        assert_eq!(explorer.path(), "/");
        assert_eq!(selected_name(&explorer), Some("samples"));
        // There is nothing above the root.
        assert!(!explorer.go_up(&mut tree));
        assert_eq!(explorer.path(), "/");
    }

    #[test]
    fn files_are_not_opened() {
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        explorer.select(4);
        assert_eq!(selected_name(&explorer), Some("readme.txt"));
        assert!(!explorer.open_selected(&mut tree));
        assert!(!explorer.handle_key(&press(Key::Enter), &mut tree));
        assert!(!explorer.open(99, &mut tree));
        assert_eq!(explorer.path(), "/");
        assert_eq!(selected_name(&explorer), Some("readme.txt"));
    }

    #[test]
    fn an_empty_folder_has_nothing_to_select() {
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        explorer.select(2);
        assert!(explorer.open_selected(&mut tree));
        assert_eq!(explorer.path(), "/tmp");
        assert!(explorer.entries().is_empty());
        assert_eq!(explorer.selected(), None);
        assert_eq!(explorer.status(), "This folder is empty");
        // Keys and clicks have nothing to act on, and do no harm.
        for key in [Key::Up, Key::Down, Key::PageUp, Key::PageDown, Key::Home, Key::End, Key::Enter] {
            assert!(!explorer.handle_key(&press(key), &mut tree));
        }
        assert!(!explorer.click_row(0, false, &mut tree));
        assert!(!explorer.click_row(3, true, &mut tree));
        explorer.scroll(5);
        explorer.scroll(-5);
        assert_eq!((explorer.selected(), explorer.top()), (None, 0));
        assert!(explorer.handle_key(&press(Key::Backspace), &mut tree));
        assert_eq!(explorer.path(), "/");
        assert_eq!(selected_name(&explorer), Some("tmp"));
    }

    #[test]
    fn keys_move_the_selection_and_the_list_follows() {
        let mut tree = long_folder(25);
        let mut explorer = opened(10, &mut tree);
        assert_eq!(explorer.status(), "0 folders, 25 files (showing 1 to 10)");

        // Up at the first entry changes nothing.
        assert!(!explorer.handle_key(&press(Key::Up), &mut tree));
        assert!(explorer.handle_key(&press(Key::Down), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(1), 0));
        for _ in 0..9 {
            explorer.handle_key(&press(Key::Down), &mut tree);
        }
        // The selection left the ten visible rows: the list scrolled by one.
        assert_eq!((explorer.selected(), explorer.top()), (Some(10), 1));

        // A page is one row less than the list is high.
        assert!(explorer.handle_key(&press(Key::PageDown), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(19), 10));
        assert!(explorer.handle_key(&press(Key::PageDown), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(24), 15));
        assert!(!explorer.handle_key(&press(Key::PageDown), &mut tree));
        assert!(!explorer.handle_key(&press(Key::Down), &mut tree));
        assert_eq!(explorer.status(), "0 folders, 25 files (showing 16 to 25)");

        assert!(explorer.handle_key(&press(Key::PageUp), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(15), 15));
        assert!(explorer.handle_key(&press(Key::Up), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(14), 14));

        assert!(explorer.handle_key(&press(Key::Home), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(0), 0));
        assert!(explorer.handle_key(&press(Key::End), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(24), 15));
    }

    #[test]
    fn keys_with_ctrl_or_alt_and_key_releases_are_ignored() {
        let mut tree = long_folder(5);
        let mut explorer = opened(10, &mut tree);
        let mut event = press(Key::Down);
        event.pressed = false;
        assert!(!explorer.handle_key(&event, &mut tree));
        let mut event = press(Key::Down);
        event.modifiers.ctrl = true;
        assert!(!explorer.handle_key(&event, &mut tree));
        let mut event = press(Key::End);
        event.modifiers.alt = true;
        assert!(!explorer.handle_key(&event, &mut tree));
        assert!(!explorer.handle_key(&press(Key::Character('x')), &mut tree));
        assert_eq!(explorer.selected(), Some(0));
    }

    #[test]
    fn the_wheel_scrolls_without_moving_the_selection() {
        let mut tree = long_folder(25);
        let mut explorer = opened(10, &mut tree);
        explorer.scroll(3);
        assert_eq!((explorer.selected(), explorer.top()), (Some(0), 3));
        explorer.scroll(100);
        assert_eq!(explorer.top(), 15);
        explorer.scroll(-4);
        assert_eq!(explorer.top(), 11);
        explorer.scroll(isize::MIN);
        assert_eq!(explorer.top(), 0);
        explorer.scroll(isize::MAX);
        assert_eq!(explorer.top(), 15);

        // A list that fits into the window does not scroll.
        let mut tree = long_folder(4);
        let mut explorer = opened(10, &mut tree);
        explorer.scroll(3);
        assert_eq!(explorer.top(), 0);
    }

    #[test]
    fn clicks_select_and_double_clicks_open() {
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        assert!(explorer.click_row(4, false, &mut tree));
        assert_eq!(selected_name(&explorer), Some("readme.txt"));
        // The same row again: nothing changes.
        assert!(!explorer.click_row(4, false, &mut tree));
        // A double click on a file does nothing either.
        assert!(!explorer.click_row(4, true, &mut tree));
        assert_eq!(explorer.path(), "/");

        // First press selects, second press opens.
        assert!(explorer.click_row(1, false, &mut tree));
        assert!(explorer.click_row(1, true, &mut tree));
        assert_eq!(explorer.path(), "/samples");

        // A double click whose first press was on another row only selects.
        explorer.select(2);
        assert!(explorer.click_row(0, true, &mut tree));
        assert_eq!(explorer.path(), "/samples");
        assert_eq!(selected_name(&explorer), Some("nested"));

        // Below the last entry: the selection goes away.
        assert!(explorer.click_row(7, false, &mut tree));
        assert_eq!(explorer.selected(), None);
        assert!(!explorer.click_row(7, false, &mut tree));
        assert!(!explorer.click_row(usize::MAX, true, &mut tree));
        // Moving down from no selection starts at the top, moving up at the end.
        explorer.move_selection(1);
        assert_eq!(explorer.selected(), Some(0));
        explorer.click_row(9, false, &mut tree);
        explorer.move_selection(-1);
        assert_eq!(explorer.selected(), Some(2));
    }

    #[test]
    fn clicks_count_from_the_first_visible_row() {
        let mut tree = long_folder(25);
        let mut explorer = opened(10, &mut tree);
        explorer.scroll(7);
        assert!(explorer.click_row(2, false, &mut tree));
        assert_eq!(selected_name(&explorer), Some("file09.txt"));
        assert_eq!(explorer.top(), 7);
        // Rows beyond the height of the list do not exist.
        assert!(explorer.click_row(10, false, &mut tree));
        assert_eq!(explorer.selected(), None);
    }

    #[test]
    fn a_refresh_keeps_the_selection_on_its_entry() {
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        explorer.select(4);
        assert_eq!(selected_name(&explorer), Some("readme.txt"));

        // New entries appear in front of the selected one.
        tree.add_folder("/work");
        tree.add_file("/", "notes.txt", 12);
        explorer.refresh(&mut tree);
        assert_eq!(
            names(&explorer),
            ["docs", "samples", "tmp", "work", "apple.txt", "notes.txt", "readme.txt", "Zebra.txt"]
        );
        assert_eq!(selected_name(&explorer), Some("readme.txt"));

        // The selected entry disappears: the selection stays in its place.
        tree.remove("/readme.txt");
        explorer.refresh(&mut tree);
        assert_eq!(explorer.selected(), Some(6));
        assert_eq!(selected_name(&explorer), Some("Zebra.txt"));
        tree.remove("/Zebra.txt");
        explorer.refresh(&mut tree);
        assert_eq!(selected_name(&explorer), Some("notes.txt"));
    }

    #[test]
    fn a_refresh_keeps_the_scroll_position_within_bounds() {
        let mut tree = long_folder(25);
        let mut explorer = opened(10, &mut tree);
        explorer.select(24);
        assert_eq!(explorer.top(), 15);
        for number in 12..25 {
            tree.remove(&format!("/file{number:02}.txt"));
        }
        explorer.refresh(&mut tree);
        assert_eq!(explorer.entries().len(), 12);
        assert_eq!((explorer.selected(), explorer.top()), (Some(11), 2));
        for number in 0..12 {
            tree.remove(&format!("/file{number:02}.txt"));
        }
        explorer.refresh(&mut tree);
        assert_eq!((explorer.selected(), explorer.top()), (None, 0));
        assert_eq!(explorer.status(), "This folder is empty");
    }

    #[test]
    fn a_folder_that_vanished_is_replaced_by_the_closest_one_left() {
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        explorer.select(1);
        explorer.open_selected(&mut tree);
        explorer.open(0, &mut tree);
        explorer.open(0, &mut tree);
        assert_eq!(explorer.path(), "/samples/nested/deeper");

        // The shell removes the folder that is shown, together with its parent.
        tree.remove("/samples/nested");
        explorer.refresh(&mut tree);
        assert_eq!(explorer.path(), "/samples");
        assert_eq!(names(&explorer), ["hello.txt", "numbers.txt"]);
        assert_eq!(explorer.error(), None);

        // A stale entry: the folder is removed before the list is read again.
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        tree.remove("/docs");
        assert!(explorer.open(0, &mut tree));
        assert_eq!(explorer.path(), "/");
        assert_eq!(names(&explorer), ["samples", "tmp", "apple.txt", "readme.txt", "Zebra.txt"]);

        // Going up from a folder whose parent is gone as well.
        let mut tree = sample_tree();
        let mut explorer = opened(10, &mut tree);
        explorer.select(1);
        explorer.open_selected(&mut tree);
        explorer.open(0, &mut tree);
        explorer.open(0, &mut tree);
        tree.remove("/samples");
        assert!(explorer.go_up(&mut tree));
        assert_eq!(explorer.path(), "/");
        assert_eq!(explorer.selected(), Some(0));
    }

    #[test]
    fn errors_are_shown_instead_of_a_listing() {
        let mut tree = sample_tree();
        tree.broken = Some(FsError::NotMounted);
        let mut explorer = opened(10, &mut tree);
        assert_eq!(explorer.path(), "/");
        assert!(explorer.entries().is_empty());
        assert_eq!(explorer.error(), Some(FsError::NotMounted));
        assert_eq!(explorer.status(), "This folder cannot be shown: no file system is mounted");
        assert!(!explorer.handle_key(&press(Key::Down), &mut tree));
        assert!(!explorer.click_row(0, true, &mut tree));

        // The error goes away once listing works again.
        tree.broken = None;
        explorer.refresh(&mut tree);
        assert_eq!(explorer.error(), None);
        assert_eq!(explorer.entries().len(), 6);

        // An error while opening a folder is shown for that folder; the way
        // back up stays open.
        tree.broken = Some(FsError::Corrupt("bad cluster chain"));
        assert!(explorer.open(0, &mut tree));
        assert_eq!(explorer.path(), "/docs");
        assert_eq!(
            explorer.status(),
            "This folder cannot be shown: file system is damaged (bad cluster chain)"
        );
        tree.broken = None;
        assert!(explorer.go_up(&mut tree));
        assert_eq!(explorer.path(), "/");
        assert_eq!(selected_name(&explorer), Some("docs"));
    }

    #[test]
    fn the_root_missing_is_an_error_not_an_endless_search() {
        let mut tree = Tree::default();
        let explorer = opened(10, &mut tree);
        assert_eq!(explorer.error(), Some(FsError::NotFound));
        assert_eq!(tree.listings, 1);
    }

    #[test]
    fn a_list_of_one_row_still_works() {
        let mut tree = long_folder(3);
        // Zero rows are treated as one.
        let mut explorer = opened(0, &mut tree);
        assert_eq!(explorer.rows(), 1);
        assert!(explorer.handle_key(&press(Key::PageDown), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(1), 1));
        assert!(explorer.handle_key(&press(Key::End), &mut tree));
        assert_eq!((explorer.selected(), explorer.top()), (Some(2), 2));
        assert_eq!(explorer.status(), "0 folders, 3 files (showing 3 to 3)");
    }

    #[test]
    fn sizes_are_grouped_by_thousands() {
        assert_eq!(format_size(0), "0");
        assert_eq!(format_size(7), "7");
        assert_eq!(format_size(999), "999");
        assert_eq!(format_size(1000), "1,000");
        assert_eq!(format_size(55_000), "55,000");
        assert_eq!(format_size(123_456), "123,456");
        assert_eq!(format_size(1_234_567), "1,234,567");
        assert_eq!(format_size(4_294_967_295), "4,294,967,295");
        assert_eq!(format_size(u64::MAX), "18,446,744,073,709,551,615");
    }

    #[test]
    fn long_text_is_cut_with_dots() {
        assert_eq!(fit("readme.txt", 20), "readme.txt");
        assert_eq!(fit("readme.txt", 10), "readme.txt");
        assert_eq!(fit("readme.txt", 9), "readme...");
        assert_eq!(fit("readme.txt", 4), "r...");
        assert_eq!(fit("readme.txt", 3), "rea");
        assert_eq!(fit("readme.txt", 1), "r");
        assert_eq!(fit("readme.txt", 0), "");
        assert_eq!(fit("", 5), "");
        // Counted in characters, not in bytes.
        assert_eq!(fit("caf\u{e9} menu", 6), "caf...");
        assert_eq!(fit("\u{e9}\u{e9}\u{e9}\u{e9}", 4), "\u{e9}\u{e9}\u{e9}\u{e9}");
    }

    #[test]
    fn long_paths_keep_their_end() {
        assert_eq!(fit_end("/samples/nested", 15), "/samples/nested");
        assert_eq!(fit_end("/samples/nested", 14), "...ples/nested");
        assert_eq!(fit_end("/samples/nested", 9), "...nested");
        assert_eq!(fit_end("/samples/nested", 4), "...d");
        assert_eq!(fit_end("/samples/nested", 3), "ted");
        assert_eq!(fit_end("/samples/nested", 0), "");
        assert_eq!(fit_end("/", 40), "/");
        assert_eq!(fit_end("/caf\u{e9}/men\u{fc}", 8), ".../men\u{fc}");
    }
}
