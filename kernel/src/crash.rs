//! The report of a panic on the disk, so that it can still be read after the
//! computer was switched off.
//!
//! At the start a file is made that has room for a report
//! ([`duffos_fs::report`]), and the kernel notes where on the disk it lies. If it
//! panics, it writes the report there, past the file system, whose lock may be held
//! by somebody who never goes on ([`save`]). The next start finds it, makes
//! `/System/Logs/failure.txt` of it and tells the user ([`start`],
//! [`tell_of_the_report`]).
//!
//! # What has to hold
//!
//! A kernel that panics may have done so because something has written into its
//! memory. It must not go on and write to the disk of the user in some wrong place.
//! So the note has a checksum, and is not used if that is not right. Every sector of
//! the file says itself that it is one, and all of them are read before anything is
//! written. And if saving the report makes the kernel fail once more, it stops there
//! ([`crate::panic`]).
//!
//! The memory for it is there from the beginning, and the driver of the disk gets it
//! ready for requests without interrupts and without the locks that somebody may
//! hold ([`DiskRef::after_panic`]). The driver for USB cannot do that: moving data
//! there takes a task, and lists that several others work with. A system that runs
//! from such a disk says at the start that no report will be saved, and says it once
//! more on the panic screen.
//!
//! If the volume is encrypted, so is the report: it holds the last lines of the log, with
//! the names of files and programs, and nobody is to read those who cannot read the rest.
//! So the note has the address of the cipher as well, and what is written goes through
//! that. It lies in memory that something may have written into, like everything else. But
//! the sectors of the file say that they are its own only if they were decrypted in the
//! right way: with a cipher that is damaged none does, and nothing is written.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::sync::Arc;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use duffos_crypt::{Encrypted, UNIT, UNITS_WITHOUT_HEAP, Xts};
use duffos_desk::notices::Kind;
use duffos_fs::block::BlockDevice;
use duffos_fs::crc::Crc32;
use duffos_fs::disk::Place;
use duffos_fs::report::{self, Found, NotWritten, Report, Room, Writer};
use duffos_fs::Timestamp;
use duffos_lang::tr;

use crate::drivers::disk::{DiskRef, OutOfReach};
use crate::fs::open::Encryption;
use crate::gui::desktop::{self, Notification};
use crate::klog::{self, log_info, log_ok, log_warn};
use crate::sync::HardwareCell;
use crate::{VERSION, fs, panic, random, time};

/// The file that a panic writes to.
const RAW: &str = "/System/Logs/failure.raw";
/// What becomes of it.
const NAMES: report::Names<'static> = report::Names {
    unfinished: "/System/Logs/failure.new",
    last: "/System/Logs/failure.txt",
    before: "/System/Logs/failure-1.txt",
};
/// How long the file system is waited for at the start, where nobody uses it yet.
const BUSY_MS: u64 = 250;

/// Where the report of a panic goes: [`STATE`] says whether it does. All of it is in
/// plain numbers, which cannot be read in a wrong way whatever is in them, and the
/// last one is the checksum of the others.
static NOTE: [AtomicU64; WORDS + 1] = [const { AtomicU64::new(0) }; WORDS + 1];
/// The address of the [`DiskRef`], which is never given back; the first sector; the
/// key of the file in two halves; when the system was started; and if the volume is
/// encrypted the address of the [`Xts`], which is given back at the end ([`stop`]), with the
/// first sector that is encrypted and their number. Otherwise these are zeros.
const WORDS: usize = 8;
/// Which of them is the address of the cipher.
const CIPHER: usize = 5;

/// One of the following.
static STATE: AtomicU8 = AtomicU8::new(TOO_EARLY);
const TOO_EARLY: u8 = 0;
const NOTED: u8 = 1;
const IN_MEMORY: u8 = 2;
const NO_DRIVER: u8 = 3;
const NO_FILE: u8 = 4;
const STOPPED: u8 = 5;

/// Memory for [`Writer`].
static ROOM: HardwareCell<Room> = HardwareCell::new(Room::new());
/// Memory for [`Encrypted`].
static UNITS: HardwareCell<[[u8; UNIT]; UNITS_WITHOUT_HEAP]> = HardwareCell::new([[0; UNIT]; UNITS_WITHOUT_HEAP]);

/// Whether the last start has left a report behind: one of the following.
static LAST_START: AtomicU8 = AtomicU8::new(ENDED_WELL);
const ENDED_WELL: u8 = 0;
const FAILED: u8 = 1;
const FAILED_AND_LOST: u8 = 2;

