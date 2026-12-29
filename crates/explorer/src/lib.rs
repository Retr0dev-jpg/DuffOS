//! The DuffOS file explorer: what it shows and what it does with files.
//!
//! * [`Explorer`] holds the folder that is shown: its entries in the order
//!   the user asked for, the ones that match the search, which of them are
//!   chosen, how far the list is scrolled, and the way back.
//! * [`selection`] is what "chosen" means, for a list and for a grid of
//!   icons alike: a set of things, a mark that the keys move, and the
//!   thing a Shift starts from.
//! * [`words`] says sizes and dates the way people do, [`several`] what is
//!   done and asked, both in the language in use.
//! * [`names`] finds names for new things and checks the ones that are typed.
//! * [`archives`] knows an archive by its name.
//! * [`ops`] copies, moves and removes files and whole folders.
//! * [`progress`] counts how far that is.
//! * [`rights`] says whose a file is, and changes who may do what with it.
//! * [`row`] goes from a file of a folder to the next one of its kind.
//! * [`cards`] gives cards their places, for the list of the disks.
//!
//! Nothing here knows about pixels or windows, and the disk is reached
//! through the [`Files`] trait, so all of it is tested on the host; the
//! kernel adds the drawing.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod archives;
pub mod cards;
pub mod drop;
pub mod names;
pub mod ops;
pub mod progress;
pub mod rights;
pub mod row;
pub mod selection;
pub mod several;
pub mod words;

pub use selection::Selection;

#[cfg(test)]
mod tests;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use duffos_fs::{Access, FileSystem, FsError, Listing, Metadata, WriteMode, path};
use duffos_lang::{Plain, Said, said, t, tr};

/// What the explorer needs from the disk.
pub trait Files {
    /// All that is in a folder, or an error.
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError>;
    /// What can be read of a folder of which a part is damaged, and why there may be more in
    /// it. Where that cannot be it is [`Self::list`].
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.list(path).map(Listing::whole)
    }
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError>;
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError>;
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError>;
    fn create_dir(&mut self, path: &str) -> Result<(), FsError>;
    fn remove(&mut self, path: &str) -> Result<(), FsError>;
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError>;
    /// Waits until every change made so far on the volume that `path` is on is on the disk
    /// for good.
    fn sync(&mut self, path: &str) -> Result<(), FsError>;

    /// Whether the list of this folder comes in an order that is to stay: a
    /// list of disks does, one of files is ordered by its columns.
    fn is_in_order(&self, path: &str) -> bool {
        let _ = path;
        false
    }

    /// As [`Self::rename`], but the file at `from` takes the place of one that
    /// has the name `to`, and there is no moment without either. For whoever
    /// writes something anew; the explorer itself never replaces anything.
    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let _ = (from, to);
        Err(rights::NOT_KEPT)
    }

    /// Whose something is and who may do what with it, where the volume keeps that.
    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        let _ = path;
        Err(rights::NOT_KEPT)
    }

    /// Changes the owner, the mode or both.
    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        let _ = (path, owner, mode);
        Err(rights::NOT_KEPT)
    }
}

impl<T: FileSystem> Files for T {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        FileSystem::list(self, path)
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        FileSystem::list_readable(self, path)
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

    /// There is one volume, and every path is on it.
    fn sync(&mut self, _path: &str) -> Result<(), FsError> {
        FileSystem::sync(self)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        FileSystem::replace(self, from, to)
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        FileSystem::access(self, path)
    }

    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        let before = FileSystem::access(self, path)?;
        let after = Access { owner: owner.unwrap_or(before.owner), mode: mode.unwrap_or(before.mode) };
        FileSystem::set_access(self, path, after)
    }
}

/// The places that are always one click away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Home,
    Documents,
    Pictures,
    Computer,
    /// What was deleted and can still be brought back.
    Bin,
}

impl Place {
    /// In the order in which they are listed. The bin came later than the
    /// others, and stands behind them. The folder of the desktop is not
    /// among them: it lies in Home, one click further.
    pub const ALL: [Place; 5] = [Place::Home, Place::Documents, Place::Pictures, Place::Computer, Place::Bin];

