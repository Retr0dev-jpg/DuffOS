//! Disks as such, for programs of the system that install one, repair one or divide a
//! disk. Everything else about files is in [`crate::fs`].
//!
//! [`list`] tells which disks there are, and an [`OpenDisk`] is one of them as a
//! [`BlockDevice`], which is what `duffos-fs` works with. All of it can be read. To write
//! to a part of it a program has to claim that part first ([`OpenDisk::claim`]), and does
//! not get it if a volume that is mounted lies there or if another program has it. What
//! is outside of the claims cannot be written to.
//!
//! ```ignore
//! use duffos_fs::block::Partition;
//!
//! let mut disk = OpenDisk::new(&disk::list()?[1]);
//! disk.claim(first, sectors)?;
//! let partition = Partition::new(disk, first, sectors)?;
//! ```
//!
//! Numbers of sectors are in units of 512 bytes, whatever the disk has.
//!
//! Where a volume may be open that is in the way, [`OpenDisk::take`] closes it, and sees to
//! it that it is opened again if nothing comes of the matter.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::disk::{self as abi, MAX_BYTES};
use duffos_abi::{DiskRecord, Error, call, from_bytes};
pub use duffos_abi::disk::MAX_CLAIMS;
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use duffos_lang::{Name, Say, Speaker, say};

use crate::{fs, sys, volumes};

/// How a disk is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Sata,
    Usb,
    Nvme,
    /// It is in memory: the image that a live medium has brought along.
    Memory,
    /// In a way this program does not know.
    Other,
}

/// A disk of the computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    /// The number that the system knows it by, also in its log. When the disk is taken
    /// away another one can get it. Until this program has seen that one in the list, the
    /// number leads to the disk that is gone ([`Error::DiskRemoved`]).
    pub number: u32,
    /// What it calls itself.
    pub name: String,
    /// Empty if it does not say one.
    pub serial: String,
    pub bus: Bus,
    /// Its size, in units of 512 bytes.
    pub sectors: u64,
    /// The size of its own sectors in bytes. A claim begins and ends with one.
    pub sector_bytes: u32,
    /// Meant to be taken out, as a stick is.
    pub removable: bool,
    /// The volume that this system runs from is on it.
    pub holds_root: bool,
    /// The firmware has started this system from it.
    pub started_from: bool,
    /// Its medium is write-protected: whoever writes to it gets [`BlockError::WriteProtected`].
    pub is_write_protected: bool,
}

impl From<DiskRecord> for Disk {
    fn from(record: DiskRecord) -> Self {
        let has = |flag: u32| record.flags & flag != 0;
        Self {
            number: record.number,
            name: record.name().into(),
            serial: record.serial().into(),
            bus: match record.bus {
                abi::BUS_SATA => Bus::Sata,
                abi::BUS_USB => Bus::Usb,
                abi::BUS_NVME => Bus::Nvme,
                abi::BUS_MEMORY => Bus::Memory,
                _ => Bus::Other,
            },
            sectors: record.sectors,
            sector_bytes: record.sector_bytes,
            removable: has(abi::REMOVABLE),
            holds_root: has(abi::HOLDS_ROOT),
            started_from: has(abi::STARTED_FROM),
            is_write_protected: has(abi::WRITE_PROTECTED),
        }
    }
}

/// The disks that are there now, in the order of their numbers.
pub fn list() -> Result<Vec<Disk>, Error> {
    const RECORD: usize = core::mem::size_of::<DiskRecord>();
    let mut buffer = alloc::vec![0u8; 8 * RECORD];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which is
        // this function's.
        let needed = unsafe { sys::ask(call::DISK_LIST, [buffer_at, buffer_len, 0, 0, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            let records = buffer[..needed].as_chunks::<RECORD>().0;
            return Ok(records.iter().filter_map(|record| from_bytes::<DiskRecord>(record)).map(Disk::from).collect());
        }
        buffer.resize(needed, 0);
    }
}

/// A part of a disk that this program may write to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Claim {
    number: u64,
    first: u64,
    sectors: u64,
}

/// The claim that the sector `lba` is in, and how many of `bytes` bytes from there on.
fn claim_at(claims: &[Claim], lba: u64, bytes: usize) -> Option<(Claim, usize)> {
    let claim = claims.iter().find(|claim| lba >= claim.first && lba - claim.first < claim.sectors)?;
    let left = (claim.sectors - (lba - claim.first)).saturating_mul(SECTOR_SIZE as u64);
    Some((*claim, usize::try_from(left).map_or(bytes, |left| left.min(bytes))))
}

/// Whether every sector of a piece is in a claim, of one or of several that follow each
/// other.
fn is_claimed(claims: &[Claim], mut lba: u64, mut bytes: usize) -> bool {
    while bytes > 0 {
        let Some((_, length)) = claim_at(claims, lba, bytes) else {
            return false;
        };
        lba += (length / SECTOR_SIZE) as u64;
        bytes -= length;
    }
    true
}

