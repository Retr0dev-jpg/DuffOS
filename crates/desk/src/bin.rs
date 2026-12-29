//! The Recycle Bin: what was deleted waits here until it is brought back
//! or removed for good.
//!
//! The bin is a folder, [`FOLDER`]. Each thing that is deleted gets the
//! next free number `n`, a record and a folder of its own:
//!
//! ```text
//! /System/Recycle/7.txt            the record: where it was, when it went
//! /System/Recycle/7/letter.txt     the thing itself, moved, not copied
//! ```
//!
//! A folder for each thing: two things of one name never meet, and whoever
//! looks into the bin at the prompt finds every file under its own name.
//! The record is a few lines of text:
//!
//! ```text
//! DuffOS recycle 1
//! from = /Home/Documents/letter.txt
//! when = 2026-12-08 14:03:22
//! ```
//!
//! Nothing is written down beside that, and nothing needs to be. Every
//! step of every operation can be the last one before the power goes, and
//! what it leaves says by itself what it is:
//!
//! | | Steps | A cut leaves |
//! |---|---|---|
//! | [`put`] | make folder `n`; write the record; move the thing in | the thing still at its place; a record and an empty folder |
//! | [`restore`] | make the folders of the old place where they are gone; move the thing back; remove the record; remove folder `n` | the thing at its old place; a record and an empty folder |
//! | [`remove`], [`empty`] | remove what the folder holds; remove the folder; remove the record | a thing that is partly gone and still listed |
//!
//! Three rules read such leftovers ([`list`]) and take them away
//! ([`tidy`]): a record with nothing in its folder is removed with the
//! folder; a folder that holds something but has no record that can be
//! read is kept, and what it holds is listed without a past (it comes back
//! to [`HOME`]); an empty folder without a record is removed. Nothing that
//! was deleted is ever removed for want of a record.
//!
//! The volume is reached through [`Files`], so all of this runs on the
//! build machine, on a volume in memory, with the power going after every
//! single step.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_explorer::ops::{self, Halt};
use duffos_explorer::{Files, names};
use duffos_fs::{FsError, Metadata, Timestamp, WriteMode, path};
use duffos_lang::tr;

use crate::standard;

/// The folder that is the bin.
pub const FOLDER: &str = standard::BIN;
/// The first line of every record.
pub const SIGNATURE: &str = "DuffOS recycle 1";
/// Where a thing comes back to whose record cannot be read.
pub const HOME: &str = "/Home";
/// The folders at the top of the volume whose things never go to the bin:
/// what the system is made of, the bin itself among it, and the programs
/// that were installed. And what is on another volume: a thing is moved into
/// the bin, which nothing is from one volume to another without a copy of all
/// of it, and the room of this volume is not for what is deleted on that one.
pub const NEVER: [&str; 3] = ["System", "Apps", path::VOLUMES];

/// What the name of a record ends with.
const RECORD_ENDING: &str = ".txt";
/// A file that is longer than this is no record.
const MAX_RECORD_BYTES: u64 = 4096;
/// How often another number is taken when the one that was free is not
/// free any more, because another program was quicker.
const TRIES: u32 = 32;

/// Why something could not be done with the bin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// What lies there never goes to the bin: see [`takes`].
    Never,
    /// Something with the name of the thing is at the place it would come
    /// back to.
    Taken,
    /// The disk refused.
    Disk(FsError),
}

impl From<FsError> for Trouble {
    fn from(error: FsError) -> Self {
        Trouble::Disk(error)
    }
}

/// What the record of a thing says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The path the thing had before it was deleted.
    pub from: String,
    /// When it was deleted.
    pub when: Timestamp,
}

impl Record {
    /// The record as the text of its file.
    pub fn text(&self) -> String {
        let when = self.when;
        format!(
            "{SIGNATURE}\nfrom = {}\nwhen = {:04}-{:02}-{:02} {:02}:{:02}:{:02}\n",
            self.from, when.year, when.month, when.day, when.hour, when.minute, when.second
        )
    }

    /// Reads a record. `None` for a text that is none: one that does not
    /// begin with [`SIGNATURE`], does not say where the thing was and when
    /// it went, says one of them twice, or was not written to the end of
    /// its last line. Lines that are empty or begin with `#` say nothing,
    /// and a line with a word this version does not know is passed over.
    pub fn read(text: &str) -> Option<Record> {
        if !text.ends_with('\n') {
            return None;
        }
        let mut lines = text.lines();
        if lines.next()?.trim_end() != SIGNATURE {
            return None;
        }
        let (mut from, mut when) = (None, None);
        for line in lines {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (word, value) = line.split_once('=')?;
            let value = value.trim();
            match word.trim() {
                "from" if from.is_none() => from = Some(place(value)?),
                "when" if when.is_none() => when = Some(moment(value)?),
                "from" | "when" => return None,
                _ => {}
            }
        }
        Some(Record {
            from: from?,
            when: when?,
        })
    }
}

/// The path a record names: from the top of the volume, and of a thing
/// that has a name.
fn place(value: &str) -> Option<String> {
    if !value.starts_with(path::SEPARATOR) {
        return None;
    }
    let from = path::normalize(path::ROOT, value);
    path::file_name(&from)?;
    Some(from)
}

/// The moment a record names: `2026-12-08 14:03:22`.
fn moment(value: &str) -> Option<Timestamp> {
    let (date, time) = value.split_once(' ')?;
    let mut date = date.split('-');
    let mut time = time.trim().split(':');
    let stamp = Timestamp {
        year: date.next()?.parse().ok()?,
        month: date.next()?.parse().ok()?,
        day: date.next()?.parse().ok()?,
        hour: time.next()?.parse().ok()?,
        minute: time.next()?.parse().ok()?,
        second: time.next()?.parse().ok()?,
    };
    let sound = date.next().is_none()
        && time.next().is_none()
        && (1..=12).contains(&stamp.month)
        && (1..=31).contains(&stamp.day)
        && stamp.hour < 24
        && stamp.minute < 60
        && stamp.second < 60;
    sound.then_some(stamp)
}

/// A thing in the bin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    /// The number of the folder it lies in.
    pub number: u32,
    /// What it is called.
    pub name: String,
    pub is_dir: bool,
    /// The size of a file in bytes; zero for a folder.
    pub size: u64,
    /// The path it had before it was deleted. `None` for a thing without
    /// a record that can be read.
    pub from: Option<String>,
    /// When it was deleted, if a record says so.
    pub when: Option<Timestamp>,
}

impl Thing {
    /// Where it lies now.
    pub fn path(&self) -> String {
        path::join(&folder_of(self.number), &self.name)
    }

    /// The folder it was in, and comes back to.
    pub fn home(&self) -> &str {
        match &self.from {
            Some(from) => path::parent(from),
            None => HOME,
        }
    }

