//! The DuffOS file explorer: what it shows and what it does with files.
//!
//! * [`Explorer`] holds the folder that is shown: its entries in the order
//!   the user asked for, the ones that match the search, which one is
//!   selected, how far the list is scrolled, and the way back.
//! * [`words`] says sizes and dates the way people do.
//! * [`names`] finds names for new things and checks the ones that are typed.
//! * [`ops`] copies, moves and removes files and whole folders.
//!
//! Nothing here knows about pixels or windows, and the disk is reached
//! through the [`Files`] trait, so all of it is tested on the host; the
//! kernel adds the drawing.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod names;
pub mod ops;
pub mod words;

#[cfg(test)]
mod tests;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use duffos_fs::{FileSystem, FsError, Metadata, WriteMode, path};

/// What the explorer needs from the disk.
pub trait Files {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError>;
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError>;
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError>;
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError>;
    fn create_dir(&mut self, path: &str) -> Result<(), FsError>;
    fn remove(&mut self, path: &str) -> Result<(), FsError>;
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError>;
}

impl<T: FileSystem> Files for T {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        FileSystem::list(self, path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        FileSystem::metadata(self, path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        FileSystem::read_at(self, path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        FileSystem::write(self, path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        FileSystem::create_dir(self, path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        FileSystem::remove(self, path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        FileSystem::rename(self, from, to)
    }
}

/// The places that are always one click away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Home,
    Documents,
    Pictures,
    Computer,
}

impl Place {
    pub const ALL: [Place; 4] = [Place::Home, Place::Documents, Place::Pictures, Place::Computer];

    pub fn label(self) -> &'static str {
        match self {
            Place::Home => "Home",
            Place::Documents => "Documents",
            Place::Pictures => "Pictures",
            Place::Computer => "Computer",
        }
    }

    /// The folder the place stands for.
    pub fn path(self) -> &'static str {
        match self {
            Place::Home => "/Home",
            Place::Documents => "/Home/Documents",
            Place::Pictures => "/Home/Pictures",
            Place::Computer => path::ROOT,
        }
    }

    /// The place a folder is, if it is one.
    pub fn of(folder: &str) -> Option<Place> {
        Place::ALL.into_iter().find(|place| place.path().eq_ignore_ascii_case(folder))
    }
}

/// What a folder is called in a title: its name, or the name of the place
/// it is.
pub fn title_of(folder: &str) -> &str {
    match path::file_name(folder) {
        Some(name) => name,
        None => Place::Computer.label(),
    }
}

/// The columns of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Name,
    /// What kind of thing an entry is, in the words of [`Namer`].
    Kind,
    Size,
    Modified,
}

/// Says what kind of thing an entry is: "Folder", "Text file". The
/// explorer itself does not know: the kinds of files are the system's to
/// name, and whoever shows the list tells it with [`Explorer::set_kinds`].
pub type Namer = Box<dyn Fn(&Metadata) -> String>;

/// The kinds as they are named until somebody says more: a folder is one,
/// a file another.
fn plain_kind(entry: &Metadata) -> String {
    String::from(if entry.is_dir { "Folder" } else { "File" })
}

/// The order of the list. Folders always come before files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sorting {
    pub column: Column,
    pub ascending: bool,
}

/// Compares two names the way a list of files is read: without regard to
/// case.
fn by_name(a: &str, b: &str) -> Ordering {
    let folded = |name: &str| name.chars().flat_map(char::to_lowercase).collect::<String>();
    folded(a).cmp(&folded(b)).then_with(|| a.cmp(b))
}

/// The state of a file explorer window.
pub struct Explorer {
    folder: String,
    /// Everything in the folder, in the order of `sorting`.
    all: Vec<Metadata>,
    /// Why the folder cannot be shown.
    error: Option<FsError>,
    /// The entries that match the search: what the list shows.
    shown: Vec<Metadata>,
    search: String,
    sorting: Sorting,
    /// What the kinds of the entries are called.
    kinds: Namer,
    selected: Option<usize>,
    /// The first entry that is in view.
    top: usize,
    /// Number of entries that fit into the view.
    rows: usize,
    /// The folders that were shown before, the last one last.
    back: Vec<String>,
}

impl Explorer {
    /// An explorer that shows `folder`, with room for `rows` entries.
    pub fn new(folder: &str, rows: usize, files: &mut dyn Files) -> Self {
        let mut explorer = Self {
            folder: path::normalize(path::ROOT, folder),
            all: Vec::new(),
            error: None,
            shown: Vec::new(),
            search: String::new(),
            sorting: Sorting {
                column: Column::Name,
                ascending: true,
            },
            kinds: Box::new(plain_kind),
            selected: None,
            top: 0,
            rows: rows.max(1),
            back: Vec::new(),
        };
        explorer.load(files);
        explorer.arrange(None);
        explorer
    }