/// A disk that this program uses. What it has claimed goes back to the system when this
/// is dropped, or when the program ends.
pub struct OpenDisk {
    number: u32,
    sectors: u64,
    sector_bytes: u32,
    claims: Vec<Claim>,
    /// The volumes that were closed to get the claims.
    closed: Vec<u32>,
    /// Something was written to the claims, or may have been.
    is_written: bool,
}

/// Why a part of a disk cannot be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotTaken {
    pub error: Error,
    /// The program that has it, by the name it gives itself.
    pub by: Option<String>,
}

impl NotTaken {
    /// To be made right after the call that has failed.
    pub fn of(error: Error) -> Self {
        let by = if error == Error::InUse { fs::error_detail() } else { String::new() };
        Self { error, by: Some(by).filter(|by| !by.is_empty()) }
    }
}

impl Say for NotTaken {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match &self.by {
            Some(program) => say!(to, "{program} is using it", program = Name(program)),
            None => self.error.say(to),
        }
    }
}

impl OpenDisk {
    /// For reading, at first.
    pub fn new(disk: &Disk) -> Self {
        Self {
            number: disk.number,
            sectors: disk.sectors,
            sector_bytes: disk.sector_bytes,
            claims: Vec::new(),
            closed: Vec::new(),
            is_written: false,
        }
    }

    /// The disk with claims on these parts, each by its first sector and how many it has, as
    /// [`Self::claim`] takes them.
    ///
    /// A volume that is open there is closed first. The system opens those of a stick by
    /// itself, and whoever wants to write to the stick has no use for that. It cannot be asked
    /// of him to close it: a stick that is ejected is gone until it is plugged in again, and
    /// that opens it once more. A volume that is in use stays open, and nobody gets its place.
    ///
    /// If the claims go back and nothing was written to them, somebody has thought better of
    /// it, and the volumes are opened again. After a write the system looks at the disk anew,
    /// and nobody knows whether they are still there.
    pub fn take(disk: &Disk, parts: &[(u64, u64)]) -> Result<Self, NotTaken> {
        let mut open = Self::new(disk);
        match open.claim_all(parts) {
            Ok(()) => return Ok(open),
            // A program has it, and no volume.
            Err(why) if why.error != Error::InUse || why.by.is_some() => return Err(why),
            Err(_) => open.release(),
        }
        let is_in_the_way = |volume: &volumes::Volume| {
            let holds = |&(first, sectors): &(u64, u64)| {
                first < volume.first_sector + volume.sectors && volume.first_sector < first + sectors
            };
            volume.disk == disk.number && volume.path.is_some() && !volume.is_root && parts.iter().any(holds)
        };
        for volume in volumes::list().map_err(NotTaken::of)?.iter().filter(|volume| is_in_the_way(volume)) {
            volumes::close(volume.id).map_err(NotTaken::of)?;
            open.closed.push(volume.id);
        }
        open.claim_all(parts)?;
        Ok(open)
    }

    fn claim_all(&mut self, parts: &[(u64, u64)]) -> Result<(), NotTaken> {
        parts.iter().try_for_each(|&(first, sectors)| self.claim(first, sectors)).map_err(NotTaken::of)
    }

    /// Takes a part of the disk to write to: `sectors` sectors from `first` on, which begin
    /// and end with a sector of the disk's own. [`Error::InUse`] if a volume that is
    /// mounted has some of them, or anybody who has claimed them; [`Error::TooManyOpen`]
    /// if this program has [`MAX_CLAIMS`] parts of disks already.
    pub fn claim(&mut self, first: u64, sectors: u64) -> Result<(), Error> {
        let number = sys::ask_plain(call::DISK_CLAIM, [self.number as u64, first, sectors, 0, 0, 0])?;
        self.claims.push(Claim { number, first, sectors });
        Ok(())
    }

    /// Gives everything back that was claimed, and opens the volumes that [`Self::take`] has
    /// closed if nothing was written. What was written and is to outlast a power
    /// cut needs a [`flush`](BlockDevice::flush) first.
    pub fn release(&mut self) {
        for claim in self.claims.drain(..) {
            let _ = sys::ask_plain(call::DISK_RELEASE, [claim.number, 0, 0, 0, 0, 0]);
        }
        for volume in self.closed.drain(..).filter(|_| !self.is_written) {
            // It is gone if its disk was taken out meanwhile.
            let _ = volumes::open(volume);
        }
    }
}

impl Drop for OpenDisk {
    fn drop(&mut self) {
        self.release();
    }
}

impl fmt::Debug for OpenDisk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "disk {} with {:?}", self.number, self.claims)
    }
}