/// Why the report of a panic is not on the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSaved {
    /// The start had not come to the disks yet.
    TooEarly,
    /// The system runs from an image in memory.
    InMemory,
    /// The driver of the disk does not work after a panic.
    NoDriver,
    /// The start could not make the file.
    NoFile,
    /// The shutdown was past the disks already.
    Stopped,
    /// Something has written over what was noted at the start.
    Damaged,
    /// Another processor runs on, and may be at the disk.
    NotAlone,
    Disk(OutOfReach),
    Report(NotWritten),
}

impl fmt::Display for NotSaved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NotSaved::TooEarly => "the system had not come to its disk yet",
            NotSaved::InMemory => "the system runs from memory",
            NotSaved::NoDriver => "that is not possible on a USB disk",
            NotSaved::NoFile => "there is no file for it on the disk",
            NotSaved::Stopped => "the disk has been stopped already",
            NotSaved::Damaged => "the note of where it goes is damaged",
            NotSaved::NotAlone => "another processor did not stop",
            NotSaved::Disk(error) => return error.fmt(f),
            NotSaved::Report(error) => return error.fmt(f),
        })
    }
}

/// Where a report goes, once it is known that the note is what it was.
struct Target {
    disk: &'static DiskRef,
    /// What the report goes through, if the volume is encrypted.
    encryption: Option<Through>,
    /// The first sector is counted from the start of the disk, or from the first one that is
    /// encrypted.
    place: report::Place,
    /// `None` if the computer has no clock that knows it.
    started: Option<Timestamp>,
}

/// The cipher of the volume, and the sectors on the disk that it is for: the first one and
/// their number.
#[derive(Clone, Copy)]
struct Through {
    cipher: &'static Xts,
    first: u64,
    sectors: u64,
}

fn checksum(words: &[u64; WORDS]) -> u64 {
    let mut sum = Crc32::new();
    words.iter().for_each(|word| sum.add(&word.to_le_bytes()));
    // So that a note of nothing but zeros is not a good one.
    u64::from(sum.value()) | 1 << 32
}

fn note(words: [u64; WORDS]) {
    for (word, value) in NOTE.iter().zip(words.into_iter().chain([checksum(&words)])) {
        word.store(value, Ordering::Relaxed);
    }
}

/// The time in a number that is zero for none.
fn as_number(time: Timestamp) -> u64 {
    if time == Timestamp::EPOCH {
        return 0;
    }
    let bytes = [time.month, time.day, time.hour, time.minute, time.second];
    bytes.into_iter().fold(u64::from(time.year), |number, byte| number << 8 | u64::from(byte))
}

fn as_time(number: u64) -> Option<Timestamp> {
    let [_, high, low, month, day, hour, minute, second] = number.to_be_bytes();
    let year = u16::from_be_bytes([high, low]);
    (number != 0).then_some(Timestamp { year, month, day, hour, minute, second })
}

impl Target {
    /// What was noted at the start.
    fn find() -> Result<Self, NotSaved> {
        match STATE.load(Ordering::Acquire) {
            NOTED => {}
            TOO_EARLY => return Err(NotSaved::TooEarly),
            IN_MEMORY => return Err(NotSaved::InMemory),
            NO_DRIVER => return Err(NotSaved::NoDriver),
            NO_FILE => return Err(NotSaved::NoFile),
            STOPPED => return Err(NotSaved::Stopped),
            _ => return Err(NotSaved::Damaged),
        }
        let words: [u64; WORDS] = core::array::from_fn(|index| NOTE[index].load(Ordering::Relaxed));
        if NOTE[WORDS].load(Ordering::Relaxed) != checksum(&words) {
            return Err(NotSaved::Damaged);
        }
        let [disk, first, key, more_key, started, cipher, first_encrypted, sectors] = words;
        let mut place = report::Place { first, key: report::Key::default() };
        place.key[..8].copy_from_slice(&key.to_le_bytes());
        place.key[8..].copy_from_slice(&more_key.to_le_bytes());
        Ok(Self {
            // SAFETY: the checksum is that of numbers which `start` has written, and it
            // has taken this one from a reference that is good for ever.
            disk: unsafe { &*(disk as *const DiskRef) },
            encryption: (cipher != 0).then(|| Through {
                // SAFETY: as above; this one is good until `stop` gives it back, which has
                // changed `STATE` before.
                cipher: unsafe { &*(cipher as *const Xts) },
                first: first_encrypted,
                sectors,
            }),
            place,
            started: as_time(started),
        })
    }

    fn note(&self) {
        let (key, more_key) = self.place.key.split_at(8);
        let half = |bytes: &[u8]| bytes.iter().rev().fold(0, |number, byte| number << 8 | u64::from(*byte));
        note([
            &raw const *self.disk as u64,
            self.place.first,
            half(key),
            half(more_key),
            self.started.map_or(0, as_number),
            self.encryption.map_or(0, |through| &raw const *through.cipher as u64),
            self.encryption.map_or(0, |through| through.first),
            self.encryption.map_or(0, |through| through.sectors),
        ]);
    }
}