    /// What it is called in a list of the bin, where two things may have
    /// one name: its number and its name, which is also where it lies
    /// from the folder of the bin on.
    pub fn entry(&self) -> String {
        format!("{}{}{}", self.number, path::SEPARATOR, self.name)
    }
}

/// The folder of the thing with this number.
fn folder_of(number: u32) -> String {
    path::join(FOLDER, &format!("{number}"))
}

/// The file of the record with this number.
fn record_of(number: u32) -> String {
    path::join(FOLDER, &format!("{number}{RECORD_ENDING}"))
}

/// The number a folder of the bin stands for, if its name is one.
fn number_of(name: &str) -> Option<u32> {
    let plain = !name.is_empty() && !name.starts_with('0') && name.bytes().all(|byte| byte.is_ascii_digit());
    if plain { name.parse().ok() } else { None }
}

/// The number a file of the bin is the record of, if its name is that of
/// a record.
fn number_of_record(name: &str) -> Option<u32> {
    let cut = name.len().checked_sub(RECORD_ENDING.len())?;
    if !name.is_char_boundary(cut) || !name[cut..].eq_ignore_ascii_case(RECORD_ENDING) {
        return None;
    }
    number_of(&name[..cut])
}

/// Whether a thing at this path goes to the bin when it is deleted. What
/// lies in one of the folders [`NEVER`] does not, nor do those folders or
/// the top of the volume: deleting there is final.
pub fn takes(target: &str) -> bool {
    let target = path::normalize(path::ROOT, target);
    match path::components(&target).next() {
        Some(top) => !NEVER.iter().any(|never| top.eq_ignore_ascii_case(never)),
        None => false,
    }
}

/// What the bin has under one number.
struct Slot {
    number: u32,
    /// Whether there is a file for the record, whatever it holds.
    has_record: bool,
    /// What the record says, if it can be read.
    record: Option<Record>,
    has_folder: bool,
    /// What the folder holds.
    held: Vec<Metadata>,
}

/// The text of a small file. `None` if it cannot be read, or is no text.
fn text_of(files: &mut dyn Files, file: &str, size: u64) -> Option<String> {
    if size > MAX_RECORD_BYTES {
        return None;
    }
    let mut bytes = vec![0u8; size as usize];
    let mut done = 0;
    while done < bytes.len() {
        match files.read_at(file, done as u64, &mut bytes[done..]) {
            Ok(0) | Err(_) => return None,
            Ok(count) => done += count,
        }
    }
    String::from_utf8(bytes).ok()
}

