//! The volumes: which there are, opening and closing them, and having one looked at for
//! damage.
//!
//! The one that the system runs from is `/`. Every other one that is open has its files at
//! `/Volumes/<name>`, where [`crate::fs`] works with them as with all others; only a file
//! cannot be renamed from one volume to another ([`Error::OtherVolume`]). What is on a disk
//! that is plugged in while the system runs is opened by itself, unless the user does not want
//! that. Of the disks that are there from the start nothing is opened before a program asks
//! for it.
//!
//! ```ignore
//! for volume in volumes::list()?.iter().filter(|volume| volume.can_be_opened()) {
//!     volumes::open(volume.id)?;
//! }
//! ```

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{Error, VolumeRecord, call, volume as abi};
use duffos_fs::{Metadata, path};
pub use duffos_fs::probe::Content;
use duffos_lang::{Plain, Said, said, tf, tr};

use crate::sync::{Receiver, channel};
use crate::{fs, sys, thread};

/// A volume, or a part of a disk that could be one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// The number it is called by here. No other one gets it before the next start.
    pub id: u32,
    /// The number of its disk ([`crate::disk::Disk::number`]).
    pub disk: u32,
    /// The partition, counted from 1; 0 if all of the disk is one volume.
    pub partition: u32,
    pub content: Content,
    pub name: String,
    /// The folder that its files are in, if it is open.
    pub path: Option<String>,
    /// The room for files on it. If it is not open, the size of its place on the disk.
    pub total_bytes: u64,
    /// Zero if it is not open, like the size of the pieces.
    pub free_bytes: u64,
    /// Where it is on its disk: its first sector and how many it has, in units of 512 bytes.
    pub first_sector: u64,
    pub sectors: u64,
    /// Bytes of the pieces it hands out to files.
    pub cluster_bytes: u32,
    /// The system runs from it.
    pub is_root: bool,
    /// Its disk may be taken out once it is closed.
    pub is_removable: bool,
    pub is_read_only: bool,
    pub is_damaged: bool,
    /// Nothing can be written to its disk: there is a switch for that on the medium.
    pub is_write_protected: bool,
    /// It wants its password. Whoever opens it need not know that: the system asks for it.
    pub is_locked: bool,
    /// What is on it is encrypted, whether it is open or not.
    pub is_encrypted: bool,
    /// The computer starts from it, or another system keeps it for itself.
    pub is_system: bool,
    /// How far a check of it is, in thousandths, while there is one.
    pub progress: Option<u32>,
}

impl Volume {
    /// Whether it is closed and [`open`] can do something about that.
    pub fn can_be_opened(&self) -> bool {
        let is_known = matches!(self.content, Content::Fat32 | Content::Duff | Content::Encrypted);
        self.path.is_none() && !self.is_system && is_known
    }

    /// Whether somebody who looks at the disks of the computer is to see it. Not what the
    /// computer starts from, nor what another system keeps for itself. A place with nothing in
    /// it, or nothing that is known, is one to be seen only where it is all that can be said
    /// about a disk that was just plugged in.
    pub fn is_for_people(&self) -> bool {
        match self.content {
            _ if self.is_root => true,
            _ if self.is_system => false,
            Content::Swap => false,
            Content::Unknown | Content::Empty => self.is_removable,
            _ => true,
        }
    }

    /// What it is called where people read it: as it calls itself. One that was given no name
    /// is called after its disk, but for the one the system runs from.
    pub fn title(&self) -> &str {
        title_of(&self.name)
    }

    /// Whether its disk is one that people take out. The one the system runs from is not,
    /// wherever it can be plugged in.
    pub fn can_be_taken_out(&self) -> bool {
        self.is_removable && !self.is_root
    }

    /// Whether it can only be read once somebody has said a password.
    pub fn needs_password(&self) -> bool {
        self.is_locked || self.content == Content::Encrypted
    }

    /// Why it is not there for files to be saved on, in a few words; `None` if it is.
    pub fn remark(&self) -> Option<Said> {
        if let Some(progress) = self.progress {
            return Some(said!("Being checked: {percent}%", percent = Plain(progress / 10)));
        }
        if self.path.is_some() {
            return match self.is_read_only {
                _ if self.is_damaged => Some(said!("Damaged: can only be read")),
                true if self.is_write_protected => Some(said!("Write-protected")),
                true => Some(said!("Can only be read")),
                false => None,
            };
        }
        Some(match self.content {
            _ if self.needs_password() => said!("Locked"),
            Content::Fat32 | Content::Duff => said!("Not opened"),
            Content::Empty => said!("Not formatted"),
            Content::Unknown => said!("Unknown format, cannot be read"),
            foreign => said!("Format {format}, cannot be read", format = Plain(foreign)),
        })
    }