/// Looks whether the last start has left a report behind, and gets ready for the next
/// one. `disk` is the one with the root volume, which begins at its sector `first` and may be
/// encrypted.
///
/// Mostly there is nothing to write: the file is there and empty.
pub fn start(disk: DiskRef, first: u64, encryption: Option<Encryption>) {
    if *disk.place() == Place::Memory {
        STATE.store(IN_MEMORY, Ordering::Release);
        log_info!("The report of a panic will not be saved: / is in memory only");
        return;
    }
    // A volume that is damaged or that a newer version has made is not written to
    // past its file system either.
    if fs::only_to_read().is_some() {
        STATE.store(NO_FILE, Ordering::Release);
        log_info!("The report of a panic will not be saved: nothing can be changed on /");
        return;
    }
    let works = matches!(disk.place(), Place::Sata { .. } | Place::Nvme { .. });
    let mut key = report::Key::default();
    random::fill(&mut key);
    let mut found = None;
    let mut kept = Ok(());
    let mut place = None;
    let done = fs::quietly(BUSY_MS, |volume| {
        match report::look(volume, RAW)? {
            Found::Ready(ready) => {
                place = Some(ready);
                return Ok(());
            }
            Found::Nothing if !works => return Ok(()),
            Found::Nothing => {}
            Found::Report(report) => {
                kept = report::keep(volume, &text_of(&report), &NAMES);
                found = Some(report);
                // It stays where it is, and the next start tries again.
                kept?;
            }
        }
        if works {
            place = Some(report::make(volume, RAW, key)?);
            Ok(())
        } else {
            // It came from another computer, or from another connector of this one.
            volume.remove(RAW)
        }
    });
    if let Some(report) = &found {
        let reason = reason_of(&report.text);
        match kept {
            Ok(()) => log_warn!(
                "The last start ended with a fault of the system: {reason}; the report is {}",
                NAMES.last
            ),
            Err(error) => log_warn!(
                "The last start ended with a fault of the system: {reason}; its report cannot be written to {} ({error})",
                NAMES.last
            ),
        }
        LAST_START.store(if kept.is_ok() { FAILED } else { FAILED_AND_LOST }, Ordering::Relaxed);
    }
    if !works {
        STATE.store(NO_DRIVER, Ordering::Release);
        log_info!("The report of a panic will not be saved: that is not possible on a USB disk");
        return;
    }
    let place = match (done, place) {
        (Some(Ok(())), Some(place)) => place,
        (done, _) => {
            STATE.store(NO_FILE, Ordering::Release);
            let why = match done {
                Some(Err(error)) => Cow::Owned(alloc::format!("{error}")),
                _ => Cow::Borrowed("the file system is in use"),
            };
            log_warn!("Report of a panic — {RAW}: {why}; it will not be saved");
            return;
        }
    };
    let started = fs::clock();
    let encryption = encryption.map(|encryption| Through {
        // SAFETY: a reference that was just made of an `Arc` is good until that is given back,
        // which `stop` does.
        cipher: unsafe { &*Arc::into_raw(encryption.cipher) },
        first: first + encryption.first,
        sectors: encryption.sectors,
    });
    // Where the sectors are counted from that the file system knows.
    let begin = encryption.map_or(first, |through| through.first);
    let target = Target {
        disk: Box::leak(Box::new(disk)),
        encryption,
        place: match encryption {
            Some(_) => place,
            None => report::Place { first: begin + place.first, ..place },
        },
        started: (started != Timestamp::EPOCH).then_some(started),
    };
    target.note();
    STATE.store(NOTED, Ordering::Release);
    log_ok!(
        "Made room on the disk for the report of a panic ({RAW}, {} KiB from sector {} of disk {}{})",
        report::BYTES / 1024,
        begin + place.first,
        target.disk.number(),
        if encryption.is_some() { ", encrypted" } else { "" }
    );
}

/// The text of the file that is made of a report.
fn text_of(report: &Report) -> Cow<'_, str> {
    if report.whole {
        return Cow::Borrowed(&report.text);
    }
    Cow::Owned(alloc::format!("{}\n\n(The rest of the report is damaged on the disk.)\n", report.text))
}

/// Why the system has stopped, as the report says it.
fn reason_of(text: &str) -> &str {
    text.lines().find_map(|line| line.strip_prefix("Reason:")).map_or("the reason is not known", str::trim)
}

