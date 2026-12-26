//! Which files are open, who has them open, and which parts of them somebody keeps for
//! himself.
//!
//! The file systems know nothing of open files: for them every request names a file. So an
//! open file is a path that nobody may take away. As long as somebody has the file open,
//! neither it nor a folder above it is removed or given another name, and nothing takes its
//! place ([`OpenFiles::who_has`]). Whoever does one of these things asks first, and
//! everybody asks and enters what he opens with the volume locked.
//!
//! The paths in the list are those that the things really have on their volume
//! ([`real_path`]): FAT32 finds a file by its short name as well.
//!
//! A program can keep others from a part of a file ([`OpenFiles::lock`]). What it keeps goes
//! by the program and not by how often it has opened the file: it can neither lock itself
//! out, nor lose a part because it closes the file in another place. When the program has
//! closed the file for the last time, or has ended, all of its parts are free.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::name::names_equal;
use crate::{FileSystem, FsError, VolumeKind, memory, path};

/// How many parts of one file a program can keep. Those that lie next to each other and are
/// kept in the same way are one.
pub const MOST_PARTS: usize = 256;

/// The program that wants something, as others know it.
#[derive(Debug, Clone, Copy)]
pub struct Program<'a> {
    pub number: u32,
    pub name: &'a str,
}

/// How a part of a file is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Others may read there and keep it in this way as well, and nobody else writes there.
    Shared,
    /// Nobody else does anything there.
    Alone,
}

/// A part of a file that a program keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    program: u32,
    bytes: Range<u64>,
    keep: Keep,
}

/// A program that has a file open.
#[derive(Debug)]
struct Holder {
    program: u32,
    name: String,
    /// How often it has opened it and not closed it yet.
    times: u32,
}

#[derive(Debug)]
struct OpenFile {
    number: u64,
    volume: u32,
    /// Where it is on that volume.
    path: String,
    /// Nobody, for the moment in which a file is removed because it was closed.
    holders: Vec<Holder>,
    parts: Vec<Part>,
    /// It is removed when nobody has it open any more.
    is_passing: bool,
}

impl OpenFile {
    /// A program has opened it, once more or for the first time.
    fn add(&mut self, program: Program<'_>) -> Result<(), FsError> {
        match self.holders.iter_mut().find(|holder| holder.program == program.number) {
            Some(holder) => holder.times += 1,
            None => {
                let holder = Holder { program: program.number, name: program.name.into(), times: 1 };
                memory::push(&mut self.holders, holder)?;
            }
        }
        Ok(())
    }
}

/// What the thing at `path` is called on its volume, for the list and for whoever looks something
/// up in it. Where nothing is there nothing is open either, and the path stays what it is.
pub fn real_path(volume: &mut (impl FileSystem + ?Sized), path: &str) -> Result<String, FsError> {
    // DuffFS has one name for everything.
    if volume.kind() != VolumeKind::Fat32 {
        return Ok(path.into());
    }
    match volume.real_name(path) {
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(path.into()),
        found => found,
    }
}

/// What follows when somebody closes a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// Nothing.
    Closed,
    /// The file is to be removed. It is in the list until [`OpenFiles::may_be_removed`] was
    /// asked with the volume locked.
    ToBeRemoved,
}

/// All files that are open.
#[derive(Debug)]
pub struct OpenFiles {
    files: Vec<OpenFile>,
    next: u64,
}

impl Default for OpenFiles {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenFiles {
    /// None.
    pub const fn new() -> Self {
        Self { files: Vec::new(), next: 1 }
    }