    /// Where it is: "Disk 1, partition 1", or the disk alone if all of that is the volume.
    pub fn place(&self) -> String {
        match self.partition {
            0 => tf!("Disk {disk}", disk = self.disk),
            partition => tf!("Disk {disk}, partition {partition}", disk = self.disk, partition = partition),
        }
    }
}

fn title_of(name: &str) -> &str {
    match name.trim() {
        "" => tr("Local Disk"),
        name => name,
    }
}

/// What the volume that the system runs from is called where people read it
/// ([`Volume::title`]), without asking any other disk.
pub fn title_of_root() -> String {
    title_of(&fs::volume().map(|volume| volume.label).unwrap_or_default()).into()
}

/// The volumes for somebody who looks at the disks of the computer
/// ([`Volume::is_for_people`]): that of the system, the others that stay in the computer, and
/// at the end those on disks that people take out.
pub fn for_people(mut volumes: Vec<Volume>) -> Vec<Volume> {
    volumes.retain(Volume::is_for_people);
    volumes.sort_by_key(|volume| (volume.can_be_taken_out(), !volume.is_root));
    volumes
}

/// Whether this is the folder that the system shows the volumes in, and which is on none of
/// them. For people it is not there: they find the volumes among the disks of the computer.
/// Somebody can have a folder of that name of their own, as long as no volume is open.
pub fn is_their_folder(folder: &str) -> bool {
    folder != path::ROOT && path::is_a_volume(folder) && path::volume_of(folder).is_none() && of(folder).is_err()
}

/// Takes [`that folder`](is_their_folder) out of what is in the folder `folder`, for whoever
/// shows that to people.
pub fn hide_their_folder(folder: &str, entries: &mut Vec<Metadata>) {
    if folder == path::ROOT {
        entries.retain(|entry| !entry.is_dir || !is_their_folder(&path::join(folder, &entry.name)));
    }
}

/// What a thread was sent to ask of the system, for a program with a window: that is not to
/// stand still while a disk takes its time.
pub struct Asked<T>(Result<Receiver<T>, Option<T>>);

impl<T: Send + 'static> Asked<T> {
    /// Sends a thread. It calls `done` when it knows the answer, to wake whoever waits for it.
    pub fn send(ask: impl Fn() -> T + Send + Clone + 'static, done: impl FnOnce() + Send + 'static) -> Self {
        let (sender, receiver) = channel();
        let work = ask.clone();
        let sent = thread::spawn("volumes", move || {
            // Nobody may want to know it any more.
            let _ = sender.send(work());
            done();
        });
        // Without room for a thread the answer is waited for.
        Self(if sent.is_ok() { Ok(receiver) } else { Err(Some(ask())) })
    }

    /// The answer, if it comes within so many milliseconds. It is handed out once.
    pub fn answer(&mut self, milliseconds: u64) -> Option<T> {
        match &mut self.0 {
            Ok(receiver) => receiver.recv_for(milliseconds).ok(),
            Err(answer) => answer.take(),
        }
    }
}

/// What a number of the system says about what is on a volume. One that this program does not
/// know is something unknown.
fn content(number: u32) -> Content {
    match number {
        abi::EMPTY => Content::Empty,
        abi::FAT32 => Content::Fat32,
        abi::DUFF => Content::Duff,
        abi::ENCRYPTED_DUFF => Content::Encrypted,
        abi::FAT16 => Content::Fat16,
        abi::EXFAT => Content::ExFat,
        abi::NTFS => Content::Ntfs,
        abi::BITLOCKER => Content::BitLocker,
        abi::EXT => Content::Ext,
        abi::LUKS => Content::Luks,
        abi::SWAP => Content::Swap,
        _ => Content::Unknown,
    }
}