    /// The folder that is shown, as an absolute path.
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// What the folder is called in the title of the window.
    pub fn title(&self) -> &str {
        title_of(&self.folder)
    }

    /// The entries the list shows, in order.
    pub fn entries(&self) -> &[Metadata] {
        &self.shown
    }

    /// Number of things in the folder, whether the search shows them or not.
    pub fn total(&self) -> usize {
        self.all.len()
    }

    /// Why the folder cannot be shown, if it cannot.
    pub fn error(&self) -> Option<FsError> {
        self.error
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_entry(&self) -> Option<&Metadata> {
        self.shown.get(self.selected?)
    }

    /// The absolute path of the selected entry.
    pub fn selected_path(&self) -> Option<String> {
        self.selected_entry().map(|entry| path::join(&self.folder, &entry.name))
    }

    pub fn top(&self) -> usize {
        self.top
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn sorting(&self) -> Sorting {
        self.sorting
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_up(&self) -> bool {
        self.folder != path::ROOT
    }

    /// Sums the list up in a few words.
    pub fn status(&self) -> String {
        let count = |number: usize| match number {
            1 => String::from("1 item"),
            number => format!("{number} items"),
        };
        if self.error.is_some() {
            String::new()
        } else if self.search.is_empty() {
            count(self.all.len())
        } else {
            format!("{} of {}", self.shown.len(), count(self.all.len()))
        }
    }

    // --- Listing ------------------------------------------------------------

    fn compare(&self, a: &Metadata, b: &Metadata) -> Ordering {
        let order = match self.sorting.column {
            // The kinds were put in order before: see `arrange`.
            Column::Name | Column::Kind => Ordering::Equal,
            Column::Size => a.size.cmp(&b.size),
            Column::Modified => a.modified.cmp(&b.modified),
        }
        .then_with(|| by_name(&a.name, &b.name));
        let order = if self.sorting.ascending { order } else { order.reverse() };
        // Folders first, whichever way the rest goes.
        b.is_dir.cmp(&a.is_dir).then(order)
    }

    /// Puts `all` in order and works out what the list shows. The entry
    /// called `keep` stays selected, if it is still shown.
    fn arrange(&mut self, keep: Option<&str>) {
        let mut all = core::mem::take(&mut self.all);
        if self.sorting.column == Column::Kind {
            // Each kind is asked for once, not at every comparison.
            let mut named: Vec<(String, Metadata)> = all.into_iter().map(|entry| ((self.kinds)(&entry), entry)).collect();
            named.sort_by(|(kind_a, a), (kind_b, b)| {
                let order = by_name(kind_a, kind_b).then_with(|| by_name(&a.name, &b.name));
                let order = if self.sorting.ascending { order } else { order.reverse() };
                b.is_dir.cmp(&a.is_dir).then(order)
            });
            all = named.into_iter().map(|(_, entry)| entry).collect();
        } else {
            all.sort_by(|a, b| self.compare(a, b));
        }
        self.all = all;
        let wanted: String = self.search.chars().flat_map(char::to_lowercase).collect();
        self.shown = self
            .all
            .iter()
            .filter(|entry| {
                wanted.is_empty()
                    || entry.name.chars().flat_map(char::to_lowercase).collect::<String>().contains(&wanted)
            })
            .cloned()
            .collect();
        self.selected = keep.and_then(|name| self.shown.iter().position(|entry| entry.name.eq_ignore_ascii_case(name)));
        self.clamp_view();
        self.show_selected();
    }

    /// Reads the folder. If it is gone, the nearest folder above it that is
    /// still there is shown instead.
    fn load(&mut self, files: &mut dyn Files) {
        loop {
            match files.list(&self.folder) {
                Ok(entries) => {
                    self.all = entries;
                    self.error = None;
                    return;
                }
                Err(FsError::NotFound | FsError::NotAFolder) if self.folder != path::ROOT => {
                    self.folder = String::from(path::parent(&self.folder));
                    self.search.clear();
                }
                Err(error) => {
                    self.all = Vec::new();
                    self.error = Some(error);
                    return;
                }
            }
        }
    }

    /// Reads the folder again, because something on the disk may have
    /// changed. What is selected stays selected if it is still there.
    pub fn refresh(&mut self, files: &mut dyn Files) {
        let keep = self.selected_entry().map(|entry| entry.name.clone());
        let folder = self.folder.clone();
        self.load(files);
        if self.folder != folder {
            // The folder is gone, and with it the way back into it.
            self.back.retain(|other| !inside(other, &folder));
            self.top = 0;
        }
        self.arrange(keep.as_deref());
    }

    // --- Going places -------------------------------------------------------

    fn show(&mut self, folder: &str, select: Option<&str>, files: &mut dyn Files) {
        self.folder = path::normalize(path::ROOT, folder);
        self.search.clear();
        self.top = 0;
        self.load(files);
        self.arrange(select);
    }

    /// Shows another folder; the one that was shown can be gone back to.
    pub fn go_to(&mut self, folder: &str, files: &mut dyn Files) {
        let folder = path::normalize(path::ROOT, folder);
        if folder != self.folder {
            self.back.push(self.folder.clone());
            // Nobody goes back that far.
            if self.back.len() > 64 {
                self.back.remove(0);
            }
        }
        self.show(&folder, None, files);
    }

    /// Shows the folder that was shown before. Returns `false` if there is
    /// none.
    pub fn go_back(&mut self, files: &mut dyn Files) -> bool {
        let Some(folder) = self.back.pop() else {
            return false;
        };
        let from = self.folder.clone();
        // Coming back out of a folder, that folder is the selected one.
        let select = (path::parent(&from) == folder).then(|| path::file_name(&from)).flatten();
        self.show(&folder, select, files);
        true
    }

    /// Shows the folder that contains this one, with this one selected.
    /// Returns `false` at the top.
    pub fn go_up(&mut self, files: &mut dyn Files) -> bool {
        if !self.can_go_up() {
            return false;
        }
        let from = self.folder.clone();
        self.back.push(from.clone());
        self.show(path::parent(&from), path::file_name(&from), files);
        true
    }

    // --- Search and order ---------------------------------------------------

    /// Shows only the entries whose name contains `text`, without regard
    /// to case. An empty text shows everything.
    pub fn set_search(&mut self, text: &str) {
        if text == self.search {
            return;
        }
        let keep = self.selected_entry().map(|entry| entry.name.clone());
        self.search = String::from(text);
        self.top = 0;
        self.arrange(keep.as_deref());
    }

    /// Orders the list by a column. Asking for the column the list is
    /// ordered by turns the order around.
    pub fn sort_by(&mut self, column: Column) {
        let ascending = if self.sorting.column == column { !self.sorting.ascending } else { true };
        self.set_sorting(Sorting { column, ascending });
    }

    pub fn set_sorting(&mut self, sorting: Sorting) {
        let keep = self.selected_entry().map(|entry| entry.name.clone());
        self.sorting = sorting;
        self.arrange(keep.as_deref());
    }

    /// Tells the explorer what the kinds of its entries are called, for
    /// the order by [`Column::Kind`].
    pub fn set_kinds(&mut self, kinds: Namer) {
        self.kinds = kinds;
        self.kinds_changed();
    }

    /// The kinds may be called something else now: a list that is ordered
    /// by them is put in order again.
    pub fn kinds_changed(&mut self) {
        if self.sorting.column == Column::Kind {
            let keep = self.selected_entry().map(|entry| entry.name.clone());
            self.arrange(keep.as_deref());
        }
    }

    // --- Selection and view -------------------------------------------------

    fn clamp_view(&mut self) {
        self.top = self.top.min(self.shown.len().saturating_sub(self.rows));
    }

    /// Scrolls so that the selected entry is in view.
    fn show_selected(&mut self) {
        if let Some(selected) = self.selected {
            if selected < self.top {
                self.top = selected;
            } else if selected >= self.top + self.rows {
                self.top = selected + 1 - self.rows;
            }
        }
    }

    /// Tells the explorer how many entries fit into the view.
    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows.max(1);
        self.clamp_view();
    }

    /// Selects an entry of the list, or nothing.
    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&index| index < self.shown.len());
        self.show_selected();
    }

