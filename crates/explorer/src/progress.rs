//! How far some work with files is: how much there is to do, and how much of that is done.
//!
//! It is counted where it reaches the disk. [`Counted`] stands between the code that copies and
//! removes ([`crate::ops`]) and the volumes, and that code knows nothing of it.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{Access, FsError, Listing, Metadata, WriteMode, path};

use crate::Files;
use crate::ops::{self, Measure};

/// A window that says how far it is comes when the work has gone on for this long, if it will
/// go on for as long again. Until something is done nobody knows that, nor once all is there and
/// is taken away where it was, and then it takes twice as long.
const WINDOW_AFTER_MS: u64 = 1000;

/// What is done with files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
    /// Into the Recycle Bin.
    Bin,
    /// For good.
    Delete,
    EmptyBin,
    Rights,
    /// Finds out how much there is. Changes nothing.
    Count,
}

/// What is done, and with what.
#[derive(Clone, Debug)]
pub struct Task {
    pub kind: Kind,
    /// The paths of the things it is done with.
    pub things: Vec<String>,
    /// The folder they go to, if they go to one.
    into: Option<String>,
}

/// In what it is counted how far something is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// What was written.
    Bytes,
    /// The files and folders that were removed, or got another name or other rights.
    Things,
}

/// How far some work is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub by: By,
    pub done: u64,
    /// Zero as long as nobody knows.
    pub all: u64,
    /// The name of the file it is at.
    pub name: String,
    /// What was moved to another volume is all there, and is taken away where it was. To stop
    /// now would leave it in both places.
    pub is_ending: bool,
}

impl Task {
    pub fn new(kind: Kind, things: &[String]) -> Self {
        Self { kind, things: things.to_vec(), into: None }
    }

    /// Things that go into the folder `into`, moved or as copies.
    pub fn bringing(things: &[String], moves: bool, into: &str) -> Self {
        let kind = if moves { Kind::Move } else { Kind::Copy };
        Self { into: Some(into.into()), ..Self::new(kind, things) }
    }

    /// How much there is to do, and in what that is counted.
    fn all(&self, files: &mut dyn Files, go_on: &mut dyn FnMut() -> bool) -> (By, u64) {
        let is_far = |thing: &&String| self.into.as_deref().is_some_and(|into| !path::on_one_volume(thing, into));
        match self.kind {
            Kind::Copy => (By::Bytes, measure(files, self.things.iter(), go_on).bytes),
            // What stays on its volume only gets another name.
            Kind::Move if !self.things.iter().any(|thing| is_far(&thing)) => (By::Things, self.things.len() as u64),
            Kind::Move => (By::Bytes, measure(files, self.things.iter().filter(is_far), go_on).bytes),
            Kind::Bin => (By::Things, self.things.len() as u64),
            Kind::Delete | Kind::EmptyBin | Kind::Rights => {
                let all = measure(files, self.things.iter(), go_on);
                (By::Things, u64::from(all.files) + u64::from(all.folders))
            }
            Kind::Count => (By::Things, 0),
        }
    }
}

/// What the things hold together. What cannot be measured counts as nothing: why, the work itself
/// finds out.
fn measure<'a>(
    files: &mut dyn Files,
    things: impl Iterator<Item = &'a String>,
    go_on: &mut dyn FnMut() -> bool,
) -> Measure {
    let mut all = Measure::default();
    for thing in things {
        if let Ok(one) = ops::measure_while(files, thing, go_on) {
            all.bytes += one.bytes;
            all.files += one.files;
            all.folders += one.folders;
        }
    }
    all
}

impl Progress {
    /// Nothing is done, and nobody knows yet how much there is.
    pub const fn new() -> Self {
        Self { by: By::Things, done: 0, all: 0, name: String::new(), is_ending: false }
    }

    /// Whether it is time for a window: `passed` milliseconds have gone by since the work was
    /// begun, or since it is ending. What is nearly done gets none, or it would be gone before
    /// anybody has read it.
    pub fn is_worth_a_window(&self, passed: u64) -> bool {
        if self.done == 0 || self.all == 0 || self.is_ending {
            return passed >= 2 * WINDOW_AFTER_MS;
        }
        let left = u128::from(passed) * u128::from(self.all.saturating_sub(self.done)) / u128::from(self.done);
        passed >= WINDOW_AFTER_MS && left >= u128::from(WINDOW_AFTER_MS)
    }

