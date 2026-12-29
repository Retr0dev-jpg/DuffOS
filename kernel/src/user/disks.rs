//! Disks as such, for the programs that install a system, repair one or divide a
//! disk: which there are, reading any sector, and writing to those a program has
//! claimed.
//!
//! # Claims
//!
//! A program that writes to a disk goes round the file system and everything it
//! keeps in order. So it has to say beforehand which part of the disk it means, and
//! gets it only if that is nobody else's: no sector of a volume that is mounted, and
//! none that another program has claimed ([`DiskRef::set_in_use`], which the volumes
//! go through as well). And as long as it has the part, no volume in it can be
//! mounted. What a program writes outside of its claims is refused, whatever it was
//! about, so that a wrong number in a program that divides disks costs an error and
//! not somebody's files.
//!
//! The system opens the volumes of a stick by itself. A program that wants to write to the
//! stick can have those closed that are in its way ([`abi::CLOSE_VOLUMES`]). They
//! are opened again when the claim goes back, if they are still what they were
//! ([`volumes::open_again`]).
//!
//! A claim is made of whole sectors of the disk. On one with sectors of 4096 bytes a
//! smaller piece could only be written together with what is beside it, and that may
//! be the volume.
//!
//! A claim goes back when the program says so, and at the latest when it ends,
//! however it ends ([`closed`]). A request that is under way at that moment keeps the
//! part until it is done.
//!
//! The table of partitions belongs to no volume. A program can claim it also on the
//! disk that the system runs from, to put something into free room there; what the
//! system has mounted stays where it is until the next start.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_abi::disk::{self as abi, MAX_BYTES, MAX_CLAIMS};
use duffos_abi::{DiskRecord, Error};
use duffos_fs::FsError;
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use duffos_fs::disk::Place;

use super::Process;
use super::access::{check, copy_in, copy_out, length, records_out};
use super::syscall::failed;
use crate::arch::cpu;
use crate::boot::origin;
use crate::drivers::disk::{self, DiskRef, InUse};
use crate::klog::log_info;
use crate::{rights, room};
use crate::sync::Mutex;
use crate::volumes;

/// What goes to a disk or comes from it in one request. Others that need the same disk
/// get their turn after each.
const PIECE_BYTES: usize = 128 * 1024;

/// How often it is tried to get a part of a disk that volumes have to be closed for.
const TRIES: u32 = 3;

/// A part of a disk that a program may write to.
struct Claim {
    disk: DiskRef,
    first: u64,
    sectors: u64,
    /// What was written there, for the log.
    written: AtomicU64,
    /// What the program is called, if it has ended without giving the part back.
    ended: Mutex<Option<String>>,
    /// Keeps everybody else away. Is there until the claim goes.
    in_use: Option<InUse>,
}

/// Nobody writes to the part any more: the program has given it back, or has ended, and what it
/// had asked for last is done.
impl Drop for Claim {
    fn drop(&mut self) {
        self.in_use = None;
        let disk = self.disk.clone();
        // Not in the line of the `match`: the lock would be held until the volumes are open.
        let ended = self.ended.lock().take();
        match ended {
            // Whoever gives it back finds the volumes open after that.
            None => volumes::open_again(&disk, None),
            // Here the end of a program would wait for the disk.
            Some(name) => volumes::run_aside(move || volumes::open_again(&disk, Some(&name))),
        }
    }
}

impl Claim {
    /// Whether all of a piece is in it. The piece has been found to end somewhere on
    /// the disk.
    fn holds(&self, first: u64, bytes: usize) -> bool {
        first >= self.first && first + (bytes / SECTOR_SIZE) as u64 <= self.first + self.sectors
    }
}

/// One line of the list of claims.
struct Entry {
    /// The number the program knows it by. No other claim ever had it.
    number: u64,
    program: u32,
    /// What the program calls itself, for whoever wants some of the same sectors.
    name: String,
    claim: Arc<Claim>,
}

/// The claims of all programs. The lock is let go of before a disk is asked for
/// anything.
static CLAIMS: Mutex<Vec<Entry>> = Mutex::new("disk-claims", Vec::new());
static NEXT_NUMBER: AtomicU64 = AtomicU64::new(1);

/// Fails unless the program may use disks as such.
///
/// Reading a disk goes round every rule there is about files, and writing to one round
/// all others. So it takes a program that comes with the system and, on a computer with
/// accounts, an administrator who has agreed. The list alone ([`list`]) does not.
fn allowed(process: &Process) -> Result<(), Error> {
    rights::administrator(process)
}

/// The disk with a number that a program has named.
///
/// The number of a disk that has been taken away is given to another one in time. A program
/// that has seen the first one in the list and not looked at the list since means that
/// one, and hears that it is gone.
fn disk_of(process: &Process, number: u64) -> Result<DiskRef, Error> {
    let number = usize::try_from(number).ok().filter(|&number| number < disk::count()).ok_or(Error::NoSuchDevice)?;
    cpu::speculation_barrier();
    disk::open(number).filter(|disk| disk.serial() < process.disks_known.load(Ordering::Relaxed)).ok_or(Error::DiskRemoved)
}