/// Reads the records that the kernel writes for volumes. What is cut short or is not text
/// ends the reading; those before it are returned.
pub fn parse(mut bytes: &[u8]) -> Vec<Volume> {
    let mut volumes = Vec::new();
    while let Some(record) = duffos_abi::from_bytes::<VolumeRecord>(bytes) {
        let (name_len, path_len) = (usize::from(record.name_len), usize::from(record.path_len));
        let texts = bytes.get(VolumeRecord::HEADER..VolumeRecord::HEADER + name_len + path_len);
        let Some((name, path)) = texts
            .and_then(|texts| core::str::from_utf8(texts).ok())
            .and_then(|texts| texts.split_at_checked(name_len))
        else {
            break;
        };
        let has = |flag: u32| record.flags & flag != 0;
        volumes.push(Volume {
            id: record.id,
            disk: record.disk,
            partition: record.partition,
            content: content(record.content),
            name: name.into(),
            path: has(abi::OPEN).then(|| path.into()),
            total_bytes: record.total_bytes,
            free_bytes: record.free_bytes,
            first_sector: record.first_sector,
            sectors: record.sectors,
            cluster_bytes: record.cluster_bytes,
            is_root: has(abi::ROOT),
            is_removable: has(abi::REMOVABLE),
            is_read_only: has(abi::READ_ONLY),
            is_damaged: has(abi::DAMAGED),
            is_write_protected: has(abi::WRITE_PROTECTED),
            is_locked: has(abi::LOCKED),
            is_encrypted: has(abi::ENCRYPTED),
            is_system: has(abi::SYSTEM),
            progress: has(abi::BUSY).then_some(record.progress),
        });
        bytes = bytes.get(VolumeRecord::record_len(name_len + path_len)..).unwrap_or(&[]);
    }
    volumes
}

/// Makes a call that writes to a buffer, with one that grows until all of it fits. `ahead`
/// is what the call takes before the buffer.
fn with_buffer(number: u64, ahead: &[u64]) -> Result<Vec<u8>, Error> {
    let mut buffer = alloc::vec![0u8; 1024];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        let mut arguments = [0; 6];
        arguments[..ahead.len()].copy_from_slice(ahead);
        arguments[ahead.len()..ahead.len() + 2].copy_from_slice(&[buffer_at, buffer_len]);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is this
        // function's, and reads what `ahead` names, which the caller has lent.
        let needed = unsafe { sys::ask(number, arguments) }? as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            return Ok(buffer);
        }
        // There may be more by the next call: ask again as often as it takes.
        buffer.resize(needed, 0);
    }
}

/// The volumes there are, that of the system first and the others by their disks. If that of
/// the system could not be opened, there are only the others. The first time anybody asks, the
/// system looks at all disks, which can take a while.
pub fn list() -> Result<Vec<Volume>, Error> {
    with_buffer(call::VOLUME_LIST, &[]).map(|bytes| parse(&bytes))
}

/// The volume that `path` is on, whether something is there or not.
pub fn of(path: &str) -> Result<Volume, Error> {
    let (path_at, path_len) = sys::span(path.as_bytes());
    parse(&with_buffer(call::FS_VOLUME, &[path_at, path_len])?).pop().ok_or(Error::NotFound)
}

fn control(what: u64, id: u32) -> Result<(), Error> {
    sys::ask_plain(call::VOLUME_CONTROL, [what, id.into(), 0, 0, 0, 0]).map(|_| ())
}

/// Opens a volume. If it was not closed the last time it was used, it is put in order first,
/// which can take a while. It is no error if it is open already.
///
/// For one that is encrypted the system asks the user for its password, however long he takes.
/// Then [`Error::Cancelled`] is that he did not want to.
pub fn open(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_OPEN, id)
}

/// Closes a volume once everything is written to it, and gets its disk ready to be taken
/// out, if that is one for it and nothing else on it is in use. [`Error::InUse`] if a program
/// has a file on it open: who that is says [`crate::disk::NotTaken::of`], also for the other calls
/// here.
pub fn eject(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_EJECT, id)
}

/// Closes a volume once everything is written to it, and leaves its disk where it is: for a
/// program that goes on to write to the disk itself ([`crate::disk::OpenDisk::claim`]).
pub fn close(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_CLOSE, id)
}

/// Gets the disk that a volume is on ready to be taken out: closes everything on it that is
/// open, this volume or another one. The system tells the user when that is done.
pub fn take_out(id: u32) -> Result<(), Error> {
    to_be_closed(&list()?, id).into_iter().try_for_each(eject)
}

/// What has to be closed, one after the other, before the disk can be taken out that the
/// volume `id` is on. That one is the last, for the user is told of the last one, if it is
/// open or nothing else is: with the last one that is open the disk is stopped, and none of
/// its volumes is there any more that could be closed then.
fn to_be_closed(volumes: &[Volume], id: u32) -> Vec<u32> {
    let asked = volumes.iter().find(|volume| volume.id == id);
    let beside = volumes.iter().filter(|other| other.id != id && other.path.is_some() && asked.is_some_and(|asked| asked.disk == other.disk));
    let mut ids: Vec<u32> = beside.map(|other| other.id).collect();
    // The system knows what has become of one that is not in the list.
    if ids.is_empty() || asked.is_some_and(|asked| asked.path.is_some()) {
        ids.push(id);
    }
    ids
}