    /// A program has opened the file at `path` on a volume. Returns the number that the file
    /// has for as long as anybody has it open. With `is_passing` it is removed after that,
    /// whoever closes it last.
    pub fn enter(
        &mut self,
        volume: u32,
        path: &str,
        program: Program<'_>,
        is_passing: bool,
    ) -> Result<u64, FsError> {
        let place = self.files.iter().position(|file| file.volume == volume && is_at(&file.path, path));
        let place = match place {
            Some(place) => place,
            None => {
                let file = OpenFile {
                    number: self.next,
                    volume,
                    path: path.into(),
                    holders: Vec::new(),
                    parts: Vec::new(),
                    is_passing: false,
                };
                memory::push(&mut self.files, file)?;
                self.next += 1;
                self.files.len() - 1
            }
        };
        let file = &mut self.files[place];
        if let Err(error) = file.add(program) {
            if file.holders.is_empty() && !file.is_passing {
                self.files.swap_remove(place);
            }
            return Err(error);
        }
        file.is_passing |= is_passing;
        Ok(file.number)
    }

    /// A program is given the file with this number by one that has it open: it has it open as well
    /// from then on. Nobody can have taken the file away meanwhile, so this needs no volume.
    pub fn enter_too(&mut self, number: u64, program: Program<'_>) -> Result<(), FsError> {
        self.files.iter_mut().find(|file| file.number == number).ok_or(FsError::NotFound)?.add(program)
    }

    /// A program has closed a file that it had opened.
    pub fn leave(&mut self, number: u64, program: u32) -> Left {
        let Some(place) = self.files.iter().position(|file| file.number == number) else {
            return Left::Closed;
        };
        let file = &mut self.files[place];
        if let Some(index) = file.holders.iter().position(|holder| holder.program == program) {
            file.holders[index].times -= 1;
            if file.holders[index].times == 0 {
                file.holders.swap_remove(index);
                file.parts.retain(|part| part.program != program);
            }
        }
        match (file.holders.is_empty(), file.is_passing) {
            (true, true) => return Left::ToBeRemoved,
            (true, false) => drop(self.files.swap_remove(place)),
            (false, _) => {}
        }
        Left::Closed
    }

    /// Whether a file that was [to be removed](Left::ToBeRemoved) still is: somebody may have
    /// opened it meanwhile, and closes it later. If it is, it is not in the list any more.
    pub fn may_be_removed(&mut self, number: u64) -> bool {
        let place = self.files.iter().position(|file| file.number == number && file.holders.is_empty());
        place.map(|place| self.files.swap_remove(place)).is_some()
    }

    /// A program that has the file at `path`, or one that is in the folder there, open.
    /// `None` if nobody has. Its name is empty if the file is about to be removed.
    pub fn who_has(&self, volume: u32, path: &str) -> Option<&str> {
        let file = self.files.iter().find(|file| file.volume == volume && is_at_or_in(&file.path, path))?;
        Some(name_of_one(file))
    }

    /// The program that the one with the number `asker` is to be told of if it cannot do what it
    /// wants with the thing at `path`: another one that keeps a part of it, else another
    /// one that has it open, else itself.
    pub fn who_is_in_the_way(&self, volume: u32, path: &str, asker: u32) -> Option<&str> {
        let files = || self.files.iter().filter(|file| file.volume == volume && is_at_or_in(&file.path, path));
        let others = || files().flat_map(|file| &file.holders).filter(|holder| holder.program != asker);
        let keeps = |holder: &&Holder| files().flat_map(|file| &file.parts).any(|part| part.program == holder.program);
        let other = others().find(keeps).or_else(|| others().next());
        other.map(|holder| holder.name.as_str()).or_else(|| self.who_has(volume, path))
    }

    /// A program that has any file on a volume open.
    pub fn who_is_on(&self, volume: u32) -> Option<&str> {
        self.files.iter().find(|file| file.volume == volume).map(name_of_one)
    }