    /// What the place is called, in English: whoever shows it hands it to
    /// `tr`. The folders of the first three have the same names, and keep them
    /// in every language.
    pub fn label(self) -> &'static str {
        match self {
            Place::Home => t!("Home"),
            Place::Documents => t!("Documents"),
            Place::Pictures => t!("Pictures"),
            Place::Computer => t!("Computer"),
            Place::Bin => t!("Recycle Bin"),
        }
    }

    /// The folder the place stands for.
    pub fn path(self) -> &'static str {
        match self {
            Place::Home => "/Home",
            Place::Documents => "/Home/Documents",
            Place::Pictures => "/Home/Pictures",
            Place::Computer => path::ROOT,
            // `duffos_desk::bin::FOLDER`, which a test there holds
            // against this.
            Place::Bin => "/System/Recycle",
        }
    }

    /// The place a folder is, if it is one.
    pub fn of(folder: &str) -> Option<Place> {
        Place::ALL.into_iter().find(|place| place.path().eq_ignore_ascii_case(folder))
    }
}

/// Whether what the file at `path`, as it is shown, is called is one user's own affair on a
/// computer with accounts: it lies in somebody's home folder or in the bin, or a repair has found it
/// without a folder. The log, which everybody can read, does not name it. The kernel has the same
/// rule for what it writes there (`duffos_guard::view::View::is_private`), and a test there holds
/// it against this one.
pub fn is_private(path: &str) -> bool {
    let is_below = |folder: &&str| {
        let mut names = path::components(path);
        let is_there = path::components(folder)
            .all(|name| names.next().is_some_and(|typed| path::leads_to(typed, name) != path::LeadsTo::No));
        is_there && names.next().is_some()
    };
    let mut names = path::components(path);
    let was_found = names.next().is_some_and(path::is_recovered) && names.next().is_some();
    was_found || [Place::Home.path(), "/Users", Place::Bin.path(), "/System/Users"].iter().any(is_below)
}