/// Everything in the bin, number by number. What lies in the folder of
/// the bin and has no number in its name is nobody's: it is passed over.
/// `looks_into` hears of each folder besides [`FOLDER`] before it is looked
/// into.
fn survey(files: &mut dyn Files, looks_into: &mut dyn FnMut(&str)) -> Result<Vec<Slot>, FsError> {
    let entries = match files.list(FOLDER) {
        Ok(entries) => entries,
        // A bin that was never needed.
        Err(FsError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut slots: Vec<Slot> = Vec::new();
    for entry in entries {
        let number = if entry.is_dir { number_of(&entry.name) } else { number_of_record(&entry.name) };
        let Some(number) = number else {
            continue;
        };
        let at = match slots.iter().position(|slot| slot.number == number) {
            Some(at) => at,
            None => {
                slots.push(Slot {
                    number,
                    has_record: false,
                    record: None,
                    has_folder: false,
                    held: Vec::new(),
                });
                slots.len() - 1
            }
        };
        if entry.is_dir {
            slots[at].has_folder = true;
            let folder = folder_of(number);
            looks_into(&folder);
            slots[at].held = files.list(&folder)?;
        } else {
            slots[at].has_record = true;
            slots[at].record = text_of(files, &record_of(number), entry.size).and_then(|text| Record::read(&text));
        }
    }
    slots.sort_by_key(|slot| slot.number);
    Ok(slots)
}

/// What is in the bin, the thing that was deleted first at the front.
/// Reads by the three rules and changes nothing: a record with nothing in
/// its folder shows nothing, and what lies in a folder without a record
/// that can be read is listed without a past.
pub fn list(files: &mut dyn Files) -> Result<Vec<Thing>, FsError> {
    list_and_follow(files, &mut |_| {})
}

/// The same for whoever follows the bin. `looks_into` hears of each folder
/// besides [`FOLDER`] before it is looked into: something can come into it
/// while the bin itself stays as it is.
pub fn list_and_follow(files: &mut dyn Files, looks_into: &mut dyn FnMut(&str)) -> Result<Vec<Thing>, FsError> {
    let mut things = Vec::new();
    for slot in survey(files, looks_into)? {
        for held in slot.held {
            // A folder holds one thing, the one the record is about. What
            // somebody put beside it is listed with it, and comes back to
            // the same folder under its own name.
            let from = slot.record.as_ref().map(|record| path::join(path::parent(&record.from), &held.name));
            things.push(Thing {
                number: slot.number,
                name: held.name,
                is_dir: held.is_dir,
                size: held.size,
                from,
                when: slot.record.as_ref().map(|record| record.when),
            });
        }
    }
    Ok(things)
}

/// Whether there is anything in the bin: for its picture. Reads no
/// record. For `looks_into` see [`list_and_follow`].
pub fn holds(files: &mut dyn Files, looks_into: &mut dyn FnMut(&str)) -> bool {
    let Ok(entries) = files.list(FOLDER) else {
        return false;
    };
    entries.iter().filter(|entry| entry.is_dir).filter_map(|entry| number_of(&entry.name)).any(|number| {
        let folder = folder_of(number);
        looks_into(&folder);
        files.list(&folder).is_ok_and(|held| !held.is_empty())
    })
}

/// What tidying the bin found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tidied {
    /// Records with nothing in their folder: removed, with the folder.
    pub records: u32,
    /// Empty folders without a record: removed.
    pub folders: u32,
    /// Things without a record that can be read: kept.
    pub strays: u32,
}

impl Tidied {
    /// What was found, in words for the log; `None` if the bin was in
    /// order.
    pub fn said(&self) -> Option<String> {
        let count = |number: u32, one: &str, many: &str| match number {
            0 => None,
            1 => Some(format!("1 {one}")),
            more => Some(format!("{more} {many}")),
        };
        let parts: Vec<String> = [
            count(self.records, "record with nothing to it removed", "records with nothing to them removed"),
            count(self.folders, "empty folder removed", "empty folders removed"),
            count(self.strays, "thing without a record kept", "things without a record kept"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() { None } else { Some(parts.join(", ")) }
    }
}

/// Takes away what a cut left in the bin, by the three rules. A folder
/// goes before its record: should something have come into it in the
/// meantime, the folder stays, and so does the record that is about it.
pub fn tidy(files: &mut dyn Files) -> Result<Tidied, FsError> {
    let mut tidied = Tidied::default();
    for slot in survey(files, &mut |_| {})? {
        if !slot.held.is_empty() {
            if slot.record.is_none() {
                tidied.strays += slot.held.len() as u32;
            }
            continue;
        }
        if slot.has_folder && files.remove(&folder_of(slot.number)).is_err() {
            continue;
        }
        if !slot.has_record {
            tidied.folders += 1;
        } else if files.remove(&record_of(slot.number)).is_ok() {
            tidied.records += 1;
        }
    }
    Ok(tidied)
}

/// Makes the folder `folder` and the ones it lies in, where they are not
/// there.
fn make_folders(files: &mut dyn Files, folder: &str) -> Result<(), FsError> {
    let mut at = String::from(path::ROOT);
    for part in path::components(folder) {
        at = path::join(&at, part);
        match files.metadata(&at) {
            Ok(found) if found.is_dir => {}
            Ok(_) => return Err(FsError::NotAFolder),
            Err(FsError::NotFound) => match files.create_dir(&at) {
                // Another program made it in the meantime.
                Ok(()) | Err(FsError::AlreadyExists) => {}
                Err(error) => return Err(error),
            },
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The number behind the highest one the bin has in use.
fn next_number(files: &mut dyn Files) -> Result<u32, FsError> {
    let highest = files
        .list(FOLDER)?
        .iter()
        .filter_map(|entry| if entry.is_dir { number_of(&entry.name) } else { number_of_record(&entry.name) })
        .max();
    Ok(highest.map_or(1, |highest| highest.saturating_add(1)))
}

/// Puts the file or the folder at `target` into the bin: `now` is the
/// time for its record. Returns the thing as the bin lists it.
///
/// The folder with the number is made first, and making it is what takes
/// the number: of two programs that delete at one moment, one finds the
/// folder there and takes the next number. If the thing cannot be moved
/// in, what was made for it is taken away again; a volume that has no room
/// for the folder and the record says so, with an error that is
/// [`FsError::is_full`].
pub fn put(files: &mut dyn Files, target: &str, now: Timestamp) -> Result<Thing, Trouble> {
    let target = path::normalize(path::ROOT, target);
    if !takes(&target) {
        return Err(Trouble::Never);
    }
    let found = files.metadata(&target)?;
    // The path with the name as the disk spells it.
    let from = path::join(path::parent(&target), &found.name);
    make_folders(files, FOLDER)?;
    let mut number = next_number(files)?;
    for _ in 0..TRIES {
        let folder = folder_of(number);
        match files.create_dir(&folder) {
            Ok(()) => {}
            Err(FsError::AlreadyExists) => {
                number = number.saturating_add(1);
                continue;
            }
            Err(error) => return Err(error.into()),
        }
        let record = Record {
            from: from.clone(),
            when: now,
        };
        let moved = files
            .write(&record_of(number), record.text().as_bytes(), WriteMode::Replace)
            .and_then(|()| files.rename(&target, &path::join(&folder, &found.name)));
        match moved {
            Ok(()) => {
                return Ok(Thing {
                    number,
                    name: found.name,
                    is_dir: found.is_dir,
                    size: found.size,
                    from: Some(from),
                    when: Some(now),
                });
            }
            Err(error) => {
                // Nothing of it stays in the bin.
                let _ = files.remove(&record_of(number));
                let _ = files.remove(&folder);
                // The folder was taken away under this: whoever tidied
                // the bin took it for a leftover. Once more, then.
                if error == FsError::NotFound && ops::exists(files, &target) {
                    number = number.saturating_add(1);
                    continue;
                }
                return Err(error.into());
            }
        }
    }
    Err(Trouble::Disk(FsError::AlreadyExists))
}

/// Takes the record and the folder of a number away, once the folder
/// holds nothing: `record_first` says which of the two goes first.
fn clear(files: &mut dyn Files, number: u32, record_first: bool) {
    let folder = folder_of(number);
    if !files.list(&folder).is_ok_and(|held| held.is_empty()) {
        return;
    }
    if record_first {
        let _ = files.remove(&record_of(number));
        let _ = files.remove(&folder);
    } else {
        let _ = files.remove(&folder);
        let _ = files.remove(&record_of(number));
    }
}

/// The name a thing gets when it comes back beside something that has
/// its name: "letter - restored.txt", and with a number after that.
pub fn name_beside(files: &mut dyn Files, thing: &Thing) -> Result<String, FsError> {
    let wanted = path::join(thing.home(), &names::restored(&thing.name, &mut |_| false));
    let free = ops::free_path(files, &wanted)?;
    Ok(path::file_name(&free).unwrap_or_default().into())
}

/// Brings a thing back to the folder it was in, which is made again if it
/// is gone, with the folders it lay in. Returns the path the thing has
/// then.
///
/// If something with its name is there, nothing is done and the answer is
/// [`Trouble::Taken`], unless `keep_both` says to bring it back beside
/// the other one: then it gets "- restored" in its name.
pub fn restore(files: &mut dyn Files, thing: &Thing, keep_both: bool) -> Result<String, Trouble> {
    let home = String::from(thing.home());
    let lies = thing.path();
    files.metadata(&lies)?;
    let mut name = thing.name.clone();
    let taken = match files.metadata(&path::join(&home, &name)) {
        Ok(_) => true,
        // The folder is gone, or a file has the name of a folder on the
        // way to it: making the folders says which.
        Err(FsError::NotFound | FsError::NotAFolder) => false,
        Err(error) => return Err(error.into()),
    };
    if taken {
        if !keep_both {
            return Err(Trouble::Taken);
        }
        name = name_beside(files, thing)?;
    }
    make_folders(files, &home)?;
    let back = path::join(&home, &name);
    files.rename(&lies, &back)?;
    clear(files, thing.number, true);
    Ok(back)
}

/// Removes a thing in the bin for good, with everything it holds. `go_on`
/// is asked now and then whether to continue; what is gone by then stays
/// gone, and the rest is still listed.
pub fn remove(files: &mut dyn Files, thing: &Thing, go_on: &mut dyn FnMut() -> bool) -> Result<(), Halt> {
    ops::remove(files, &thing.path(), go_on)?;
    clear(files, thing.number, false);
    Ok(())
}

/// How emptying the bin went.
#[derive(Debug, PartialEq, Eq)]
pub struct Emptied {
    /// How many things are gone.
    pub gone: u32,
    /// The name of the thing that stopped it, and why; `None` if the bin
    /// is empty. The things behind that one are still in the bin.
    pub halt: Option<(String, Halt)>,
}

/// Removes everything in the bin for good, and what a cut may have left
/// there with it.
pub fn empty(files: &mut dyn Files, go_on: &mut dyn FnMut() -> bool) -> Emptied {
    let mut emptied = Emptied { gone: 0, halt: None };
    let things = match list(files) {
        Ok(things) => things,
        Err(error) => {
            emptied.halt = Some((String::from(tr("Recycle Bin")), Halt::Error(error)));
            return emptied;
        }
    };
    for thing in things {
        let removed = if go_on() { remove(files, &thing, go_on) } else { Err(Halt::Stopped) };
        match removed {
            Ok(()) => emptied.gone += 1,
            Err(halt) => {
                emptied.halt = Some((thing.name, halt));
                return emptied;
            }
        }
    }
    let _ = tidy(files);
    emptied
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use duffos_fs::FileSystem;
    use duffos_fs::block::{BlockError, MemoryDisk, SECTOR_SIZE};
    use duffos_fs::fat32::Fat32;

    use super::*;

    type Disk = Fat32<MemoryDisk>;

    const NOON: Timestamp = Timestamp {
        year: 2026,
        month: 12,
        day: 8,
        hour: 12,
        minute: 0,
        second: 0,
    };

    /// A moment some minutes after noon.
    fn at(minute: u8) -> Timestamp {
        Timestamp { minute, ..NOON }
    }

    fn clock() -> Timestamp {
        NOON
    }

    /// A volume with a few things on it, and a bin that was never needed.
    fn disk() -> Disk {
        // Just large enough to count as FAT32 with clusters of 512 bytes.
        let mut image = vec![0u8; 72 * 1024 * SECTOR_SIZE];
        let options = fatfs::FormatVolumeOptions::new()
            .fat_type(fatfs::FatType::Fat32)
            .bytes_per_cluster(512);
        fatfs::format_volume(Cursor::new(&mut image[..]), options).unwrap();
        let mut disk = Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap();
        for folder in ["/System", "/Apps", "/Home", "/Home/Documents", "/Home/Work", "/Home/Work/old", "/Home/Work/old/deep"] {
            FileSystem::create_dir(&mut disk, folder).unwrap();
        }
        for (file, text) in [
            ("/Home/Documents/letter.txt", "Dear all"),
            ("/Home/letter.txt", "Another letter"),
            ("/Home/Work/plan.txt", "The plan"),
            ("/Home/Work/old/a.txt", "a"),
            ("/Home/Work/old/b.txt", "bb"),
            ("/Home/Work/old/deep/c.txt", "ccc"),
            ("/System/kernel.txt", "not yours"),
            ("/Apps/clock.txt", "tick"),
        ] {
            write(&mut disk, file, text);
        }
        disk
    }

    fn write(disk: &mut Disk, file: &str, text: &str) {
        FileSystem::write(disk, file, text.as_bytes(), WriteMode::Replace).unwrap();
    }

    fn read(disk: &mut Disk, file: &str) -> String {
        let size = FileSystem::metadata(disk, file).unwrap().size;
        text_of(disk, file, size).unwrap()
    }

    fn there(disk: &mut Disk, target: &str) -> bool {
        FileSystem::metadata(disk, target).is_ok()
    }

    /// The names of what a folder holds, in the order of the names; none
    /// for a folder that is not there.
    fn names_in(disk: &mut Disk, folder: &str) -> Vec<String> {
        let held = match FileSystem::list(disk, folder) {
            Err(FsError::NotFound) => Vec::new(),
            held => held.unwrap(),
        };
        let mut names: Vec<String> = held.into_iter().map(|entry| entry.name).collect();
        names.sort();
        names
    }

    /// A volume on which the power goes after a number of steps: every
    /// change behind them fails, as do the ones that are tried afterwards.
    struct Cut<'a> {
        disk: &'a mut Disk,
        /// The steps that still go through; `None` for all of them.
        left: Option<usize>,
        /// The steps that were asked for.
        steps: usize,
    }

    impl<'a> Cut<'a> {
        fn after(disk: &'a mut Disk, left: Option<usize>) -> Self {
            Cut { disk, left, steps: 0 }
        }

        fn step(&mut self) -> Result<(), FsError> {
            self.steps += 1;
            match &mut self.left {
                Some(0) => Err(FsError::Disk(BlockError::DeviceError)),
                Some(left) => {
                    *left -= 1;
                    Ok(())
                }
                None => Ok(()),
            }
        }
    }

    impl Files for Cut<'_> {
        fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
            FileSystem::list(self.disk, path)
        }

        fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
            FileSystem::metadata(self.disk, path)
        }

        fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
            FileSystem::read_at(self.disk, path, offset, buffer)
        }

        fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
            self.step()?;
            FileSystem::write(self.disk, path, data, mode)
        }

        fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
            self.step()?;
            FileSystem::create_dir(self.disk, path)
        }

        fn remove(&mut self, path: &str) -> Result<(), FsError> {
            self.step()?;
            FileSystem::remove(self.disk, path)
        }

        fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
            self.step()?;
            FileSystem::rename(self.disk, from, to)
        }

        fn sync(&mut self, _: &str) -> Result<(), FsError> {
            FileSystem::sync(self.disk)
        }
    }

    /// Runs `work` on a fresh volume that `ready` has prepared, once to
    /// count its steps and then once for every number of steps the power
    /// may last, and hands each volume to `check` after the next start
    /// has tidied the bin: with the number of steps that went through.
    fn cut_everywhere(ready: &dyn Fn(&mut Disk), work: &dyn Fn(&mut Cut<'_>), check: &dyn Fn(&mut Disk, usize)) {
        let mut whole = disk();
        ready(&mut whole);
        let mut counted = Cut::after(&mut whole, None);
        work(&mut counted);
        let steps = counted.steps;
        assert!(steps >= 3, "an operation of {steps} steps");
        for lasted in 0..=steps {
            let mut disk = disk();
            ready(&mut disk);
            work(&mut Cut::after(&mut disk, Some(lasted)));
            tidy(&mut disk).unwrap();
            check(&mut disk, lasted);
        }
    }

    /// What lies in the folder of the bin: nothing but a folder and a
    /// record for each thing that is listed.
    fn assert_no_leftovers(disk: &mut Disk) {
        let mut wanted: Vec<String> = Vec::new();
        for thing in list(disk).unwrap() {
            wanted.push(format!("{}", thing.number));
            if thing.from.is_some() {
                wanted.push(format!("{}.txt", thing.number));
            }
        }
        wanted.sort();
        wanted.dedup();
        assert_eq!(names_in(disk, FOLDER), wanted);
    }

    #[test]
    fn the_place_of_the_explorer_is_this_folder() {
        assert_eq!(duffos_explorer::Place::Bin.path(), FOLDER);
        assert_eq!(duffos_explorer::title_of(FOLDER), "Recycle Bin");
        assert!(!takes(FOLDER));
    }

    #[test]
    fn a_record_is_written_and_read_back() {
        let record = Record {
            from: String::from("/Home/Documents/letter.txt"),
            when: Timestamp {
                year: 2026,
                month: 12,
                day: 8,
                hour: 14,
                minute: 3,
                second: 22,
            },
        };
        let text = record.text();
        assert_eq!(text, "DuffOS recycle 1\nfrom = /Home/Documents/letter.txt\nwhen = 2026-12-08 14:03:22\n");
        assert_eq!(Record::read(&text), Some(record.clone()));
        // Lines that end the other way, lines that say nothing, a word of
        // a later version, and the two lines the other way around.
        let other = "DuffOS recycle 1\r\n# by hand\r\n\r\nsize = 12\r\nwhen = 2026-12-08 14:03:22\r\nfrom=/Home/Documents/letter.txt\r\n";
        assert_eq!(Record::read(other), Some(record));
        // A name with spaces and an equals sign in it.
        let odd = "DuffOS recycle 1\nfrom = /Home/a = b/my file.txt\nwhen = 2026-01-02 03:04:05\n";
        assert_eq!(Record::read(odd).unwrap().from, "/Home/a = b/my file.txt");
    }

    #[test]
    fn a_text_that_is_no_record_is_none() {
        let good = "DuffOS recycle 1\nfrom = /Home/letter.txt\nwhen = 2026-12-08 14:03:22\n";
        assert!(Record::read(good).is_some());
        // Cut at every place: no part of a record is one.
        for length in 0..good.len() {
            assert_eq!(Record::read(&good[..length]), None, "cut after {length} bytes");
        }
        for none in [
            "",
            "\n",
            "Something else\nfrom = /Home/letter.txt\nwhen = 2026-12-08 14:03:22\n",
            "DuffOS recycle 2\nfrom = /Home/letter.txt\nwhen = 2026-12-08 14:03:22\n",
            "DuffOS recycle 1\nwhen = 2026-12-08 14:03:22\n",
            "DuffOS recycle 1\nfrom = /Home/letter.txt\n",
            "DuffOS recycle 1\nfrom = Home/letter.txt\nwhen = 2026-12-08 14:03:22\n",
            "DuffOS recycle 1\nfrom = /\nwhen = 2026-12-08 14:03:22\n",
            "DuffOS recycle 1\nfrom = /Home/a.txt\nfrom = /Home/b.txt\nwhen = 2026-12-08 14:03:22\n",
            "DuffOS recycle 1\nfrom = /Home/letter.txt\nwhen = 2026-13-08 14:03:22\n",
            "DuffOS recycle 1\nfrom = /Home/letter.txt\nwhen = 2026-12-08 24:03:22\n",
            "DuffOS recycle 1\nfrom = /Home/letter.txt\nwhen = 2026-12-08\n",
            "DuffOS recycle 1\nfrom = /Home/letter.txt\nwhen = yesterday at noon\n",
            "DuffOS recycle 1\nfrom = /Home/letter.txt\nwhen = 2026-12-08 14:03:22:01\n",
            "DuffOS recycle 1\nfrom = /Home/letter.txt\nsomething\nwhen = 2026-12-08 14:03:22\n",
        ] {
            assert_eq!(Record::read(none), None, "{none:?}");
        }
    }

    #[test]
    fn what_never_goes_to_the_bin() {
        for kept in ["/Home/letter.txt", "/Home", "/readme.txt", "/tmp/a/b", "/Systems/x", "/Home/System/x"] {
            assert!(takes(kept), "{kept}");
        }
        for never in ["/", "/System", "/System/Recycle", "/System/Recycle/3/letter.txt", "/system/apps/x.app", "/Apps/Clock", "/APPS", "/Home/../System/x"] {
            assert!(!takes(never), "{never}");
        }
        // The bin is on the volume of the system, and what is on another one stays there.
        for elsewhere in ["/Volumes", "/Volumes/STICK", "/Volumes/STICK/letter.txt", "/volumes/STICK/Home/a.txt"] {
            assert!(!takes(elsewhere), "{elsewhere}");
        }
        assert!(takes("/Home/Volumes/letter.txt"));
        let mut disk = disk();
        assert_eq!(put(&mut disk, "/System/kernel.txt", NOON), Err(Trouble::Never));
        assert_eq!(put(&mut disk, "/Apps/clock.txt", NOON), Err(Trouble::Never));
        assert!(there(&mut disk, "/System/kernel.txt"));
        // The bin was not even made for it.
        assert!(!there(&mut disk, FOLDER));
        assert_eq!(list(&mut disk), Ok(Vec::new()));
        assert!(!holds(&mut disk, &mut |_| {}));
        assert_eq!(tidy(&mut disk), Ok(Tidied::default()));
    }

    #[test]
    fn a_file_is_put_in_with_its_record() {
        let mut disk = disk();
        let thing = put(&mut disk, "/Home/Documents/letter.txt", at(3)).unwrap();
        assert_eq!(
            thing,
            Thing {
                number: 1,
                name: String::from("letter.txt"),
                is_dir: false,
                size: 8,
                from: Some(String::from("/Home/Documents/letter.txt")),
                when: Some(at(3)),
            }
        );
        assert_eq!(thing.path(), "/System/Recycle/1/letter.txt");
        assert_eq!(thing.home(), "/Home/Documents");
        assert_eq!(thing.entry(), "1/letter.txt");
        assert!(!there(&mut disk, "/Home/Documents/letter.txt"));
        assert_eq!(read(&mut disk, "/System/Recycle/1/letter.txt"), "Dear all");
        assert_eq!(
            read(&mut disk, "/System/Recycle/1.txt"),
            "DuffOS recycle 1\nfrom = /Home/Documents/letter.txt\nwhen = 2026-12-08 12:03:00\n"
        );
        assert_eq!(list(&mut disk), Ok(vec![thing]));
        assert!(holds(&mut disk, &mut |_| {}));
        // Nothing to tidy.
        assert_eq!(tidy(&mut disk), Ok(Tidied::default()));
        assert_no_leftovers(&mut disk);
    }

    #[test]
    fn the_name_is_recorded_as_the_disk_spells_it() {
        let mut disk = disk();
        let thing = put(&mut disk, "/home/documents/../Documents/LETTER.TXT", NOON).unwrap();
        assert_eq!(thing.name, "letter.txt");
        assert_eq!(thing.from.as_deref(), Some("/home/Documents/letter.txt"));
        assert_eq!(put(&mut disk, "/Home/nothing.txt", NOON), Err(Trouble::Disk(FsError::NotFound)));
        assert_eq!(list(&mut disk).unwrap().len(), 1);
        assert_no_leftovers(&mut disk);
    }

    #[test]
    fn two_things_of_one_name_never_meet() {
        let mut disk = disk();
        let first = put(&mut disk, "/Home/Documents/letter.txt", at(1)).unwrap();
        let second = put(&mut disk, "/Home/letter.txt", at(2)).unwrap();
        let folder = put(&mut disk, "/Home/Work", at(3)).unwrap();
        assert_eq!((first.number, second.number, folder.number), (1, 2, 3));
        assert!(folder.is_dir);
        assert_eq!(read(&mut disk, "/System/Recycle/1/letter.txt"), "Dear all");
        assert_eq!(read(&mut disk, "/System/Recycle/2/letter.txt"), "Another letter");
        assert_eq!(read(&mut disk, "/System/Recycle/3/Work/old/deep/c.txt"), "ccc");
        assert_eq!(list(&mut disk), Ok(vec![first.clone(), second.clone(), folder]));
        // Both come back, each to its own place.
        assert_eq!(restore(&mut disk, &second, false).as_deref(), Ok("/Home/letter.txt"));
        assert_eq!(restore(&mut disk, &first, false).as_deref(), Ok("/Home/Documents/letter.txt"));
        assert_eq!(read(&mut disk, "/Home/letter.txt"), "Another letter");
        assert_eq!(read(&mut disk, "/Home/Documents/letter.txt"), "Dear all");
        assert_eq!(names_in(&mut disk, FOLDER), ["3", "3.txt"]);
    }

    #[test]
    fn a_number_is_not_given_twice_while_the_bin_holds_it() {
        let mut disk = disk();
        let first = put(&mut disk, "/Home/Documents/letter.txt", NOON).unwrap();
        let second = put(&mut disk, "/Home/letter.txt", NOON).unwrap();
        // The first one leaves; the next thing still gets a number behind
        // the highest one.
        remove(&mut disk, &first, &mut || true).unwrap();
        assert_eq!(put(&mut disk, "/Home/Work/plan.txt", NOON).unwrap().number, 3);
        // A record that a cut left counts as well.
        write(&mut disk, "/System/Recycle/9.txt", "half a rec");
        assert_eq!(put(&mut disk, "/Home/Work/old/a.txt", NOON).unwrap().number, 10);
        // An empty bin begins again.
        assert_eq!(empty(&mut disk, &mut || true), Emptied { gone: 3, halt: None });
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());
        assert_eq!(put(&mut disk, "/Home/Work/old/b.txt", NOON).unwrap().number, 1);
        let _ = second;
    }

    #[test]
    fn a_thing_comes_back_to_where_it_was() {
        let mut disk = disk();
        let thing = put(&mut disk, "/Home/Work", at(5)).unwrap();
        assert!(!there(&mut disk, "/Home/Work"));
        assert_eq!(restore(&mut disk, &thing, false).as_deref(), Ok("/Home/Work"));
        assert_eq!(names_in(&mut disk, "/Home/Work"), ["old", "plan.txt"]);
        assert_eq!(read(&mut disk, "/Home/Work/old/deep/c.txt"), "ccc");
        assert_eq!(list(&mut disk), Ok(Vec::new()));
        assert!(!holds(&mut disk, &mut |_| {}));
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());
        // It is not there a second time.
        assert_eq!(restore(&mut disk, &thing, false), Err(Trouble::Disk(FsError::NotFound)));
    }

    #[test]
    fn a_place_that_is_gone_is_made_again() {
        let mut disk = disk();
        let thing = put(&mut disk, "/Home/Work/old/deep/c.txt", NOON).unwrap();
        ops::remove(&mut disk, "/Home/Work", &mut || true).unwrap();
        assert_eq!(restore(&mut disk, &thing, false).as_deref(), Ok("/Home/Work/old/deep/c.txt"));
        assert_eq!(read(&mut disk, "/Home/Work/old/deep/c.txt"), "ccc");
        assert_eq!(names_in(&mut disk, "/Home/Work"), ["old"]);
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());

        // A file where a folder of the way was: it stays in the bin.
        let thing = put(&mut disk, "/Home/Work/old/deep/c.txt", NOON).unwrap();
        ops::remove(&mut disk, "/Home/Work", &mut || true).unwrap();
        write(&mut disk, "/Home/Work", "a file now");
        assert_eq!(restore(&mut disk, &thing, false), Err(Trouble::Disk(FsError::NotAFolder)));
        assert_eq!(list(&mut disk), Ok(vec![thing]));
    }

    #[test]
    fn a_name_that_is_taken_asks_and_keeps_both() {
        let mut disk = disk();
        let thing = put(&mut disk, "/Home/Documents/letter.txt", NOON).unwrap();
        write(&mut disk, "/Home/Documents/letter.txt", "A newer one");
        assert_eq!(restore(&mut disk, &thing, false), Err(Trouble::Taken));
        // Nothing happened.
        assert_eq!(list(&mut disk), Ok(vec![thing.clone()]));
        assert_eq!(read(&mut disk, "/Home/Documents/letter.txt"), "A newer one");
        assert_eq!(restore(&mut disk, &thing, true).as_deref(), Ok("/Home/Documents/letter - restored.txt"));
        assert_eq!(read(&mut disk, "/Home/Documents/letter.txt"), "A newer one");
        assert_eq!(read(&mut disk, "/Home/Documents/letter - restored.txt"), "Dear all");
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());

        // And once more: the next one gets a number.
        let again = put(&mut disk, "/Home/Documents/letter.txt", NOON).unwrap();
        write(&mut disk, "/Home/Documents/letter.txt", "The newest");
        assert_eq!(restore(&mut disk, &again, true).as_deref(), Ok("/Home/Documents/letter - restored 2.txt"));
    }

    #[test]
    fn a_thing_is_removed_for_good_and_the_bin_emptied() {
        let mut disk = disk();
        let letter = put(&mut disk, "/Home/Documents/letter.txt", NOON).unwrap();
        let work = put(&mut disk, "/Home/Work", NOON).unwrap();
        let other = put(&mut disk, "/Home/letter.txt", NOON).unwrap();
        assert_eq!(remove(&mut disk, &work, &mut || true), Ok(()));
        assert_eq!(list(&mut disk), Ok(vec![letter, other]));
        assert_eq!(names_in(&mut disk, FOLDER), ["1", "1.txt", "3", "3.txt"]);
        assert!(!there(&mut disk, "/Home/Work"));
        assert_eq!(empty(&mut disk, &mut || true), Emptied { gone: 2, halt: None });
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());
        assert!(!holds(&mut disk, &mut |_| {}));
        // An empty bin is emptied without a word.
        assert_eq!(empty(&mut disk, &mut || true), Emptied { gone: 0, halt: None });
    }

    #[test]
    fn emptying_that_is_stopped_leaves_the_rest_listed() {
        let mut disk = disk();
        put(&mut disk, "/Home/Documents/letter.txt", NOON).unwrap();
        let work = put(&mut disk, "/Home/Work", NOON).unwrap();
        let mut asked = 0;
        let emptied = empty(&mut disk, &mut || {
            asked += 1;
            asked < 3
        });
        assert_eq!(emptied.gone, 1);
        assert_eq!(emptied.halt, Some((String::from("Work"), Halt::Stopped)));
        // The folder is still listed, with what is left of it.
        assert_eq!(list(&mut disk), Ok(vec![work.clone()]));
        assert_eq!(restore(&mut disk, &work, false).as_deref(), Ok("/Home/Work"));
    }

    #[test]
    fn the_three_rules_of_tidying() {
        let mut disk = disk();
        let kept = put(&mut disk, "/Home/Documents/letter.txt", at(1)).unwrap();
        for folder in ["/System/Recycle/2", "/System/Recycle/3", "/System/Recycle/5", "/System/Recycle/6", "/System/Recycle/7", "/System/Recycle/notes"] {
            FileSystem::create_dir(&mut disk, folder).unwrap();
        }
        let record = |from: &str| Record { from: String::from(from), when: at(2) }.text();
        // 2: a record and an empty folder, as a cut delete leaves them.
        write(&mut disk, "/System/Recycle/2.txt", &record("/Home/gone.txt"));
        // 3: an empty folder and no record.
        // 4: a record and no folder.
        write(&mut disk, "/System/Recycle/4.txt", &record("/Home/also gone.txt"));
        // 5: something in a folder, and no record.
        write(&mut disk, "/System/Recycle/5/found.txt", "whose?");
        // 6: something in a folder, and a record that is none.
        write(&mut disk, "/System/Recycle/6/half.txt", "half");
        write(&mut disk, "/System/Recycle/6.txt", "DuffOS recycle 1\nfrom = /Home/Docu");
        // 7: a record that is none, and an empty folder.
        write(&mut disk, "/System/Recycle/7.txt", "DuffOS rec");
        // What has no number is nobody's.
        write(&mut disk, "/System/Recycle/notes/mine.txt", "leave me");
        write(&mut disk, "/System/Recycle/readme.txt", "not a record");
        write(&mut disk, "/System/Recycle/08.txt", "no number either");

        // Reading alone changes nothing, and shows what the rules say.
        let stray = |number: u32, name: &str, size: u64| Thing {
            number,
            name: String::from(name),
            is_dir: false,
            size,
            from: None,
            when: None,
        };
        let listed = vec![kept.clone(), stray(5, "found.txt", 6), stray(6, "half.txt", 4)];
        assert_eq!(list(&mut disk), Ok(listed.clone()));
        assert_eq!(names_in(&mut disk, FOLDER).len(), 14);

        let tidied = tidy(&mut disk).unwrap();
        assert_eq!(
            tidied,
            Tidied {
                records: 3,
                folders: 1,
                strays: 2,
            }
        );
        assert_eq!(
            tidied.said().as_deref(),
            Some("3 records with nothing to them removed, 1 empty folder removed, 2 things without a record kept")
        );
        assert_eq!(names_in(&mut disk, FOLDER), ["08.txt", "1", "1.txt", "5", "6", "6.txt", "notes", "readme.txt"]);
        assert_eq!(list(&mut disk), Ok(listed));
        // A second time there is nothing to remove.
        let again = tidy(&mut disk).unwrap();
        assert_eq!((again.records, again.folders, again.strays), (0, 0, 2));
        assert_eq!(again.said().as_deref(), Some("2 things without a record kept"));
        assert_eq!(Tidied::default().said(), None);

        // What has no past comes back to Home; what has no record that
        // can be read does too, and its half record goes with it.
        let found = stray(5, "found.txt", 6);
        assert_eq!(found.home(), "/Home");
        assert_eq!(restore(&mut disk, &found, false).as_deref(), Ok("/Home/found.txt"));
        assert_eq!(restore(&mut disk, &stray(6, "half.txt", 4), false).as_deref(), Ok("/Home/half.txt"));
        assert_eq!(names_in(&mut disk, FOLDER), ["08.txt", "1", "1.txt", "notes", "readme.txt"]);
        assert_eq!(read(&mut disk, "/System/Recycle/notes/mine.txt"), "leave me");
    }

    #[test]
    fn a_folder_with_two_things_gives_both_back() {
        let mut disk = disk();
        let thing = put(&mut disk, "/Home/Documents/letter.txt", NOON).unwrap();
        // Somebody put a second thing beside it by hand.
        write(&mut disk, "/System/Recycle/1/extra.txt", "by hand");
        let listed = list(&mut disk).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.contains(&thing));
        let extra = listed.iter().find(|other| other.name == "extra.txt").unwrap();
        assert_eq!(extra.number, 1);
        assert_eq!(extra.from.as_deref(), Some("/Home/Documents/extra.txt"));
        // The record stays for as long as the folder holds something.
        assert_eq!(restore(&mut disk, &thing, false).as_deref(), Ok("/Home/Documents/letter.txt"));
        assert_eq!(names_in(&mut disk, FOLDER), ["1", "1.txt"]);
        assert_eq!(restore(&mut disk, extra, false).as_deref(), Ok("/Home/Documents/extra.txt"));
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());
    }

    #[test]
    fn a_delete_that_is_cut_leaves_the_thing_in_one_place() {
        for target in ["/Home/Documents/letter.txt", "/Home/Work"] {
            cut_everywhere(
                &|_| {},
                &|cut| {
                    let _ = put(cut, target, at(7));
                },
                &|disk, lasted| {
                    let listed = list(disk).unwrap();
                    let at_its_place = there(disk, target);
                    assert_ne!(at_its_place, !listed.is_empty(), "{target}, {lasted} steps");
                    if let [thing] = &listed[..] {
                        // Whole, and with its past.
                        assert_eq!(thing.from.as_deref(), Some(target));
                        assert_eq!(thing.when, Some(at(7)));
                    }
                    let deep = if at_its_place { String::from(target) } else { listed[0].path() };
                    if target == "/Home/Work" {
                        assert_eq!(read(disk, &path::join(&deep, "old/deep/c.txt")), "ccc");
                    } else {
                        assert_eq!(read(disk, &deep), "Dear all");
                    }
                    assert_no_leftovers(disk);
                },
            );
        }
    }

    #[test]
    fn a_bringing_back_that_is_cut_leaves_the_thing_in_one_place() {
        // The folders of the old place are gone, and are made again.
        cut_everywhere(
            &|disk| {
                put(disk, "/Home/Work/old/deep/c.txt", at(7)).unwrap();
                ops::remove(disk, "/Home/Work", &mut || true).unwrap();
            },
            &|cut| {
                let thing = list(cut).unwrap().remove(0);
                let _ = restore(cut, &thing, false);
            },
            &|disk, lasted| {
                let listed = list(disk).unwrap();
                let back = there(disk, "/Home/Work/old/deep/c.txt");
                assert_ne!(back, !listed.is_empty(), "{lasted} steps");
                if let [thing] = &listed[..] {
                    assert_eq!(thing.from.as_deref(), Some("/Home/Work/old/deep/c.txt"));
                    assert_eq!(read(disk, &thing.path()), "ccc");
                } else {
                    assert_eq!(read(disk, "/Home/Work/old/deep/c.txt"), "ccc");
                }
                assert_no_leftovers(disk);
            },
        );
    }

    #[test]
    fn a_removing_that_is_cut_leaves_a_thing_that_is_listed_or_gone() {
        cut_everywhere(
            &|disk| {
                put(disk, "/Home/Documents/letter.txt", at(1)).unwrap();
                put(disk, "/Home/Work", at(2)).unwrap();
                put(disk, "/Home/letter.txt", at(3)).unwrap();
            },
            &|cut| {
                let _ = empty(cut, &mut || true);
            },
            &|disk, lasted| {
                // Nothing is back at its place, and whatever is still in
                // the bin is listed with its past: it can be removed
                // again, or brought back with what is left of it.
                for gone in ["/Home/Documents/letter.txt", "/Home/Work", "/Home/letter.txt"] {
                    assert!(!there(disk, gone), "{gone}, {lasted} steps");
                }
                let listed = list(disk).unwrap();
                assert!(listed.len() <= 3);
                for thing in &listed {
                    assert!(thing.from.is_some() && thing.when.is_some(), "{lasted} steps");
                }
                assert_no_leftovers(disk);
                assert_eq!(empty(disk, &mut || true).halt, None);
                assert_eq!(names_in(disk, FOLDER), Vec::<String>::new());
            },
        );
    }

    /// What the other program does on the volume, told the folder that is
    /// being made.
    type Quicker<'a> = &'a dyn Fn(&mut Disk, &str);

    /// A volume on which another program is quicker: when a folder is to
    /// be made in the bin for the first time, `first` happens before it.
    struct Race<'a> {
        disk: &'a mut Disk,
        first: Option<Quicker<'a>>,
        /// Whether `first` comes before the folder is made, or behind it.
        before: bool,
    }

    impl Files for Race<'_> {
        fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
            FileSystem::list(self.disk, path)
        }

        fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
            FileSystem::metadata(self.disk, path)
        }

        fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
            FileSystem::read_at(self.disk, path, offset, buffer)
        }

        fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
            FileSystem::write(self.disk, path, data, mode)
        }

        fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
            let inside = path::parent(path) == FOLDER;
            if inside
                && self.before
                && let Some(first) = self.first.take()
            {
                first(self.disk, path);
            }
            FileSystem::create_dir(self.disk, path)?;
            if inside
                && !self.before
                && let Some(first) = self.first.take()
            {
                first(self.disk, path);
            }
            Ok(())
        }

        fn remove(&mut self, path: &str) -> Result<(), FsError> {
            FileSystem::remove(self.disk, path)
        }

        fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
            FileSystem::rename(self.disk, from, to)
        }

        fn sync(&mut self, _: &str) -> Result<(), FsError> {
            FileSystem::sync(self.disk)
        }
    }

    #[test]
    fn two_programs_that_delete_at_once_get_two_numbers() {
        let mut disk = disk();
        FileSystem::create_dir(&mut disk, FOLDER).unwrap();
        // The other program takes the number this one has just found free.
        let other = |disk: &mut Disk, _: &str| {
            assert_eq!(put(disk, "/Home/letter.txt", at(1)).unwrap().number, 1);
        };
        let mut race = Race {
            disk: &mut disk,
            first: Some(&other),
            before: true,
        };
        let thing = put(&mut race, "/Home/Documents/letter.txt", at(2)).unwrap();
        assert_eq!(thing.number, 2);
        let listed = list(&mut disk).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].from.as_deref(), Some("/Home/letter.txt"));
        assert_eq!(listed[1], thing);
        assert_eq!(read(&mut disk, "/System/Recycle/1/letter.txt"), "Another letter");
        assert_eq!(read(&mut disk, "/System/Recycle/2/letter.txt"), "Dear all");
        assert_no_leftovers(&mut disk);
    }

    #[test]
    fn a_bin_that_is_tidied_under_a_delete_loses_nothing() {
        let mut disk = disk();
        FileSystem::create_dir(&mut disk, FOLDER).unwrap();
        // Another program tidies the bin when the folder is made and the
        // record is not written yet: it takes the folder for a leftover.
        let other = |disk: &mut Disk, _: &str| {
            assert_eq!(tidy(disk).unwrap().folders, 1);
        };
        let mut race = Race {
            disk: &mut disk,
            first: Some(&other),
            before: false,
        };
        let thing = put(&mut race, "/Home/Documents/letter.txt", at(2)).unwrap();
        assert_eq!(thing.number, 2);
        assert_eq!(list(&mut disk), Ok(vec![thing]));
        assert_eq!(read(&mut disk, "/System/Recycle/2/letter.txt"), "Dear all");
        assert_no_leftovers(&mut disk);
    }

    #[test]
    fn a_full_volume_says_so_and_keeps_the_thing() {
        let mut disk = disk();
        FileSystem::create_dir(&mut disk, FOLDER).unwrap();
        // Fill the volume to the last piece.
        let piece = vec![b'x'; 64 * 1024];
        while FileSystem::write(&mut disk, "/Home/big.bin", &piece, WriteMode::Append).is_ok() {}
        let small = [b'x'; 512];
        while FileSystem::write(&mut disk, "/Home/big.bin", &small, WriteMode::Append).is_ok() {}
        assert_eq!(put(&mut disk, "/Home/Documents/letter.txt", NOON), Err(Trouble::Disk(FsError::NoSpace)));
        assert_eq!(read(&mut disk, "/Home/Documents/letter.txt"), "Dear all");
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());
        // With room for the folder and none for the record, the folder
        // is taken away again.
        FileSystem::remove(&mut disk, "/Home/Work/old/a.txt").unwrap();
        assert_eq!(put(&mut disk, "/Home/Documents/letter.txt", NOON), Err(Trouble::Disk(FsError::NoSpace)));
        assert_eq!(read(&mut disk, "/Home/Documents/letter.txt"), "Dear all");
        assert_eq!(names_in(&mut disk, FOLDER), Vec::<String>::new());
        // Room for both: it goes, though the volume is as good as full.
        FileSystem::remove(&mut disk, "/Home/Work/old/b.txt").unwrap();
        let thing = put(&mut disk, "/Home/Documents/letter.txt", NOON).unwrap();
        assert_eq!(list(&mut disk), Ok(vec![thing]));
    }
}