/// Tells the user that the system stopped with an error the last time, if it did.
/// Like the notice about a disk that was repaired, this waits until it is known in
/// which language.
pub fn tell_of_the_report() {
    let text = match LAST_START.swap(ENDED_WELL, Ordering::Relaxed) {
        ENDED_WELL => return,
        FAILED => tr("What is known about it is in the file /System/Logs/failure.txt."),
        _ => tr("The report about it could not be saved. Is there room on the disk?"),
    };
    desktop::notify_as(Kind::Warning, Notification {
        title: tr("DuffOS stopped with an error the last time"),
        text,
    });
}

/// From here on no report is saved: the disks are about to be stopped. If the volume is
/// encrypted, the cipher that the report would have gone through is given back.
pub fn stop() {
    let words: [u64; WORDS] = core::array::from_fn(|index| NOTE[index].load(Ordering::Relaxed));
    let is_whole = NOTE[WORDS].load(Ordering::Relaxed) == checksum(&words);
    if STATE.compare_exchange(NOTED, STOPPED, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    log_ok!("Stopped keeping room for the report of a panic");
    if is_whole && words[CIPHER] != 0 {
        // SAFETY: the checksum says that `start` has written this number, and it is that of an
        // `Arc` it has kept. Only the one who changes the state gives it back, and nobody
        // looks for it from then on: a panic halts the other processors first, so it finds the
        // state as it is now.
        drop(unsafe { Arc::from_raw(words[CIPHER] as *const Xts) });
    }
}

/// Whether there is a place for a report, so that it is worth telling the user to
/// wait for a moment.
pub fn has_room() -> bool {
    Target::find().is_ok()
}

/// Writes text to the report. Why that does not work any more the [`Writer`] says at
/// the end.
struct Pen<'a, D: BlockDevice>(Writer<'a, D>);

impl<D: BlockDevice> Write for Pen<'_, D> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.add(text).map_err(|_| fmt::Error)
    }
}

impl<D: BlockDevice> Pen<'_, D> {
    /// Everything there is to say about a panic: `shown` is what is on the screen.
    fn write_all(&mut self, started: Option<Timestamp>, shown: &str) -> fmt::Result {
        writeln!(self, "DuffOS {VERSION} stopped with an error.")?;
        let seconds = time::uptime_ms() / 1000;
        match started {
            Some(started) => writeln!(self, "It was started at {started} and had run for {seconds} seconds.")?,
            None => writeln!(self, "It had run for {seconds} seconds.")?,
        }
        writeln!(self, "\n{shown}")?;
        writeln!(self, "\nThe last lines of the log:")?;
        let left = self.0.left();
        if !klog::last_lines_in_emergency(left, |line| {
            let _ = writeln!(self, "{line}");
        }) {
            writeln!(self, "(It was in use at that moment. Most of it is in /System/Logs/log-1.txt.)")?;
        }
        Ok(())
    }
}

/// Saves the report of a panic. For [`crate::panic`] alone, after everything has been
/// shown: `shown` is that.
pub fn save(shown: &str) -> Result<(), NotSaved> {
    if !panic::is_alone() {
        return Err(NotSaved::NotAlone);
    }
    let target = Target::find()?;
    let written = target.disk.after_panic(|disk| match target.encryption {
        None => write_to(disk, &target, shown),
        Some(Through { cipher, first, sectors }) => {
            // SAFETY: there is one panic, and it saves its report once.
            let units = unsafe { &mut *UNITS.get() };
            write_to(Encrypted::without_heap(disk, cipher, (first, sectors), units)?, &target, shown)
        }
    });
    written.map_err(NotSaved::Disk)?.map_err(NotSaved::Report)
}

/// Writes the report to its place on `device`: the disk, or the encrypted part of it.
fn write_to(device: impl BlockDevice, target: &Target, shown: &str) -> Result<(), NotWritten> {
    // SAFETY: there is one panic, and it saves its report once.
    let room = unsafe { &mut *ROOM.get() };
    let mut pen = Pen(Writer::begin(device, target.place, room)?);
    // What went wrong comes out at the end.
    let _ = pen.write_all(target.started, shown);
    pen.0.finish()
}

/// Test builds only: what a mistake in the kernel could do to the note, and a disk
/// that is in use when the kernel panics.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use super::*;

    /// Changes one bit of the note.
    pub fn damage() -> bool {
        NOTE[1].fetch_xor(1 << 7, Ordering::Relaxed);
        Target::find().is_err()
    }

    /// Notes the beginning of the disk, and that as well as if the start had done it. If
    /// the kernel believed it, there would be no partition table any more. `false` if
    /// there is no note.
    pub fn mislead() -> bool {
        let Ok(mut target) = Target::find() else {
            return false;
        };
        target.place.first = 0;
        target.note();
        true
    }

    /// The disk with the note.
    pub fn disk() -> Option<&'static DiskRef> {
        Target::find().ok().map(|target| target.disk)
    }
}