/// Begins to look for damage on a volume that is open. How far it is says
/// [`Volume::progress`], and [`report`] what was found. Nobody can use its files meanwhile.
pub fn check(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_CHECK, id)
}

/// The same, and repairs what is damaged. For programs of the system.
pub fn repair(id: u32) -> Result<(), Error> {
    control(abi::CONTROL_REPAIR, id)
}

/// Has the system look at the disks again, after they were divided anew. It does so by
/// itself for a disk that a program has written to. For programs of the system.
pub fn look_again() -> Result<(), Error> {
    control(abi::CONTROL_LOOK_AGAIN, 0)
}

/// What the last check of a volume has found, a line for each thing, in the language of the
/// user. [`Error::NotFound`] if there was none since it was opened.
pub fn report(id: u32) -> Result<String, Error> {
    String::from_utf8(with_buffer(call::VOLUME_REPORT, &[id.into()])?).map_err(|_| Error::BadText)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, path: &str, content: u32, flags: u32) -> Vec<u8> {
        let header = VolumeRecord {
            id: 7,
            disk: 2,
            partition: 1,
            content,
            flags,
            progress: 250,
            total_bytes: 1 << 30,
            free_bytes: 1 << 20,
            first_sector: 2048,
            sectors: 1 << 21,
            cluster_bytes: 4096,
            name_len: name.len() as u16,
            path_len: path.len() as u16,
        };
        let mut bytes = duffos_abi::bytes_of(&header).to_vec();
        bytes.extend(name.bytes().chain(path.bytes()));
        bytes.resize(VolumeRecord::record_len(name.len() + path.len()), 0);
        bytes
    }

    #[test]
    fn the_records_of_volumes_are_read() {
        let mut bytes = record("Caffè", "/Volumes/Caffè", abi::FAT32, abi::OPEN | abi::REMOVABLE | abi::BUSY);
        bytes.extend(record("STICK", "", abi::DUFF, 0));
        bytes.extend(record("Disk 2 partition 1", "", abi::FAT32, abi::SYSTEM));
        // What a later system may find there.
        bytes.extend(record("new", "", 200, 1 << 31));
        bytes.extend(record("safe", "", abi::ENCRYPTED_DUFF, abi::ENCRYPTED | abi::LOCKED));
        bytes.extend(record("open", "/Volumes/open", abi::DUFF, abi::ENCRYPTED | abi::OPEN));
        let volumes = parse(&bytes);
        let names: Vec<&str> = volumes.iter().map(|volume| volume.name.as_str()).collect();
        assert_eq!(names, ["Caffè", "STICK", "Disk 2 partition 1", "new", "safe", "open"]);
        assert_eq!(volumes[0].path.as_deref(), Some("/Volumes/Caffè"));
        assert_eq!((volumes[0].is_removable, volumes[0].progress), (true, Some(250)));
        assert_eq!((volumes[0].first_sector, volumes[0].sectors), (2048, 1 << 21));
        assert_eq!((volumes[1].content, &volumes[1].path, volumes[1].progress), (Content::Duff, &None, None));
        assert_eq!(volumes[3].content, Content::Unknown);
        assert_eq!(volumes.iter().map(Volume::can_be_opened).collect::<Vec<_>>(), [false, true, false, false, true, false]);
        let locks = volumes.iter().map(|volume| (volume.is_encrypted, volume.is_locked));
        assert_eq!(locks.skip(3).collect::<Vec<_>>(), [(false, false), (true, true), (true, false)]);
    }

    fn volume(name: &str, content: u32, flags: u32) -> Volume {
        let path = if flags & abi::OPEN != 0 { "/x" } else { "" };
        parse(&record(name, path, content, flags)).remove(0)
    }

    #[test]
    fn what_people_see_of_a_volume() {
        let said = |volume: &Volume| volume.remark().map(|remark| alloc::format!("{remark}"));
        for (content, flags, remark) in [
            (abi::FAT32, abi::OPEN | abi::REMOVABLE, None),
            (abi::FAT32, abi::REMOVABLE, Some("Not opened")),
            (abi::DUFF, abi::OPEN | abi::READ_ONLY, Some("Can only be read")),
            (abi::DUFF, abi::OPEN | abi::READ_ONLY | abi::DAMAGED, Some("Damaged: can only be read")),
            (abi::FAT32, abi::OPEN | abi::READ_ONLY | abi::WRITE_PROTECTED, Some("Write-protected")),
            (abi::FAT32, abi::WRITE_PROTECTED, Some("Not opened")),
            (abi::DUFF, abi::OPEN | abi::DAMAGED | abi::BUSY, Some("Being checked: 25%")),
            (abi::ENCRYPTED_DUFF, 0, Some("Locked")),
            (abi::DUFF, abi::LOCKED, Some("Locked")),
            (abi::NTFS, 0, Some("Format NTFS, cannot be read")),
            (abi::EMPTY, abi::REMOVABLE, Some("Not formatted")),
            (200, abi::REMOVABLE, Some("Unknown format, cannot be read")),
        ] {
            let volume = volume("x", content, flags);
            assert_eq!(said(&volume).as_deref(), remark, "{content} {flags}");
            assert!(volume.is_for_people(), "{content} {flags}");
        }
        // What nobody has asked for.
        for (content, flags) in [(abi::FAT32, abi::SYSTEM), (abi::SWAP, abi::REMOVABLE), (abi::EMPTY, 0), (200, 0)] {
            assert!(!volume("x", content, flags).is_for_people(), "{content} {flags}");
        }
        assert!(volume("x", abi::FAT32, abi::ROOT | abi::OPEN | abi::REMOVABLE).is_for_people());

        let mut there = volume("x", abi::FAT32, 0);
        assert_eq!(there.place(), "Disk 2, partition 1");
        there.partition = 0;
        assert_eq!(there.place(), "Disk 2");
    }

    #[test]
    fn the_order_in_which_people_see_them() {
        let volumes = [
            volume("STICK", abi::FAT32, abi::OPEN | abi::REMOVABLE),
            volume("Disk 1 partition 1", abi::FAT32, abi::SYSTEM),
            volume("DATA", abi::NTFS, 0),
            volume("CARD", abi::EXFAT, abi::REMOVABLE),
            volume("DUFFOS", abi::DUFF, abi::OPEN | abi::ROOT | abi::REMOVABLE),
            volume("MUSIC", abi::DUFF, 0),
        ];
        let shown = for_people(volumes.to_vec());
        let names: Vec<(&str, bool)> = shown.iter().map(|volume| (volume.name.as_str(), volume.can_be_taken_out())).collect();
        assert_eq!(names, [("DUFFOS", false), ("DATA", false), ("MUSIC", false), ("STICK", true), ("CARD", true)]);
    }

    #[test]
    fn what_is_closed_before_a_disk_is_taken_out() {
        let on = |id: u32, disk: u32, flags: u32| {
            let mut volume = volume("x", abi::FAT32, flags | abi::REMOVABLE);
            (volume.id, volume.disk) = (id, disk);
            volume
        };
        let volumes = [on(1, 1, abi::OPEN), on(2, 1, 0), on(3, 1, abi::OPEN), on(4, 2, 0), on(5, 2, 0), on(6, 3, abi::OPEN)];
        // The one that was asked for is the last one, and nothing on another disk is closed.
        assert_eq!(to_be_closed(&volumes, 1), [3, 1]);
        assert_eq!(to_be_closed(&volumes, 3), [1, 3]);
        assert_eq!(to_be_closed(&volumes, 6), [6]);
        // One that is closed is gone with the disk as soon as the others are closed.
        assert_eq!(to_be_closed(&volumes, 2), [1, 3]);
        // Without any that is open the disk is stopped for the one that was asked for.
        assert_eq!(to_be_closed(&volumes, 4), [4]);
        assert_eq!(to_be_closed(&volumes, 7), [7]);
    }

    #[test]
    fn records_that_are_cut_short_end_the_list() {
        let first = record("STICK", "/Volumes/STICK", abi::FAT32, abi::OPEN);
        let whole = [&first[..], &record("another", "", abi::FAT32, 0)].concat();
        for cut in 0..whole.len() {
            let there = usize::from(cut >= VolumeRecord::HEADER + 19) + usize::from(cut >= first.len() + VolumeRecord::HEADER + 7);
            assert_eq!(parse(&whole[..cut]).len(), there, "cut at {cut}");
        }
        // Lengths that lead out of it, and a name that is no text.
        let mut wrong = first.clone();
        wrong[VolumeRecord::HEADER - 1] = 0xFF;
        assert!(parse(&wrong).is_empty());
        let mut wrong = first;
        wrong[VolumeRecord::HEADER] = 0xFF;
        assert!(parse(&wrong).is_empty());
    }
}