    /// Keeps others from a part of a file, or, without `keep`, gives it back. What the
    /// program has kept there in another way it keeps in this one from now on. Fails with
    /// [`FsError::InUse`] if somebody else has some of it in a way that does not go together
    /// with this, and then nothing has changed.
    pub fn lock(
        &mut self,
        number: u64,
        program: u32,
        bytes: Range<u64>,
        keep: Option<Keep>,
    ) -> Result<(), LockError> {
        let file = self.files.iter_mut().find(|file| file.number == number).ok_or(LockError::InUse)?;
        if let Some(keep) = keep
            && file.parts.iter().any(|part| {
                part.program != program && overlap(&part.bytes, &bytes) && (keep, part.keep) != (Keep::Shared, Keep::Shared)
            })
        {
            return Err(LockError::InUse);
        }
        // One can be cut in two, and one is new.
        let mut parts = Vec::new();
        parts.try_reserve_exact(file.parts.len() + 2).map_err(|_| LockError::NoMemory)?;
        let mut new = keep.map(|keep| Part { program, bytes: bytes.clone(), keep });
        for part in &file.parts {
            // Neighbours that are kept in the same way become one with the new part.
            if let Some(new) = new.as_mut()
                && part.program == program
                && part.keep == new.keep
                && part.bytes.start <= new.bytes.end
                && new.bytes.start <= part.bytes.end
            {
                new.bytes = part.bytes.start.min(new.bytes.start)..part.bytes.end.max(new.bytes.end);
                continue;
            }
            if part.program != program || !overlap(&part.bytes, &bytes) {
                parts.push(part.clone());
                continue;
            }
            for rest in [part.bytes.start..bytes.start, bytes.end..part.bytes.end] {
                if rest.start < rest.end {
                    parts.push(Part { bytes: rest, ..part.clone() });
                }
            }
        }
        parts.extend(new);
        if parts.len() > file.parts.len() && parts.iter().filter(|part| part.program == program).count() > MOST_PARTS {
            return Err(LockError::TooMany);
        }
        file.parts = parts;
        Ok(())
    }

    /// Fails if another program than this one keeps some of these bytes of the file at
    /// `path` for itself, so that they cannot be read, or `writes`, not be written.
    pub fn ask(&self, volume: u32, path: &str, program: u32, bytes: Range<u64>, writes: bool) -> Result<(), FsError> {
        // Mostly nothing is open.
        let file = self.files.iter().find(|file| file.volume == volume && is_at(&file.path, path));
        let is_kept = file.is_some_and(|file| {
            file.parts.iter().any(|part| {
                part.program != program && overlap(&part.bytes, &bytes) && (writes || part.keep == Keep::Alone)
            })
        });
        if is_kept { Err(FsError::InUse) } else { Ok(()) }
    }

    /// Whether anybody keeps a part of any file.
    pub fn has_locks(&self) -> bool {
        self.files.iter().any(|file| !file.parts.is_empty())
    }
}

/// Why a part of a file cannot be kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    /// Somebody else has some of it.
    InUse,
    /// The program keeps [`MOST_PARTS`] of the file.
    TooMany,
    NoMemory,
}

/// Somebody who has the file open, by name.
fn name_of_one(file: &OpenFile) -> &str {
    file.holders.first().map_or("", |holder| &holder.name)
}

/// Whether two ranges have a byte in common.
fn overlap(one: &Range<u64>, other: &Range<u64>) -> bool {
    one.start < other.end && other.start < one.end
}

/// Whether two paths lead to the same place.
fn is_at(one: &str, other: &str) -> bool {
    let (mut one, mut other) = (path::components(one), path::components(other));
    loop {
        match (one.next(), other.next()) {
            (None, None) => return true,
            (Some(one), Some(other)) if names_equal(one, other) => {}
            _ => return false,
        }
    }
}

