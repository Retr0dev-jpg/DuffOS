//! The log on the disk: `/System/Logs/log.txt` is that of this start, and
//! `log-1.txt` and `log-2.txt` are those of the two before it.
//!
//! What the serial port shows nobody sees on an ordinary computer, and the
//! ring in memory ([`klog`]) is gone with the power. When something went wrong
//! these files say what happened before.
//!
//! The task `kernel` writes them, and nobody else: when the volume has been
//! mounted, when the desktop shows, soon after a warning, every few minutes if
//! there is anything new ([`duffos_kcore::logfile`] has the times), and at the
//! shutdown. It does that between its other work, when it holds no lock at all.
//! Whoever logs a line only leaves word, at most.
//!
//! The log must not do any harm. So a disk that has failed a request is left
//! alone for a while, even if the line about it is a warning; the first write
//! that fails is the last one; the last room on the volume belongs to others;
//! and each time the volume is left marked as clean, if it was before.
//!
//! On a live medium there is no file: its volume is in memory as well. Nor is
//! there one on a volume that can only be read.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_fs::disk::Place as DiskPlace;
use duffos_fs::{FsError, WriteMode};
use duffos_kcore::logfile::{Schedule, Sheet, Word};
use duffos_kcore::logring::Place;

use crate::arch::cpu;
use crate::drivers::disk::DiskRef;
use crate::klog::{self, log_info, log_ok, log_warn};
use crate::task::{self, TaskId};
use crate::{fs, sync, time};

/// The folder of the files, and the one it is in, which a volume of an early
/// DuffOS does not have.
const FOLDERS: [&str; 2] = ["/System", "/System/Logs"];
/// The files, from this start back.
const FILES: [&str; 3] = ["/System/Logs/log.txt", "/System/Logs/log-1.txt", "/System/Logs/log-2.txt"];

/// The lines go to the disk in pieces of up to this many bytes. The memory for
/// it is taken once, at the start: nothing may be missing when it matters.
const PIECE_BYTES: usize = 16 * 1024;
/// Nothing is written while less than this is free on the volume.
const ROOM_FOR_OTHERS: u64 = 1024 * 1024;
/// How long the task stays away from a volume that is in use, in milliseconds,
/// and how long it waits for one that is in use again after that.
const BUSY_MS: u64 = 250;

/// Whether there is a file for the log, so that the task `kernel` wants to hear
/// of warnings.
static KEPT: AtomicBool = AtomicBool::new(false);
/// What the task knows of warnings that are not in the file.
static WARNING: Word = Word::new();

/// Leaves word that there is a warning, once it is in the log.
pub fn expect_warning() {
    WARNING.leave();
}

/// Wakes the task that writes the file if there is a warning it does not know
/// of. An interrupt handler may do that. Whoever holds a spin lock may not: it
/// can be one that this takes as well. It is left to whoever logs the next line
/// then, or to the task when it looks by itself.
pub fn tell_of_warning() {
    let may_wake = || cpu::interrupts_enabled() || sync::spin_locks_held() == 0;
    if KEPT.load(Ordering::Relaxed) && may_wake() && WARNING.take() {
        task::wake_soon(TaskId::KERNEL);
    }
}

/// The file of this start.
pub struct LogFile {
    /// Before the first line that is not in it.
    at: Place,
    sheet: Sheet,
    schedule: Schedule,
    /// The disk it is on, and how many requests that has failed.
    disk: DiskRef,
    failures: u64,
    /// Room for what is written next.
    piece: Vec<u8>,
    /// Whether the user was told that there is too little room on the volume.
    told_of_room: bool,
    /// Whether the volume was in use when something was to be written last.
    was_in_use: bool,
}

impl LogFile {
    /// Puts the files of the last starts aside and begins a new one, on the
    /// root volume, which is on `disk`. What is in the log so far is written at
    /// once: should the start stand still later on, it is there to be read.
    pub fn start(disk: DiskRef) -> Option<Self> {
        if *disk.place() == DiskPlace::Memory {
            log_info!("The log is not written to a file: / is in memory only");
            return None;
        }
        if fs::only_to_read().is_some() {
            log_info!("The log is not written to a file: nothing can be changed on /");
            return None;
        }
        let mut piece = Vec::new();
        if piece.try_reserve_exact(PIECE_BYTES).is_err() {
            log_warn!("Log on disk — there is not enough memory for it");
            return None;
        }
        let failures = disk.failures();
        let mut file = Self {
            at: Place::START,
            sheet: Sheet::new(),
            schedule: Schedule::new(),
            disk,
            failures,
            piece,
            told_of_room: false,
            was_in_use: false,
        };
        let end = klog::end();
        let mut at = "";
        let begun = fs::quietly(BUSY_MS, |volume| {
            put_aside(volume, &mut at)?;
            at = FILES[0];
            file.write_to(volume, end)
        });
        match begun {
            // The rest waits until the desktop shows.
            Some(Ok(())) => {}
            // The next start may find room, or this one later on.
            Some(Err(error)) if error.is_full() && at == FILES[0] => file.tell_of_room(),
            Some(Err(error)) => {
                log_warn!("Log on disk — {at}: {error}; the log is not written to a file");
                return None;
            }
            None => {
                log_warn!("Log on disk — the file system is in use; the log is not written to a file");
                return None;
            }
        }
        log_ok!("Started log on disk ({})", FILES[0]);
        KEPT.store(true, Ordering::Relaxed);
        Some(file)
    }