/// The length of a request, which is a number of whole sectors.
fn bytes_of_request(bytes: u64) -> Result<usize, Error> {
    let bytes = length(bytes)?;
    if bytes <= MAX_BYTES && bytes.is_multiple_of(SECTOR_SIZE) { Ok(bytes) } else { Err(Error::BadArgument) }
}

/// Room for one piece of a request.
fn piece(bytes: usize) -> Result<Vec<u8>, Error> {
    room::zeros(bytes.min(PIECE_BYTES)).map_err(|_| Error::NoMemory)
}

fn disk_failed(process: &Process, error: BlockError) -> Error {
    failed(process, FsError::Disk(error))
}

/// The disks that are there.
pub(super) fn list(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let root = origin::root().map(|root| root.disk);
    // Asked first: a disk that comes meanwhile is for the next time.
    let known = disk::registered();
    let mut records = Vec::new();
    for disk in (0..disk::count()).filter_map(disk::open).filter(|disk| !disk.is_gone() && disk.serial() < known) {
        let about = disk.about();
        let mut record = DiskRecord::empty();
        record.number = disk.number() as u32;
        record.sectors = disk.sector_count();
        record.sector_bytes = disk.native_sector_bytes();
        record.set_texts(&about.model, &about.serial);
        record.bus = match disk.place() {
            Place::Sata { .. } => abi::BUS_SATA,
            Place::Usb { .. } => abi::BUS_USB,
            Place::Nvme { .. } => abi::BUS_NVME,
            Place::Memory => abi::BUS_MEMORY,
            // No driver has disks there.
            Place::Cd | Place::Unknown => 0,
        };
        for (flag, is_set) in [
            (abi::REMOVABLE, about.removable),
            (abi::HOLDS_ROOT, root == Some(disk.number())),
            (abi::STARTED_FROM, origin::disk() == Some(disk.number())),
            (abi::WRITE_PROTECTED, disk.is_write_protected()),
        ] {
            if is_set {
                record.flags |= flag;
            }
        }
        room::push(&mut records, record).map_err(|_| Error::NoMemory)?;
    }
    let bytes = records_out(process, &records, buffer, buffer_len)?;
    if bytes <= buffer_len {
        process.note_disks(known);
    }
    Ok(bytes)
}

pub(super) fn read(process: &Process, number: u64, first: u64, buffer: u64, bytes: u64) -> Result<u64, Error> {
    allowed(process)?;
    let mut disk = disk_of(process, number)?;
    let bytes = bytes_of_request(bytes)?;
    // Asked here, because what a program gets wrong is no failure of the disk.
    check_range(disk.sector_count(), first, bytes).map_err(|error| disk_failed(process, error))?;
    check(process, buffer, bytes, true)?;
    let mut piece = piece(bytes)?;
    for done in (0..bytes).step_by(PIECE_BYTES) {
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        let piece = &mut piece[..(bytes - done).min(PIECE_BYTES)];
        disk.read(first + (done / SECTOR_SIZE) as u64, piece).map_err(|error| disk_failed(process, error))?;
        copy_out(process, buffer + done as u64, piece)?;
    }
    Ok(0)
}

pub(super) fn claim(process: &Process, number: u64, first: u64, sectors: u64, flags: u64) -> Result<u64, Error> {
    allowed(process)?;
    if flags & !abi::CLOSE_VOLUMES != 0 {
        return Err(Error::BadArgument);
    }
    let disk = disk_of(process, number)?;
    let whole = (disk.native_sector_bytes() as usize / SECTOR_SIZE) as u64;
    if sectors == 0 || !first.is_multiple_of(whole) || !sectors.is_multiple_of(whole) {
        return Err(Error::BadArgument);
    }
    if first.checked_add(sectors).is_none_or(|end| end > disk.sector_count()) {
        return Err(Error::DiskOutOfRange);
    }
    if disk.is_gone() {
        return Err(Error::DiskRemoved);
    }
    let in_use = match take(process, &disk, first, sectors, flags & abi::CLOSE_VOLUMES != 0) {
        Ok(in_use) => in_use,
        Err(error) => {
            // Nothing comes of it, so those that were closed for it are opened again.
            volumes::open_again(&disk, None);
            return Err(error);
        }
    };
    let claim = Arc::new(Claim {
        disk,
        first,
        sectors,
        written: AtomicU64::new(0),
        ended: Mutex::new("disk-claim-ended", None),
        in_use: Some(in_use),
    });
    let entry = Entry {
        number: NEXT_NUMBER.fetch_add(1, Ordering::Relaxed),
        program: process.id(),
        name: process.name().into(),
        claim: claim.clone(),
    };
    let number = entry.number;
    {
        let mut claims = CLAIMS.lock();
        if claims.iter().filter(|other| other.program == process.id()).count() >= MAX_CLAIMS {
            return Err(Error::TooManyOpen);
        }
        claims.try_reserve(1).map_err(|_| Error::NoMemory)?;
        claims.push(entry);
    }
    log_info!(
        "{} (program {}) may write to sectors {first} to {} of disk {}",
        process.name(),
        process.id(),
        first + sectors - 1,
        claim.disk.number()
    );
    Ok(number)
}