/// Whether the path `file` leads to `place`, or to something in the folder there.
fn is_at_or_in(file: &str, place: &str) -> bool {
    let mut file = path::components(file);
    path::components(place).all(|name| file.next().is_some_and(|there| names_equal(there, name)))
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::vec;

    use super::*;

    const ANNA: Program<'static> = Program { number: 7, name: "Anna's editor" };
    const BRUNO: Program<'static> = Program { number: 9, name: "Bruno's player" };

    #[test]
    fn an_open_file_and_the_folders_above_it_stay_where_they_are() {
        let mut open = OpenFiles::new();
        assert_eq!(open.who_has(0, "/"), None);
        let number = open.enter(0, "/Home/Notes/Today.txt", ANNA, false).unwrap();
        for path in ["/Home/Notes/Today.txt", "/home/notes/TODAY.TXT", "/Home/Notes", "/home", "/"] {
            assert_eq!(open.who_has(0, path), Some(ANNA.name), "{path}");
        }
        for path in ["/Home/Notes/Today.txt/x", "/Home/Notes/Today", "/Home/Note", "/Home/Notes/Tomorrow.txt", "/Homes"] {
            assert_eq!(open.who_has(0, path), None, "{path}");
        }
        assert_eq!(open.who_has(1, "/Home/Notes/Today.txt"), None);
        assert_eq!((open.who_is_on(0), open.who_is_on(1)), (Some(ANNA.name), None));

        // The same file for everybody, however it is written, until the last one closes it.
        assert_eq!(open.enter(0, "/HOME/notes/today.txt", BRUNO, false), Ok(number));
        assert_eq!(open.enter(0, "/Home/Notes/Today.txt", ANNA, false), Ok(number));
        assert_ne!(open.enter(1, "/Home/Notes/Today.txt", ANNA, false), Ok(number));
        assert_eq!(open.leave(number, ANNA.number), Left::Closed);
        assert_eq!(open.leave(number, BRUNO.number), Left::Closed);
        assert_eq!(open.who_has(0, "/Home"), Some(ANNA.name));
        assert_eq!(open.leave(number, ANNA.number), Left::Closed);
        assert_eq!((open.who_has(0, "/Home"), open.who_is_on(0)), (None, None));
        // Another time it is another file.
        assert_ne!(open.enter(0, "/Home/Notes/Today.txt", ANNA, false), Ok(number));
    }

    #[test]
    fn who_is_in_the_way_is_another_one_if_there_is_one() {
        let mut open = OpenFiles::new();
        let number = open.enter(0, "/Notes/Today.txt", ANNA, false).unwrap();
        // Nobody but the one who asks.
        assert_eq!(open.who_is_in_the_way(0, "/Notes", ANNA.number), Some(ANNA.name));
        assert_eq!(open.who_is_in_the_way(0, "/Other", ANNA.number), None);
        assert_eq!(open.enter(0, "/Notes/Today.txt", BRUNO, false), Ok(number));
        assert_eq!(open.who_is_in_the_way(0, "/Notes", ANNA.number), Some(BRUNO.name));
        assert_eq!(open.who_is_in_the_way(0, "/Notes", BRUNO.number), Some(ANNA.name));
        // Rather the one who keeps something for himself.
        let eve = Program { number: 11, name: "Eve's table" };
        assert_eq!(open.enter(0, "/Notes/Today.txt", eve, false), Ok(number));
        assert_eq!(open.lock(number, eve.number, 0..1, Some(Keep::Shared)), Ok(()));
        assert_eq!(open.who_is_in_the_way(0, "/Notes/Today.txt", ANNA.number), Some(eve.name));
        assert_eq!(open.who_is_in_the_way(0, "/Notes/Today.txt", eve.number), Some(ANNA.name));
    }

    #[test]
    fn what_is_removed_when_it_is_closed_goes_with_the_last_one() {
        let mut open = OpenFiles::new();
        let number = open.enter(0, "/tmp/x", ANNA, true).unwrap();
        assert_eq!(open.enter(0, "/tmp/x", BRUNO, false), Ok(number));
        assert_eq!(open.leave(number, ANNA.number), Left::Closed);
        assert_eq!(open.leave(number, BRUNO.number), Left::ToBeRemoved);
        // Nobody takes it away until that is done, and somebody can still open it.
        assert_eq!(open.who_has(0, "/tmp"), Some(""));
        assert_eq!(open.enter(0, "/tmp/x", BRUNO, false), Ok(number));
        assert!(!open.may_be_removed(number));
        assert_eq!(open.leave(number, BRUNO.number), Left::ToBeRemoved);
        assert!(open.may_be_removed(number) && !open.may_be_removed(number));
        assert_eq!(open.who_has(0, "/tmp"), None);
    }

    #[test]
    fn a_file_that_is_given_to_another_program_is_open_for_both() {
        let mut open = OpenFiles::new();
        let number = open.enter(0, "/tmp/x", ANNA, true).unwrap();
        assert_eq!(open.enter_too(number, BRUNO), Ok(()));
        assert_eq!(open.enter_too(number, BRUNO), Ok(()));
        assert_eq!(open.enter_too(number + 1, BRUNO), Err(FsError::NotFound));
        // What the second one keeps goes with him, and the file with whoever closes it last.
        assert_eq!(open.lock(number, BRUNO.number, 0..10, Some(Keep::Alone)), Ok(()));
        assert_eq!(open.ask(0, "/tmp/x", ANNA.number, 0..10, false), Err(FsError::InUse));
        assert_eq!(open.leave(number, ANNA.number), Left::Closed);
        assert_eq!(open.who_has(0, "/tmp/x"), Some(BRUNO.name));
        assert_eq!(open.leave(number, BRUNO.number), Left::Closed);
        assert!(open.has_locks());
        assert_eq!(open.leave(number, BRUNO.number), Left::ToBeRemoved);
        assert!(!open.has_locks());
    }

    #[test]
    fn a_part_is_kept_from_others_and_from_nobody_else() {
        let mut open = OpenFiles::new();
        let number = open.enter(0, "/base", ANNA, false).unwrap();
        open.enter(0, "/base", BRUNO, false).unwrap();
        let ask = |open: &OpenFiles, who: Program<'_>, bytes, writes| open.ask(0, "/BASE", who.number, bytes, writes);
        assert!(!open.has_locks());
        assert_eq!(open.lock(number, ANNA.number, 10..20, Some(Keep::Shared)), Ok(()));
        assert!(open.has_locks());
        assert_eq!(ask(&open, BRUNO, 0..100, false), Ok(()));
        assert_eq!(ask(&open, BRUNO, 19..100, true), Err(FsError::InUse));
        assert_eq!(ask(&open, BRUNO, 20..100, true), Ok(()));
        assert_eq!(ask(&open, ANNA, 0..100, true), Ok(()));
        assert_eq!(open.lock(number, BRUNO.number, 0..15, Some(Keep::Shared)), Ok(()));
        // As long as somebody else has some of it nobody has it alone.
        for who in [ANNA, BRUNO] {
            assert_eq!(open.lock(number, who.number, 0..100, Some(Keep::Alone)), Err(LockError::InUse));
        }
        assert_eq!(open.lock(number, BRUNO.number, 0..100, None), Ok(()));
        assert_eq!(open.lock(number, ANNA.number, 12..14, Some(Keep::Alone)), Ok(()));
        assert_eq!(ask(&open, BRUNO, 10..12, false), Ok(()));
        assert_eq!(ask(&open, BRUNO, 13..14, false), Err(FsError::InUse));
        assert_eq!(open.lock(number, BRUNO.number, 13..14, Some(Keep::Shared)), Err(LockError::InUse));
        assert_eq!(open.lock(number, BRUNO.number, 14..u64::MAX, Some(Keep::Shared)), Ok(()));
        // To close it once more than it was opened again changes nothing for the others.
        open.enter(0, "/base", ANNA, false).unwrap();
        open.leave(number, ANNA.number);
        assert_eq!(ask(&open, BRUNO, 13..14, false), Err(FsError::InUse));
        open.leave(number, ANNA.number);
        assert_eq!(ask(&open, BRUNO, 0..14, true), Ok(()));
        assert_eq!(open.ask(0, "/another", BRUNO.number, 0..100, true), Ok(()));
    }

    #[test]
    fn so_many_parts_and_no_more() {
        let mut open = OpenFiles::new();
        let number = open.enter(0, "/base", ANNA, false).unwrap();
        for part in 0..MOST_PARTS as u64 {
            assert_eq!(open.lock(number, ANNA.number, part * 2..part * 2 + 1, Some(Keep::Shared)), Ok(()));
        }
        assert_eq!(open.lock(number, ANNA.number, 5000..5001, Some(Keep::Shared)), Err(LockError::TooMany));
        // What takes no more room goes on: a part becomes longer, and all become one.
        assert_eq!(open.lock(number, ANNA.number, 1..2, Some(Keep::Shared)), Ok(()));
        assert_eq!(open.lock(number, ANNA.number, 0..5000, Some(Keep::Alone)), Ok(()));
        assert_eq!(open.files[0].parts, vec![Part { program: ANNA.number, bytes: 0..5000, keep: Keep::Alone }]);
    }

    /// Held against a list with an entry for each byte.
    #[test]
    fn random_locks_are_what_they_are_byte_by_byte() {
        const BYTES: usize = 24;
        let mut state = 1u64;
        let mut dice = |below: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % below
        };
        for round in 0..300 {
            let mut open = OpenFiles::new();
            let mut model = [[None; BYTES]; 3];
            let mut number = 0;
            for program in 0..3 {
                number = open.enter(0, "/base", Program { number: program, name: "" }, false).unwrap();
            }
            for step in 0..60 {
                let (program, one, other) = (dice(3) as usize, dice(BYTES as u64), dice(BYTES as u64));
                let bytes = one.min(other)..one.max(other) + 1;
                let keep = [None, Some(Keep::Shared), Some(Keep::Alone)][dice(3) as usize];
                let what = format!("round {round}, step {step}: {program} {bytes:?} {keep:?}");
                let range = bytes.start as usize..bytes.end as usize;
                let is_free = |keep: Keep| {
                    model.iter().enumerate().filter(|(other, _)| *other != program).all(|(_, parts)| {
                        let theirs = parts[range.clone()].iter().flatten();
                        theirs.copied().all(|theirs| (keep, theirs) == (Keep::Shared, Keep::Shared))
                    })
                };
                let expected = if keep.is_none_or(is_free) { Ok(()) } else { Err(LockError::InUse) };
                assert_eq!(open.lock(number, program as u32, bytes.clone(), keep), expected, "{what}");
                if expected.is_ok() {
                    model[program][range].fill(keep);
                }
                for (program, at) in (0..3).flat_map(|program| (0..BYTES).map(move |at| (program, at))) {
                    let others = |least: Keep| {
                        let mut others = model.iter().enumerate().filter(|(other, _)| *other != program);
                        others.any(|(_, parts)| parts[at].is_some_and(|keep| keep == least || keep == Keep::Alone))
                    };
                    let ask = |writes| open.ask(0, "/base", program as u32, at as u64..at as u64 + 1, writes);
                    assert_eq!(ask(false).is_err(), others(Keep::Alone), "{what}, read {at}");
                    assert_eq!(ask(true).is_err(), others(Keep::Shared), "{what}, write {at}");
                }
                // No two parts of one program lie on each other or could be one.
                let parts = &open.files[0].parts;
                for (index, one) in parts.iter().enumerate() {
                    assert!(one.bytes.start < one.bytes.end, "{what}");
                    for other in parts[index + 1..].iter().filter(|other| other.program == one.program) {
                        assert!(!overlap(&one.bytes, &other.bytes), "{what}");
                        let touch = one.bytes.start == other.bytes.end || one.bytes.end == other.bytes.start;
                        assert!(!touch || one.keep != other.keep, "{what}");
                    }
                }
            }
        }
    }
}