    /// Selects the entry with this name. Returns whether there is one.
    pub fn select_name(&mut self, name: &str) -> bool {
        let found = self.shown.iter().position(|entry| entry.name.eq_ignore_ascii_case(name));
        if found.is_some() {
            self.select(found);
        }
        found.is_some()
    }

    /// Moves the selection up or down by `delta` entries. With nothing
    /// selected, the first step goes to the first entry (down) or to the
    /// last one (up).
    pub fn move_selection(&mut self, delta: isize) {
        if self.shown.is_empty() {
            return;
        }
        let last = self.shown.len() - 1;
        let index = match self.selected {
            Some(selected) => selected.saturating_add_signed(delta).min(last),
            None if delta < 0 => last,
            None => 0,
        };
        self.select(Some(index));
    }

    /// Scrolls the list by a number of entries without moving the
    /// selection.
    pub fn scroll(&mut self, rows: isize) {
        self.top = self.top.saturating_add_signed(rows);
        self.clamp_view();
    }

    /// Scrolls so that entry number `top` is the first one in view.
    pub fn scroll_to(&mut self, top: usize) {
        self.top = top;
        self.clamp_view();
    }
}

/// Whether `path` is `folder` or something in it. Names are compared
/// without regard to case, as the disk does.
pub fn inside(path: &str, folder: &str) -> bool {
    if folder == path::ROOT {
        return true;
    }
    path.len() >= folder.len()
        && path.is_char_boundary(folder.len())
        && path[..folder.len()].eq_ignore_ascii_case(folder)
        && (path.len() == folder.len() || path[folder.len()..].starts_with(path::SEPARATOR))
}
