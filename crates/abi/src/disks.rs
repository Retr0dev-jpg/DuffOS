//! Disks as such, and how this system was started: what a program needs that
//! installs a system, repairs one or divides a disk.

use crate::{Plain, SystemInfo};

/// Numbers of the calls about disks, [`crate::call::DISK_LIST`] and those behind it.
/// A sector is 512 bytes in all of them, whatever the disk has.
pub mod disk {
    /// Flags of a [`crate::DiskRecord`]: it is meant to be taken out, as a stick is.
    pub const REMOVABLE: u32 = 1 << 0;
    /// The volume that the system runs from is on it.
    pub const HOLDS_ROOT: u32 = 1 << 1;
    /// The firmware has started the system from it. That can be another disk than
    /// the one with the volume.
    pub const STARTED_FROM: u32 = 1 << 2;
    /// Its medium is write-protected: it can only be read.
    pub const WRITE_PROTECTED: u32 = 1 << 3;

    /// How a disk is connected. The one in memory is the image that a live medium
    /// has brought along: it is gone at the next start.
    pub const BUS_SATA: u32 = 1;
    pub const BUS_USB: u32 = 2;
    pub const BUS_NVME: u32 = 3;
    pub const BUS_MEMORY: u32 = 4;

    /// In the place of the number of a disk: none.
    pub const NONE: u32 = u32::MAX;

    /// A flag for [`crate::call::DISK_CLAIM`]: the volumes that are open there are closed first.
    pub const CLOSE_VOLUMES: u64 = 1 << 0;

    /// The most bytes one call reads or writes.
    pub const MAX_BYTES: usize = 1 << 20;
    /// How many parts of disks a program can have claimed at once.
    pub const MAX_CLAIMS: usize = 8;
}

/// A disk, as [`crate::call::DISK_LIST`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct DiskRecord {
    /// Its size, in sectors of 512 bytes.
    pub sectors: u64,
    /// The number the calls know it by. When the disk is taken away, another one can get
    /// it; see [`super::call::DISK_LIST`].
    pub number: u32,
    /// Flags of [`disk`]: [`disk::REMOVABLE`] and the ones after it.
    pub flags: u32,
    /// How it is connected: [`disk::BUS_SATA`] and the ones after it.
    pub bus: u32,
    /// The size of its own sectors in bytes, which is the smallest piece that can be
    /// claimed: 512, 1024, 2048 or 4096.
    pub sector_bytes: u32,
    /// Lengths of the two texts that follow, in bytes.
    pub name_len: u32,
    pub serial_len: u32,
    /// What the disk calls itself.
    pub name: [u8; 64],
    /// Its serial number. Empty if it does not say one.
    pub serial: [u8; 32],
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for DiskRecord {}

impl DiskRecord {
    /// A record with nothing in it, to be filled.
    pub const fn empty() -> Self {
        Self {
            sectors: 0,
            number: disk::NONE,
            flags: 0,
            bus: 0,
            sector_bytes: 0,
            name_len: 0,
            serial_len: 0,
            name: [0; 64],
            serial: [0; 32],
        }
    }

    /// What the disk calls itself, as text.
    pub fn name(&self) -> &str {
        text(&self.name, self.name_len)
    }

    /// Its serial number, as text.
    pub fn serial(&self) -> &str {
        text(&self.serial, self.serial_len)
    }

    /// Puts the two texts into the record, each cut where its field ends.
    pub fn set_texts(&mut self, name: &str, serial: &str) {
        self.name_len = SystemInfo::put_text(&mut self.name, name);
        self.serial_len = SystemInfo::put_text(&mut self.serial, serial);
    }
}

/// Numbers of a [`crate::BootInfo`].
pub mod boot {
    /// Flags: the boot manager of DuffOS has started the system, so there is a record
    /// of what to start.
    pub const MANAGER: u32 = 1 << 0;
    /// Safe mode: only what is needed to put something right is running.
    pub const SAFE: u32 = 1 << 1;
    /// The system was started to be put right. That is always safe mode as well.
    pub const RECOVERY: u32 = 1 << 2;
    /// This is the first start of a new version.
    pub const TRIAL: u32 = 1 << 3;
    /// The first start of a new version has failed, and this is the one from before.
    pub const WENT_BACK: u32 = 1 << 4;
    /// The volume of the system is in memory: it was started from a live medium.
    pub const LIVE: u32 = 1 << 5;
    /// This is the first start of a new version, and it has not shown yet that it works:
    /// if it ends now in any other way than it should, the next start is one of the version
    /// before.
    pub const ON_TRIAL: u32 = 1 << 6;
    /// The variables of the firmware are not used, because two starts ended when it was asked for
    /// them ([`crate::call::FIRMWARE_AGAIN`]).
    pub const FIRMWARE_LEFT_ALONE: u32 = 1 << 7;