/// Takes these sectors from everybody else, and with `closes_volumes` from the volumes that are
/// open there as well.
fn take(process: &Process, disk: &DiskRef, first: u64, sectors: u64, closes_volumes: bool) -> Result<InUse, Error> {
    let mut tries = if closes_volumes { TRIES } else { 0 };
    loop {
        if let Some(in_use) = disk.set_in_use(first, sectors) {
            return Ok(in_use);
        }
        let program = who_has(disk, first, sectors);
        if tries == 0 || !program.is_empty() || process.is_killed() {
            process.set_detail(format_args!("{program}"));
            return Err(Error::InUse);
        }
        // Somebody may open one of them once more before the next look, so there are more tries.
        tries -= 1;
        volumes::make_room(disk, first, sectors)
            .map_err(|why| rights::refused_by(process, why.error, why.program))?;
    }
}

/// The program that has claimed some of these sectors, by the name it gives itself. Empty if
/// none has: then a volume lies there.
fn who_has(disk: &DiskRef, first: u64, sectors: u64) -> String {
    let is_there = |claim: &Claim| {
        claim.disk.serial() == disk.serial() && claim.first < first + sectors && first < claim.first + claim.sectors
    };
    CLAIMS.lock().iter().find(|entry| is_there(&entry.claim)).map(|entry| entry.name.clone()).unwrap_or_default()
}

/// The claim of the program with this number.
fn claim_of(process: &Process, number: u64) -> Result<Arc<Claim>, Error> {
    let claims = CLAIMS.lock();
    let entry = claims.iter().find(|entry| entry.number == number && entry.program == process.id()).ok_or(Error::BadHandle)?;
    cpu::speculation_barrier();
    Ok(entry.claim.clone())
}

pub(super) fn write(process: &Process, number: u64, first: u64, data: u64, bytes: u64) -> Result<u64, Error> {
    allowed(process)?;
    let claim = claim_of(process, number)?;
    let bytes = bytes_of_request(bytes)?;
    let mut disk = claim.disk.clone();
    check_range(disk.sector_count(), first, bytes).map_err(|error| disk_failed(process, error))?;
    if !claim.holds(first, bytes) {
        return Err(Error::NotAllowed);
    }
    // All of it, before the first sector is written.
    check(process, data, bytes, false)?;
    let mut piece = piece(bytes)?;
    for done in (0..bytes).step_by(PIECE_BYTES) {
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        let piece = &mut piece[..(bytes - done).min(PIECE_BYTES)];
        copy_in(process, data + done as u64, piece)?;
        let first = first + (done / SECTOR_SIZE) as u64;
        let written = disk.write(first, piece);
        // One that fails may have changed something as well, unless the disk takes nothing. Nobody opens
        // a volume there before this is told: the claim is kept until then.
        if written != Err(BlockError::WriteProtected) {
            volumes::is_written_to(&claim.disk, first, (piece.len() / SECTOR_SIZE) as u64);
        }
        written.map_err(|error| disk_failed(process, error))?;
        claim.written.fetch_add(piece.len() as u64, Ordering::Relaxed);
    }
    Ok(0)
}

pub(super) fn flush(process: &Process, number: u64) -> Result<u64, Error> {
    allowed(process)?;
    let claim = claim_of(process, number)?;
    claim.disk.clone().flush().map_err(|error| disk_failed(process, error))?;
    Ok(0)
}

pub(super) fn release(process: &Process, number: u64) -> Result<u64, Error> {
    allowed(process)?;
    let entry = {
        let mut claims = CLAIMS.lock();
        let place = claims.iter().position(|entry| entry.number == number && entry.program == process.id());
        let place = place.ok_or(Error::BadHandle)?;
        cpu::speculation_barrier();
        claims.swap_remove(place)
    };
    give_back(process, &entry);
    Ok(0)
}

/// Says in the log that the part of the disk is free as soon as the entry is gone.
fn give_back(process: &Process, entry: &Entry) {
    let Claim { disk, first, sectors, written, .. } = &*entry.claim;
    log_info!(
        "{} (program {}) has given back sectors {first} to {} of disk {} ({} KiB written)",
        process.name(),
        process.id(),
        first + sectors - 1,
        disk.number(),
        written.load(Ordering::Relaxed).div_ceil(1024)
    );
    // It may have become another disk by that: with other partitions, or with a volume.
    if written.load(Ordering::Relaxed) != 0 {
        volumes::disk_has_changed(Some(disk));
    }
}

/// Takes the claims of a program back that has ended.
pub(super) fn closed(process: &Process) {
    let own: Vec<Entry> = CLAIMS.lock().extract_if(.., |entry| entry.program == process.id()).collect();
    for entry in own {
        *entry.claim.ended.lock() = Some(entry.name.clone());
        give_back(process, &entry);
    }
}