    /// Writes what is due. Returns how many milliseconds there are until
    /// something is due again; `None` if nothing will be.
    ///
    /// Called by the task `kernel`, which has other things to do: a volume
    /// that is in use is not waited for, but for a moment if it was in use the
    /// last time as well. A program that writes without a pause never leaves it
    /// free, and a warning is not to wait until such a program is done.
    pub fn tick(&mut self) -> Option<u64> {
        if !KEPT.load(Ordering::Relaxed) || self.sheet.is_full() {
            return None;
        }
        let now = time::uptime_ms();
        let failures = self.disk.failures();
        if failures != self.failures {
            self.failures = failures;
            self.schedule.disk_failed(now);
        }
        if WARNING.look(|| klog::last_warning() > self.at.line()) {
            self.schedule.warned(now);
        }
        match self.schedule.due_in(now) {
            0 => {}
            wait => return Some(wait),
        }
        match self.write(if self.was_in_use { BUSY_MS } else { 0 }) {
            None => {
                self.was_in_use = true;
                Some(BUSY_MS)
            }
            // Somebody may have woken this task while the disk was at work, and
            // the driver has heard it. And a write that has failed can leave
            // the volume with something to look after. So the task looks at its
            // other work once more before it waits.
            Some(_) => Some(0),
        }
    }

    /// Writes the rest, at the shutdown. A volume that is in use is waited for,
    /// but not for longer than `timeout_ms` milliseconds.
    pub fn stop(mut self, timeout_ms: u64) {
        if !KEPT.swap(false, Ordering::Relaxed) {
            return;
        }
        match self.write(timeout_ms) {
            Some(true) => log_ok!("Stopped log on disk ({} KiB in {})", self.sheet.bytes().div_ceil(1024), FILES[0]),
            Some(false) => {}
            None => log_warn!("Log on disk — the file system is still in use; the last lines are not in the file"),
        }
    }

    /// Writes every line that is in the log by now and not in the file. `None`
    /// if the volume is in use for longer than `timeout_ms` milliseconds.
    /// `false` if it has failed: then there is no log on disk any more.
    fn write(&mut self, timeout_ms: u64) -> Option<bool> {
        // In this order: a warning that is not among these lines is told anew.
        WARNING.forget();
        let end = klog::end();
        if self.at.line() < end.line() && !self.sheet.is_full() {
            match fs::quietly(timeout_ms, |volume| self.write_to(volume, end))? {
                Ok(()) => {}
                Err(error) if error.is_full() => self.tell_of_room(),
                Err(error) => {
                    // Before the line about it, which is a warning.
                    KEPT.store(false, Ordering::Relaxed);
                    log_warn!("Log on disk — {error}; no more of the log is written to a file");
                    return Some(false);
                }
            }
        }
        self.was_in_use = false;
        self.schedule.done(time::uptime_ms());
        Some(true)
    }

    /// Says once that there is too little room on the volume.
    fn tell_of_room(&mut self) {
        if !self.told_of_room {
            self.told_of_room = true;
            log_info!("The disk is nearly full; the log is not written to a file while it is");
        }
    }

    /// Adds the lines up to `end` to the file, piece by piece.
    fn write_to(&mut self, volume: &mut fs::AnyVolume, end: Place) -> Result<(), FsError> {
        if volume.info()?.free_bytes < ROOM_FOR_OTHERS {
            return Err(FsError::NoSpace);
        }
        while self.at.line() < end.line() {
            self.piece.clear();
            let (at, sheet) = self.fill(end);
            if !self.piece.is_empty() {
                volume.write(FILES[0], &self.piece, WriteMode::Append)?;
            }
            (self.at, self.sheet) = (at, sheet);
        }
        Ok(())
    }

    /// Puts as many of the lines up to `end` into the piece as there is room
    /// for. Returns where that is in the log, and in the file.
    fn fill(&mut self, end: Place) -> (Place, Sheet) {
        let (mut at, mut sheet) = (self.at, self.sheet);
        let mut buffer = [0; klog::MAX_LINE];
        let piece = &mut self.piece;
        // A line, and one before it if there are some that are gone.
        while at.line() < end.line() && PIECE_BYTES - piece.len() >= 2 * (klog::MAX_LINE + Sheet::OVERHEAD) {
            let Some((text, line)) = klog::read(at, &mut buffer) else {
                return (end, sheet);
            };
            if line.missed != 0 {
                sheet.add(klog::missed_note(line.missed).as_str(), |bytes| piece.extend_from_slice(bytes));
            }
            sheet.add(text, |bytes| piece.extend_from_slice(bytes));
            at = line.next;
        }
        (at, sheet)
    }
}

/// Gives the files of the last starts their next names, which the oldest one
/// makes room for, and makes the folder if there is none. `at` is what it is
/// about at the moment, for the case that it fails.
fn put_aside(volume: &mut fs::AnyVolume, at: &mut &str) -> Result<(), FsError> {
    for folder in FOLDERS {
        *at = folder;
        match volume.metadata(folder) {
            Ok(found) if found.is_dir => {}
            Ok(_) => return Err(FsError::NotAFolder),
            Err(FsError::NotFound) => volume.create_dir(folder)?,
            Err(error) => return Err(error),
        }
    }
    for names in FILES.windows(2).rev() {
        *at = names[1];
        match volume.replace(names[0], names[1]) {
            // There were fewer starts, or somebody has deleted it.
            Ok(()) | Err(FsError::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