    /// Whether the firmware only starts what is signed: it knows no such thing, it
    /// starts anything, it does not, or it has no keys yet.
    pub const SECURE_BOOT_NOT_OFFERED: u32 = 0;
    pub const SECURE_BOOT_OFF: u32 = 1;
    pub const SECURE_BOOT_ON: u32 = 2;
    pub const SECURE_BOOT_SETUP: u32 = 3;

    /// What the next start can be asked for with [`crate::call::BOOT_NEXT`], and only that
    /// one: nothing, so that it is like any other,
    pub const NEXT_NOTHING: u32 = 0;
    /// safe mode,
    pub const NEXT_SAFE: u32 = 1;
    /// the program for putting something right, in safe mode as well,
    pub const NEXT_RECOVERY: u32 = 2;
    /// the list of what can be started,
    pub const NEXT_CHOICES: u32 = 3;
    /// the version before this one,
    pub const NEXT_PREVIOUS: u32 = 4;
    /// the settings of the firmware,
    pub const NEXT_FIRMWARE: u32 = 5;
    /// a start like any other that looks for damage on the volume of the system.
    pub const NEXT_CHECK: u32 = 6;
}

/// How this system was started, as [`crate::call::BOOT_INFO`] writes it. It may get
/// more fields at its end: the system writes as much of it as the program has room for.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct BootInfo {
    /// Flags of [`boot`]: [`boot::MANAGER`] and the ones after it.
    pub flags: u32,
    /// [`boot::SECURE_BOOT_NOT_OFFERED`] or one of those after it.
    pub secure_boot: u32,
    /// The disk that the firmware has started the system from, [`disk::NONE`] if it is
    /// not among those of [`crate::call::DISK_LIST`], as a CD is not.
    pub boot_disk: u32,
    /// The partition of that disk with the boot files, counted from one; zero if the
    /// firmware names none.
    pub boot_partition: u32,
    /// Where the partition is, in sectors of 512 bytes.
    pub boot_first: u64,
    pub boot_sectors: u64,
    /// Its GUID; zeros if it has none, as on a disk with a table of the older kind.
    pub boot_guid: [u8; 16],
    /// The disk with the volume of the system, and the partition it is in. Without a
    /// volume, [`disk::NONE`] and zeros.
    pub root_disk: u32,
    pub root_partition: u32,
    pub root_guid: [u8; 16],
    /// With [`boot::WENT_BACK`]: the version whose first start has failed, filled up
    /// with zeros.
    pub refused: [u8; 24],
    /// The version one can go back to, filled up with zeros. Only what the boot manager
    /// has started knows of one, and not before this start has turned out to be good: some
    /// ten seconds after the desktop was there.
    pub before: [u8; 24],
    /// The last new version whose first start has failed, this time or earlier, until
    /// another one is tried.
    pub failed: [u8; 24],
    /// What the next start can be asked for on this computer: the bit with the number
    /// [`boot::NEXT_SAFE`] and those after it. [`boot::NEXT_PREVIOUS`] is among them once
    /// [`Self::before`] is known.
    pub offers: u32,
    /// What it was asked for until now: [`boot::NEXT_NOTHING`] or one of those after it.
    pub next: u32,
}

// SAFETY: as above.
unsafe impl Plain for BootInfo {}

impl BootInfo {
    /// A record that says nothing, to be filled.
    pub const fn empty() -> Self {
        Self {
            flags: 0,
            secure_boot: boot::SECURE_BOOT_NOT_OFFERED,
            boot_disk: disk::NONE,
            boot_partition: 0,
            boot_first: 0,
            boot_sectors: 0,
            boot_guid: [0; 16],
            root_disk: disk::NONE,
            root_partition: 0,
            root_guid: [0; 16],
            refused: [0; 24],
            before: [0; 24],
            failed: [0; 24],
            offers: 0,
            next: boot::NEXT_NOTHING,
        }
    }

    /// The version whose first start has failed, as text. Empty for none.
    pub fn refused(&self) -> &str {
        version(&self.refused)
    }

    /// The version one can go back to, as text. Empty for none.
    pub fn before(&self) -> &str {
        version(&self.before)
    }

    /// The last version whose first start has failed, as text. Empty for none.
    pub fn failed(&self) -> &str {
        version(&self.failed)
    }

    /// Puts the versions into the record, each cut where its field ends: those of
    /// [`Self::refused`], [`Self::before`] and [`Self::failed`].
    pub fn set_versions(&mut self, refused: &str, before: &str, failed: &str) {
        SystemInfo::put_text(&mut self.refused, refused);
        SystemInfo::put_text(&mut self.before, before);
        SystemInfo::put_text(&mut self.failed, failed);
    }
}

fn version(field: &[u8; 24]) -> &str {
    let len = field.iter().position(|&byte| byte == 0).unwrap_or(field.len());
    text(field, len as u32)
}

fn text(field: &[u8], len: u32) -> &str {
    let len = (len as usize).min(field.len());
    core::str::from_utf8(&field[..len]).unwrap_or("")
}