/// What a folder is called in a title: its name, which is the same in every
/// language. The bin has a folder of another name, and the top of the disk one
/// without any: these are called as their places are, in the language in use.
pub fn title_of(folder: &str) -> &str {
    if Place::of(folder) == Some(Place::Bin) {
        return tr(Place::Bin.label());
    }
    match path::file_name(folder) {
        Some(name) => name,
        None => tr(Place::Computer.label()),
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

/// Says what kind of thing an entry is: "Folder", "Text file", in the
/// language in use, because the list is put in order by what is read in it. The
/// explorer itself does not know: the kinds of files are the system's to
/// name, and whoever shows the list tells it with [`Explorer::set_kinds`].
pub type Namer = Box<dyn Fn(&Metadata) -> String>;

/// The kinds as they are named until somebody says more: a folder is one,
/// a file another.
fn plain_kind(entry: &Metadata) -> String {
    String::from(if entry.is_dir { tr("Folder") } else { tr("File") })
}

/// The order of the list. Folders always come before files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sorting {
    pub column: Column,
    pub ascending: bool,
}

/// A name without regard to case, to be compared with others.
fn folded(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

/// Compares two names the way a list of files is read: without regard to
/// case.
fn by_name(a: &str, b: &str) -> Ordering {
    folded(a).cmp(&folded(b)).then_with(|| a.cmp(b))
}

/// What an entry is called. The name of an entry is the name of a file in
/// the folder that is shown; a list of things that lie in folders of their
/// own (the Recycle Bin: `7/letter.txt`) names each by the way to it from
/// that folder, and the last part of the way is what the thing is called.
pub fn label_of(name: &str) -> &str {
    name.rsplit(path::SEPARATOR).next().unwrap_or(name)
}

/// Compares two entries by what they are called; two of one name by the
/// whole of their names.
fn by_label(a: &str, b: &str) -> Ordering {
    by_name(label_of(a), label_of(b)).then_with(|| a.cmp(b))
}

/// What stays chosen when the list is worked out again.
enum Keep<'a> {
    /// Nothing.
    Nothing,
    /// The entry with this name, alone, if the list shows it.
    Name(&'a str),
    /// Everything that is chosen and still shown, by its name; the mark
    /// likewise.
    Chosen,
}

/// The state of a file explorer window.
pub struct Explorer {
    folder: String,
    /// Everything in the folder, in the order of `sorting`.
    all: Vec<Metadata>,
    /// The folder came in an order of its own, which `sorting` leaves alone.
    is_in_order: bool,
    /// Why the folder cannot be shown.
    error: Option<FsError>,
    /// Why there may be more in it than is shown: a part of it cannot be read.
    missing: Option<FsError>,
    /// The entries that match the search: what the list shows.
    shown: Vec<Metadata>,
    search: String,
    sorting: Sorting,
    /// What the kinds of the entries are called.
    kinds: Namer,
    /// Which of the entries the list shows are chosen, and where the mark
    /// is.
    selection: Selection,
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
            is_in_order: false,
            error: None,
            missing: None,
            shown: Vec::new(),
            search: String::new(),
            sorting: Sorting {
                column: Column::Name,
                ascending: true,
            },
            kinds: Box::new(plain_kind),
            selection: Selection::new(),
            top: 0,
            rows: rows.max(1),
            back: Vec::new(),
        };
        explorer.load(files);
        explorer.arrange(Keep::Nothing);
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

    /// Why there may be more in the folder than the list has. Whoever shows the list says it.
    pub fn missing(&self) -> Option<FsError> {
        self.missing
    }

    /// What is chosen, by the numbers the entries have in the list.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// The numbers of the chosen entries, the first one first.
    pub fn chosen(&self) -> &[usize] {
        self.selection.chosen()
    }

    pub fn is_chosen(&self, index: usize) -> bool {
        self.selection.is_chosen(index)
    }

    /// The entry the keys move from.
    pub fn mark(&self) -> Option<usize> {
        self.selection.mark()
    }

    /// The chosen entries, in the order of the list.
    pub fn chosen_entries(&self) -> Vec<&Metadata> {
        self.selection.chosen().iter().filter_map(|&index| self.shown.get(index)).collect()
    }

    /// The absolute paths of the chosen entries, in the order of the list.
    pub fn chosen_paths(&self) -> Vec<String> {
        self.chosen_entries().into_iter().map(|entry| path::join(&self.folder, &entry.name)).collect()
    }

    /// The chosen entry, if exactly one is chosen.
    pub fn selected(&self) -> Option<usize> {
        self.selection.single()
    }

    pub fn selected_entry(&self) -> Option<&Metadata> {
        self.shown.get(self.selected()?)
    }

    /// The absolute path of the one chosen entry.
    pub fn selected_path(&self) -> Option<String> {
        self.selected_entry().map(|entry| path::join(&self.folder, &entry.name))
    }

    /// Says what is chosen, for the log of a test: see
    /// [`Selection::describe`].
    pub fn told_selection(&self) -> String {
        self.selection.describe(|index| self.shown.get(index).map_or("?", |entry| entry.name.as_str()))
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

    /// Sums the list up in a few words, for the status line and in English for
    /// the tests.
    pub fn status(&self) -> Said {
        let (shown, count) = (Plain(self.shown.len()), Plain(self.all.len()));
        match (self.search.is_empty(), self.all.len()) {
            _ if self.error.is_some() => Said::of(&Plain("")),
            (true, 1) => said!("1 item"),
            (true, _) => said!("{count} items", count = count),
            (false, 1) => said!("{shown} of 1 item", shown = shown),
            (false, _) => said!("{shown} of {count} items", shown = shown, count = count),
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
        .then_with(|| by_label(&a.name, &b.name));
        let order = if self.sorting.ascending { order } else { order.reverse() };
        // Folders first, whichever way the rest goes.
        b.is_dir.cmp(&a.is_dir).then(order)
    }

    /// Puts `all` in order and works out what the list shows. `keep` says
    /// what is chosen afterwards.
    fn arrange(&mut self, keep: Keep<'_>) {
        // What the list showed, for the names of what was chosen in it.
        let before = core::mem::take(&mut self.shown);
        let mut all = core::mem::take(&mut self.all);
        if self.is_in_order {
            // It is as it came.
        } else if self.sorting.column == Column::Kind {
            // Each kind is asked for once, not at every comparison.
            let mut named: Vec<(String, Metadata)> = all.into_iter().map(|entry| ((self.kinds)(&entry), entry)).collect();
            named.sort_by(|(kind_a, a), (kind_b, b)| {
                let order = by_name(kind_a, kind_b).then_with(|| by_label(&a.name, &b.name));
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
                    || label_of(&entry.name).chars().flat_map(char::to_lowercase).collect::<String>().contains(&wanted)
            })
            .cloned()
            .collect();
        let shown = &self.shown;
        let position = |name: &str| shown.iter().position(|entry| entry.name.eq_ignore_ascii_case(name));
        self.selection = match keep {
            Keep::Nothing => Selection::new(),
            Keep::Name(name) => {
                let mut selection = Selection::new();
                if let Some(index) = position(name) {
                    selection.only(index);
                }
                selection
            }
            Keep::Chosen => self
                .selection
                .carried(|index| before.get(index).and_then(|entry| position(&entry.name))),
        };
        self.clamp_view();
        self.show_mark();
    }

    /// Reads the folder. If it is gone, the nearest folder above it that is
    /// still there is shown instead, but none on another volume: whoever
    /// shows the list knows better where to go when a volume is gone.
    fn load(&mut self, files: &mut dyn Files) {
        loop {
            self.is_in_order = files.is_in_order(&self.folder);
            match files.list_readable(&self.folder) {
                Ok(listing) => {
                    self.all = listing.entries;
                    self.missing = listing.missing;
                    self.error = None;
                    return;
                }
                Err(FsError::NotFound | FsError::NotAFolder) if !path::is_a_volume(&self.folder) => {
                    self.folder = String::from(path::parent(&self.folder));
                    self.search.clear();
                }
                Err(error) => {
                    self.all = Vec::new();
                    self.missing = None;
                    self.error = Some(error);
                    return;
                }
            }
        }
    }

    /// Reads the folder again, because something on the disk may have
    /// changed. What is chosen stays chosen if it is still there.
    pub fn refresh(&mut self, files: &mut dyn Files) {
        let folder = self.folder.clone();
        self.load(files);
        if self.folder != folder {
            // The folder is gone, and with it the way back into it.
            self.back.retain(|other| !inside(other, &folder));
            self.top = 0;
        }
        self.arrange(Keep::Chosen);
    }

    // --- Going places -------------------------------------------------------

    fn show(&mut self, folder: &str, select: Option<&str>, files: &mut dyn Files) {
        self.folder = path::normalize(path::ROOT, folder);
        self.search.clear();
        self.top = 0;
        self.load(files);
        self.arrange(select.map_or(Keep::Nothing, Keep::Name));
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

    /// Shows another folder because the volume is gone whose top is at `gone`:
    /// nothing leads back to what was on it, nor from the folder to itself.
    pub fn leave(&mut self, gone: &str, folder: &str, files: &mut dyn Files) {
        self.back.retain(|other| !inside(other, gone));
        self.back.dedup();
        self.back.pop_if(|last| last == folder);
        self.show(folder, None, files);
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
    /// to case. An empty text shows everything. What is chosen and no
    /// longer shown is not chosen any more.
    pub fn set_search(&mut self, text: &str) {
        if text == self.search {
            return;
        }
        self.search = String::from(text);
        self.top = 0;
        self.arrange(Keep::Chosen);
    }

    /// Orders the list by a column. Asking for the column the list is
    /// ordered by turns the order around.
    pub fn sort_by(&mut self, column: Column) {
        let ascending = if self.sorting.column == column { !self.sorting.ascending } else { true };
        self.set_sorting(Sorting { column, ascending });
    }

    pub fn set_sorting(&mut self, sorting: Sorting) {
        self.sorting = sorting;
        self.arrange(Keep::Chosen);
    }

    /// Tells the explorer what the kinds of its entries are called, for
    /// the order by [`Column::Kind`].
    pub fn set_kinds(&mut self, kinds: Namer) {
        self.kinds = kinds;
        self.kinds_changed();
    }

    /// The kinds may be called something else now, by the registry or in
    /// another language: a list that is ordered by them is put in order again.
    pub fn kinds_changed(&mut self) {
        if self.sorting.column == Column::Kind {
            self.arrange(Keep::Chosen);
        }
    }

    // --- Selection and view -------------------------------------------------

    fn clamp_view(&mut self) {
        self.top = self.top.min(self.shown.len().saturating_sub(self.rows));
    }

    /// Scrolls so that the marked entry is in view.
    fn show_mark(&mut self) {
        if let Some(mark) = self.selection.mark() {
            if mark < self.top {
                self.top = mark;
            } else if mark >= self.top + self.rows {
                self.top = mark + 1 - self.rows;
            }
        }
    }

    /// Tells the explorer how many entries fit into the view.
    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows.max(1);
        self.clamp_view();
    }

    /// Chooses one entry of the list alone, or nothing: a click.
    pub fn select(&mut self, index: Option<usize>) {
        match index.filter(|&index| index < self.shown.len()) {
            Some(index) => self.selection.only(index),
            None => self.selection.clear(),
        }
        self.show_mark();
    }

    /// Chooses the entry with this name alone. Returns whether there is
    /// one.
    pub fn select_name(&mut self, name: &str) -> bool {
        let found = self.shown.iter().position(|entry| entry.name.eq_ignore_ascii_case(name));
        if found.is_some() {
            self.select(found);
        }
        found.is_some()
    }

    /// Chooses the entries with these names, and no others: what was just
    /// put into the folder. Returns how many of them the list shows.
    pub fn select_names(&mut self, names: &[String]) -> usize {
        let found: Vec<usize> = self
            .shown
            .iter()
            .enumerate()
            .filter(|(_, entry)| names.iter().any(|name| name.eq_ignore_ascii_case(&entry.name)))
            .map(|(index, _)| index)
            .collect();
        self.selection.set(&found);
        self.show_mark();
        found.len()
    }

    /// Takes an entry in, or out if it is chosen, and leaves the others:
    /// Ctrl and a click.
    pub fn toggle(&mut self, index: usize) {
        if index < self.shown.len() {
            self.selection.toggle(index);
            self.show_mark();
        }
    }

    /// Chooses everything from the entry that was chosen last to this one:
    /// Shift and a click.
    pub fn extend_to(&mut self, index: usize) {
        if index < self.shown.len() {
            self.selection.extend(index);
            self.show_mark();
        }
    }

    /// Moves the mark to an entry and leaves what is chosen.
    pub fn mark_at(&mut self, index: usize) {
        if index < self.shown.len() {
            self.selection.mark_at(index);
            self.show_mark();
        }
    }

    /// Takes the marked entry in, or out: the space bar.
    pub fn toggle_mark(&mut self) {
        self.selection.toggle_mark();
        self.show_mark();
    }

    /// Chooses everything the list shows: Ctrl+A.
    pub fn select_all(&mut self) {
        self.selection.all(self.shown.len());
    }

    /// Moves up or down by `delta` entries and chooses the entry that is
    /// reached, alone: the arrow keys. With no mark, the first step goes
    /// to the first entry (down) or to the last one (up).
    pub fn move_selection(&mut self, delta: isize) {
        if let Some(index) = self.selection.step(delta, self.shown.len()) {
            self.select(Some(index));
        }
    }

    /// Moves the mark up or down by `delta` entries and leaves what is
    /// chosen: Ctrl and the arrow keys.
    pub fn move_mark(&mut self, delta: isize) {
        if let Some(index) = self.selection.step(delta, self.shown.len()) {
            self.mark_at(index);
        }
    }

    /// Moves up or down by `delta` entries and chooses everything from
    /// where the Shift started to there: Shift and the arrow keys.
    pub fn extend_selection(&mut self, delta: isize) {
        if let Some(index) = self.selection.step(delta, self.shown.len()) {
            self.extend_to(index);
        }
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