    /// How much of `length` is done.
    pub fn part_of(&self, length: u32) -> u32 {
        let done = u128::from(length) * u128::from(self.done.min(self.all));
        done.checked_div(self.all.into()).unwrap_or(0) as u32
    }
}

impl Default for Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// The files, with an eye on how far the work with them is.
pub struct Counted<'a> {
    files: &'a mut dyn Files,
    kind: Kind,
    go_on: &'a dyn Fn() -> bool,
    progress: Progress,
    tell: &'a dyn Fn(&Progress),
}

impl<'a> Counted<'a> {
    /// For this task, for which it finds out first how much there is to do. `go_on` says whether
    /// it is to go on, and `tell` hears how far it is each time that is something else.
    pub fn new(files: &'a mut dyn Files, task: &Task, go_on: &'a dyn Fn() -> bool, tell: &'a dyn Fn(&Progress)) -> Self {
        let (by, all) = task.all(files, &mut || go_on());
        let progress = Progress { by, all, ..Progress::new() };
        tell(&progress);
        Self { files, kind: task.kind, go_on, progress, tell }
    }

    /// Something was done with a file.
    fn count(&mut self, by: By, count: u64) {
        if self.progress.by == by {
            self.progress.done += count;
            (self.tell)(&self.progress);
        }
    }

    /// The work is at this file.
    fn is_at(&mut self, file: &str, is_ending: bool) {
        let name = path::file_name(file).unwrap_or(file);
        if self.progress.name != name || self.progress.is_ending != is_ending {
            self.progress.name = name.into();
            self.progress.is_ending = is_ending;
            (self.tell)(&self.progress);
        }
    }

    /// Who only counts is asked nowhere whether he is to go on. He finds nothing more then, and
    /// what he has found nobody wants to know.
    fn may_look(&self) -> Result<(), FsError> {
        if self.kind == Kind::Count && !(self.go_on)() { Err(FsError::InUse) } else { Ok(()) }
    }
}

impl Files for Counted<'_> {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.may_look()?;
        self.files.list(path)
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.may_look()?;
        self.files.list_readable(path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.may_look()?;
        self.files.metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        if matches!(self.kind, Kind::Copy | Kind::Move) {
            self.is_at(path, false);
        }
        self.files.read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.files.write(path, data, mode)?;
        self.count(By::Bytes, data.len() as u64);
        Ok(())
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.files.create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        // Whoever was told to stop takes away what he has begun, and that is not the end of it.
        self.is_at(path, self.kind == Kind::Move && (self.go_on)());
        self.files.remove(path)?;
        self.count(By::Things, 1);
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.files.rename(from, to)?;
        self.count(By::Things, 1);
        Ok(())
    }

    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        self.files.sync(path)
    }

    fn is_in_order(&self, path: &str) -> bool {
        self.files.is_in_order(path)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.files.replace(from, to)
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        self.files.access(path)
    }

    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        self.is_at(path, false);
        self.files.set_access(path, owner, mode)?;
        self.count(By::Things, 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(done: u64, all: u64) -> Progress {
        Progress { done, all, ..Progress::new() }
    }

    #[test]
    fn a_window_comes_for_what_goes_on_for_a_while() {
        // Nothing is done yet: it may be over in a moment.
        assert!(!progress(0, 100).is_worth_a_window(1999));
        assert!(progress(0, 100).is_worth_a_window(2000));
        assert!(progress(7, 0).is_worth_a_window(2000));
        // A half in a second: another second is to come.
        assert!(!progress(50, 100).is_worth_a_window(999));
        assert!(progress(50, 100).is_worth_a_window(1000));
        assert!(!progress(60, 100).is_worth_a_window(1000));
        // Nearly done after a long time, and more done than there was.
        assert!(!progress(99, 100).is_worth_a_window(60_000));
        assert!(!progress(120, 100).is_worth_a_window(60_000));
        assert!(progress(u64::MAX / 2, u64::MAX).is_worth_a_window(u64::MAX));
        // It is all there, and is taken away where it was.
        assert!(!Progress { is_ending: true, ..progress(100, 100) }.is_worth_a_window(1999));
        assert!(Progress { is_ending: true, ..progress(100, 100) }.is_worth_a_window(2000));
    }

    #[test]
    fn the_bar_is_as_long_as_what_is_done() {
        assert_eq!(progress(0, 0).part_of(300), 0);
        assert_eq!(progress(1, 3).part_of(300), 100);
        assert_eq!(progress(9, 3).part_of(300), 300);
        assert_eq!(progress(u64::MAX, u64::MAX).part_of(u32::MAX), u32::MAX);
    }
}