/// The error of a system call as a block device names it.
fn device_error(error: Error) -> BlockError {
    match error {
        Error::DiskOutOfRange | Error::NotAllowed => BlockError::OutOfRange,
        Error::DiskTimeout => BlockError::Timeout,
        Error::DiskRemoved => BlockError::Removed,
        Error::Unsupported => BlockError::Unsupported,
        Error::ReadOnlyVolume => BlockError::WriteProtected,
        Error::NoMemory => BlockError::NoMemory,
        _ => BlockError::DeviceError,
    }
}

impl BlockDevice for OpenDisk {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn native_sector_bytes(&self) -> u32 {
        self.sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, buffer.len())?;
        for (index, piece) in buffer.chunks_mut(MAX_BYTES).enumerate() {
            let first = lba + (index * (MAX_BYTES / SECTOR_SIZE)) as u64;
            let (piece_at, piece_len) = sys::span_mut(piece);
            // SAFETY: the kernel writes `piece_len` bytes to the address, which are those of
            // the piece.
            unsafe { sys::ask(call::DISK_READ, [self.number as u64, first, piece_at, piece_len, 0, 0]) }
                .map_err(device_error)?;
        }
        Ok(())
    }

    /// What does not lie in the claims altogether is [`BlockError::OutOfRange`], and none of
    /// it is written.
    fn write(&mut self, mut lba: u64, mut data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, data.len())?;
        if !is_claimed(&self.claims, lba, data.len()) {
            return Err(BlockError::OutOfRange);
        }
        self.is_written = true;
        while !data.is_empty() {
            let (claim, length) = claim_at(&self.claims, lba, data.len().min(MAX_BYTES)).ok_or(BlockError::OutOfRange)?;
            let (piece, rest) = data.split_at(length);
            let (piece_at, piece_len) = sys::span(piece);
            // SAFETY: the kernel only reads the piece.
            unsafe { sys::ask(call::DISK_WRITE, [claim.number, lba, piece_at, piece_len, 0, 0]) }.map_err(device_error)?;
            lba += (length / SECTOR_SIZE) as u64;
            data = rest;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        // The whole disk commits what it has. Without a claim nothing was written.
        match self.claims.first() {
            Some(claim) => sys::ask_plain(call::DISK_FLUSH, [claim.number, 0, 0, 0, 0, 0]).map(|_| ()).map_err(device_error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_as_the_system_tells_of_it() {
        let mut record = DiskRecord::empty();
        record.set_texts("QEMU HARDDISK", "QM00001");
        (record.number, record.bus, record.sectors, record.sector_bytes) = (3, abi::BUS_USB, 4096, 512);
        record.flags = abi::REMOVABLE | abi::STARTED_FROM;
        let disk = Disk::from(record);
        assert_eq!((disk.name.as_str(), disk.serial.as_str()), ("QEMU HARDDISK", "QM00001"));
        assert_eq!((disk.number, disk.bus, disk.sectors), (3, Bus::Usb, 4096));
        assert!(disk.removable && disk.started_from && !disk.holds_root && !disk.is_write_protected);
        record.flags = abi::WRITE_PROTECTED;
        assert!(Disk::from(record).is_write_protected);
        record.bus = 77;
        assert_eq!(Disk::from(record).bus, Bus::Other);
    }

    #[test]
    fn a_piece_is_written_if_all_of_it_is_claimed() {
        let claim = |number, first, sectors| Claim { number, first, sectors };
        // Two that follow each other, in the order they were not claimed in, and one apart.
        let claims = [claim(1, 100, 50), claim(2, 50, 50), claim(3, 1000, 8)];
        for (lba, sectors, whole) in [
            (50, 100, true),
            (50, 101, false),
            (49, 1, false),
            (149, 1, true),
            (150, 1, false),
            (1000, 8, true),
            (999, 2, false),
            (0, 0, true),
        ] {
            assert_eq!(is_claimed(&claims, lba, sectors * SECTOR_SIZE), whole, "{sectors} from {lba}");
        }
        assert!(!is_claimed(&[], 0, SECTOR_SIZE));
        assert_eq!(claim_at(&claims, 90, 20 * SECTOR_SIZE), Some((claims[1], 10 * SECTOR_SIZE)));
        assert_eq!(claim_at(&claims, 100, 20 * SECTOR_SIZE), Some((claims[0], 20 * SECTOR_SIZE)));
        // As large as a disk can be.
        let whole = [claim(1, 0, u64::MAX)];
        assert_eq!(claim_at(&whole, 5, 1 << 20), Some((whole[0], 1 << 20)));
    }

    #[test]
    fn errors_keep_their_meaning() {
        for (error, block) in [
            (Error::DiskRemoved, BlockError::Removed),
            (Error::DiskTimeout, BlockError::Timeout),
            (Error::DiskDeviceError, BlockError::DeviceError),
            (Error::NotAllowed, BlockError::OutOfRange),
            (Error::ReadOnlyVolume, BlockError::WriteProtected),
            (Error::NoMemory, BlockError::NoMemory),
            (Error::Interrupted, BlockError::DeviceError),
        ] {
            assert_eq!(device_error(error), block);
        }
    }
}
