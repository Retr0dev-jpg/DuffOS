//! What an installation would do to a disk. Nothing is written before a person
//! has read it.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_boot::record::{Record, WAIT_BESIDE_OTHERS};
use duffos_boot::secure::SecureBoot;
use duffos_fs::duff::MAX_NAME_BYTES;
use duffos_fs::fat32::efi_partition_bytes;
use duffos_fs::gpt::Guid;
use duffos_fs::probe::Content;
use duffos_fs::{FsError, VolumeKind};
use duffos_lang::{Plain, Said, Say, Speaker, said, say};
use duffos_pack::compare_versions;

use crate::device::{MIB, Run};
use crate::efi::{self, EfiView, OwnFiles, Unusable, WithoutEntry};
use crate::lock;
use crate::look::{Closed, DiskView, Kind, Part, RootView, System, systems_of};
use crate::people::People;
use crate::source::Load;
use crate::swap;
use crate::volumes::Volumes;
use crate::words::{Size, joined};

/// The least a disk must have that DuffOS gets for itself, and the least room
/// beside other systems without an EFI partition.
const LEAST: u64 = 512 * MIB;
/// The least the volume of the system gets on a disk of its own.
const LEAST_ROOT: u64 = 300 * MIB;

/// What a person can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// DuffOS gets the whole disk.
    Erase,
    /// It gets this piece of the free room. Every partition stays.
    Beside(Run),
    /// The DuffOS on the partition with this number is put in order. What
    /// people have on it stays, and it stays the version that it is.
    Repair(u32),
    /// The same, and after that the next start tries the newer version of the system
    /// that this one is installed from, like any other update.
    Bring(u32),
}

impl Way {
    /// Whether this is about a DuffOS that is there already.
    pub fn is_repair(self) -> bool {
        matches!(self, Way::Repair(_) | Way::Bring(_))
    }
}

/// What a person wants, and what the plan has to know of the computer.
#[derive(Debug, Clone, Copy)]
pub struct Wish<'a> {
    pub way: Way,
    /// The file system of the volume of the system.
    pub kind: VolumeKind,
    /// How much memory the computer has, if a partition is to be made for
    /// memory that is moved to the disk.
    pub swap: Option<u64>,
    /// What is on the other disks of the computer.
    pub others: &'a [DiskView],
    /// The parts of this disk that are in use: volumes that are mounted.
    pub in_use: &'a [Run],
    /// Whether the firmware of the computer asks for signatures.
    pub secure_boot: SecureBoot,
    /// Whether the volume of a new system is to be encrypted.
    pub is_encrypted: bool,
}

impl Wish<'_> {
    /// Whether some of these sectors belong to a volume that is mounted.
    fn is_in_use(&self, run: Run) -> bool {
        self.in_use.iter().any(|used| used.first < run.end() && run.first < used.end())
    }
}

/// Why a wish cannot be granted. Nothing has been written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Obstacle {
    /// The disk is too small; it needs this many bytes.
    DiskTooSmall(u64),
    /// There is no free piece that is large enough: bytes that are needed, and
    /// those of the largest there is.
    NoRoom { needed: u64, largest: u64 },
    /// The piece that was chosen is too small, and there is a larger one: bytes
    /// that are needed, and those it has.
    PieceTooSmall { needed: u64, size: u64 },
    /// The piece that was chosen is not free, or it does not begin and end with
    /// a whole mebibyte.
    NotFree,
    /// A volume on the disk is in use, by the system that is running.
    InUse,
    Closed(Closed),
    /// Windows has encrypted a part of the disk, and nothing can go beside it.
    BitLocker,
    /// There is no such file system for the volume.
    NoSuchVolume,
    /// This file is too large for the file system.
    FileTooLarge(String),
    /// The name of this file or folder is too long for the file system.
    NameTooLong(String),
    /// This file or folder has a name that the system gives to none.
    Misnamed(String),
    /// There is more in this folder than one can have with FAT32.
    Overfull(String),
    /// There is no system to install from.
    NothingToInstall,
    /// There is no DuffOS on the partition.
    NoDuffOs,
    /// The DuffOS that is there is encrypted.
    Encrypted,
    /// Its volume cannot be opened. With the file system, if that is known.
    Damaged(Option<VolumeKind>, FsError),
    /// It lacks files, and there is no other DuffOS to take them from.
    NeedsMedium,
    /// The version that is there is later than the one that could be put in its
    /// place.
    Later { there: String, here: String },
    /// There is no EFI partition for the boot files and no room for one.
    NoEfi,
    /// The version that could be brought is not a later one, or a plain repair brings it.
    NothingNewer,
}

impl Say for Obstacle {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Obstacle::DiskTooSmall(needed) => {
                say!(to, "The disk is too small. DuffOS needs {needed}.", needed = Size(*needed))
            }
            Obstacle::NoRoom { needed, largest: 0 } => say!(
                to,
                "DuffOS needs {needed} that belong to no partition, and the partitions take all of the disk. Another system can make room: Windows in Disk Management with \"Shrink Volume\", Linux with its program for partitions.",
                needed = Size(*needed)
            ),
            Obstacle::NoRoom { needed, largest } => say!(
                to,
                "DuffOS needs {needed} that belong to no partition, in one piece, and the largest piece has {largest}. Another system can make room: Windows in Disk Management with \"Shrink Volume\", Linux with its program for partitions.",
                needed = Size(*needed),
                largest = Size(*largest)
            ),
            Obstacle::PieceTooSmall { needed, size } => say!(
                to,
                "DuffOS needs {needed}, and that part of the disk has {size}. There is a larger one.",
                needed = Size(*needed),
                size = Size(*size)
            ),
            Obstacle::NotFree => say!(to, "That part of the disk is not free."),
            Obstacle::InUse => say!(to, "DuffOS is running from this disk."),
            Obstacle::Closed(why @ Closed::Unreadable(_)) => {
                say!(to, "{why} It may be about to fail. Copy your files to another disk before you do anything else.", why = why)
            }
            Obstacle::Closed(why @ Closed::Spread) => why.say(to),
            Obstacle::Closed(why) => {
                say!(to, "{why} DuffOS can only be installed on it if everything on it is erased.", why = why)
            }
            Obstacle::BitLocker => say!(
                to,
                "A part of this disk is encrypted with BitLocker, and Windows can ask for the recovery key when another system starts first. Turn BitLocker off in Windows, and install DuffOS when Windows has finished decrypting."
            ),
            Obstacle::NoSuchVolume => say!(to, "This DuffOS cannot make a volume of that kind."),
            Obstacle::FileTooLarge(path) => {
                say!(to, "{path} is larger than 4 GB, which the new volume cannot hold.", path = Plain(path))
            }
            Obstacle::NameTooLong(path) => say!(
                to,
                "The name of {path} is too long for the new volume. Give it a shorter one, or choose FAT32.",
                path = Plain(path)
            ),
            Obstacle::Misnamed(path) => say!(
                to,
                "DuffOS cannot copy {path}: another system has given it a name that DuffOS does not allow. Give it another one.",
                path = Plain(path)
            ),
            Obstacle::Overfull(path) => say!(
                to,
                "There is more in {path} than a folder can have with FAT32. Move a part of it to another folder, or do not choose FAT32.",
                path = Plain(path)
            ),
            Obstacle::NothingToInstall => say!(to, "There is no system to install from."),
            Obstacle::NoDuffOs => say!(to, "There is no DuffOS on this partition."),
            Obstacle::Encrypted => say!(to, "The DuffOS on this partition is encrypted."),
            Obstacle::Damaged(Some(VolumeKind::Duff), error) => say!(
                to,
                "The volume of this DuffOS cannot be opened: {error}. No other system can read it, so try a later version of DuffOS before you give up the files on it.",
                error = error
            ),
            Obstacle::Damaged(_, error) => say!(
                to,
                "The volume of this DuffOS cannot be opened: {error}. Copy your files from it with another system before you install DuffOS again.",
                error = error
            ),
            Obstacle::NeedsMedium => {
                say!(to, "Files of this DuffOS are missing. Start the computer from the medium you installed it from, and repair it from there.")
            }
            Obstacle::Later { there, here } => say!(
                to,
                "The DuffOS on this partition is version {there}, and this one is only {here}. Use a medium with version {there} or a later one.",
                there = Plain(there),
                here = Plain(here)
            ),
            Obstacle::NoEfi => {
                say!(to, "There is no EFI partition that the boot files can go to, and no room for a new one.")
            }
            Obstacle::NothingNewer => say!(to, "This medium has no newer version of DuffOS."),
        }
    }
}

/// Where something goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// Into a new partition.
    New(Run),
    /// Into the partition with this number.
    Part(u32, Run),
}

impl Place {
    pub fn run(self) -> Run {
        match self {
            Place::New(run) | Place::Part(_, run) => run,
        }
    }

    pub fn new_run(self) -> Option<Run> {
        match self {
            Place::New(run) => Some(run),
            Place::Part(..) => None,
        }
    }
}

/// What happens to the files of the system that is repaired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mend {
    /// Nothing. The boot files come from its own volume.
    BootOnly,
    /// They are compared with those of the same version, and the ones that
    /// differ are replaced.
    Compare,
    /// They are replaced by those of another version.
    Replace,
}

/// Exactly what would be done. Only [`plan`] makes one, and
/// [`install`](crate::install()) does it, if the disk is still as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The disk as it was when the plan was made.
    pub(crate) view: DiskView,
    pub(crate) way: Way,
    /// The version that is on the disk afterwards.
    pub(crate) version: String,
    pub(crate) along: bool,
    pub(crate) people: People,
    pub(crate) kind: VolumeKind,
    /// The type of the partition with the volume of the system.
    pub(crate) root_type: Guid,
    /// Whether the volume is made as an encrypted one.
    pub(crate) is_encrypted: bool,
    pub(crate) efi: Place,
    pub(crate) root: Place,
    pub(crate) swap: Option<Run>,
    pub(crate) mend: Option<Mend>,
    /// The newer version that the next start tries, once the one that is there is in order.
    pub(crate) brings: Option<String>,
    /// The version of the system this one is repaired with, if it is another one.
    offered: Option<String>,
    /// The version that is there, if it is replaced by another one.
    replaced: Option<String>,
    /// Sectors at the end that the file system of the volume cannot use.
    unused: u64,
    /// Why the EFI partition that is there is not used, or not as it is.
    new_efi: Option<NewEfi>,
    /// The one that is there is used although it is not marked as closed.
    pub(crate) opens_efi: bool,
    /// The one that is there is made anew, because it is damaged. Whatever was
    /// on it is gone afterwards.
    pub(crate) renews_efi: bool,
    /// Seconds the choices are shown already, where the boot record that is there
    /// stays. Somebody may have changed them.
    kept_wait: Option<u8>,
    /// The other systems that are there afterwards.
    pub(crate) neighbours: Vec<System>,
    /// Whether the clock of the computer has the local time.
    pub(crate) local_clock: bool,
    /// Whether Windows has encrypted something that is there afterwards, on this
    /// disk or on another one.
    has_bitlocker: bool,
    /// Whether the firmware asks for signatures, and who has signed the boot files.
    secure_boot: SecureBoot,
    signed: Signed,
}

/// Whose signature for Secure Boot the boot files have.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Signed {
    Nobodys,
    Of(String),
    /// They come from the volume that is repaired, and nobody has looked at them yet.
    Unread,
}

impl Signed {
    fn of(load: &Load) -> Self {
        load.signer.clone().map_or(Signed::Nobodys, Signed::Of)
    }
}

/// Why a second EFI partition is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NewEfi {
    /// There is none.
    None,
    /// The one that is there cannot be used.
    Unusable(Unusable),
    /// Another DuffOS starts from the one that is there.
    Taken,
    /// It is in use.
    InUse,
}

/// Whose the files of DuffOS on an EFI partition are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// Of a system whose volume is on none of the disks any more.
    Nobodys,
    /// Of the one with this volume.
    Of(Guid),
    /// Of one of several, and nothing says of which.
    Unclear,
}

fn whose(own: &OwnFiles, view: &DiskView, others: &[DiskView]) -> Whose {
    match own.record.as_ref().and_then(|record| record.root()) {
        Some(id) => {
            let mut all = others.iter().chain([view]).flat_map(DiskView::roots);
            if all.any(|(_, root, _)| root == id) { Whose::Of(id) } else { Whose::Nobodys }
        }
        None => match view.roots().map(|(_, id, _)| id).collect::<Vec<_>>()[..] {
            [] => Whose::Nobodys,
            [id] => Whose::Of(id),
            _ => Whose::Unclear,
        },
    }
}

/// The sectors that a piece of free room must have for DuffOS to go there. With a
/// new EFI partition, if the one that is there cannot be used, they are more.
/// Which way the wish names does not matter.
pub fn least_beside(view: &DiskView, wish: &Wish<'_>, load: &Load) -> u64 {
    let is_in_use = |run: Run| wish.is_in_use(run);
    let new_efi = match choose_efi(view, wish, None, load.boot, false, &is_in_use) {
        Ok(_) => 0,
        Err(_) => efi_partition_bytes(view.sector_bytes) / 512,
    };
    LEAST.max(root_sectors(load, wish)) + new_efi
}

/// The sectors that the partition of a new volume must have for what is copied, in whole
/// mebibytes.
fn root_sectors(load: &Load, wish: &Wish<'_>) -> u64 {
    let (front, end_bytes) = if wish.is_encrypted { (lock::FRONT, lock::END_BYTES) } else { (0, 0) };
    (load.room(wish.kind) + end_bytes).div_ceil(512).next_multiple_of(MIB) + front
}

/// Works out what would be done to the disk. `load` is what would be copied;
/// a repair can do without.
pub fn plan(view: &DiskView, wish: &Wish<'_>, load: Option<&Load>, volumes: &dyn Volumes) -> Result<Plan, Obstacle> {
    let is_in_use = |run: Run| wish.is_in_use(run);
    if view.closed == Some(Closed::Spread) {
        return Err(Obstacle::Closed(Closed::Spread));
    }
    if let Way::Repair(number) | Way::Bring(number) = wish.way {
        return repair(view, wish, number, load, volumes, &is_in_use);
    }
    let load = load.ok_or(Obstacle::NothingToInstall)?;
    let mut root_type = volumes.partition_type(wish.kind).ok_or(Obstacle::NoSuchVolume)?;
    if wish.is_encrypted {
        // Other systems would offer to format one that they take for their own.
        root_type = Guid::DUFFOS_DATA;
    }
    // Whatever does not go onto the new volume has to be known now: when it is copied the disk
    // is erased already.
    if let Some(path) = &load.misnamed {
        return Err(Obstacle::Misnamed(path.clone()));
    }
    if wish.kind == VolumeKind::Fat32 {
        if load.largest.1 > u32::MAX as u64 {
            return Err(Obstacle::FileTooLarge(load.largest.0.clone()));
        }
        if let Some(path) = &load.overfull {
            return Err(Obstacle::Overfull(path.clone()));
        }
    }
    // FAT32 counts the characters of a name and DuffFS its bytes, which are more in most
    // languages.
    if wish.kind == VolumeKind::Duff && load.longest.1 > MAX_NAME_BYTES {
        return Err(Obstacle::NameTooLong(load.longest.0.clone()));
    }

    let new_efi = efi_partition_bytes(view.sector_bytes) / 512;
    let load_sectors = root_sectors(load, wish);
    let mut plan = Plan {
        view: view.clone(),
        way: wish.way,
        version: load.version.clone(),
        along: load.along,
        people: load.people,
        kind: wish.kind,
        root_type,
        is_encrypted: wish.is_encrypted,
        efi: Place::New(Run { first: 0, sectors: 0 }),
        root: Place::New(Run { first: 0, sectors: 0 }),
        swap: None,
        mend: None,
        brings: None,
        offered: None,
        replaced: None,
        unused: 0,
        new_efi: None,
        opens_efi: false,
        renews_efi: false,
        kept_wait: None,
        neighbours: Vec::new(),
        local_clock: wish.others.iter().any(DiskView::has_windows),
        has_bitlocker: wish.others.iter().any(DiskView::has_bitlocker),
        secure_boot: wish.secure_boot,
        signed: Signed::of(load),
    };
    let (room, least_root) = match wish.way {
        Way::Beside(run) => {
            if let Some(why) = view.closed {
                return Err(Obstacle::Closed(why));
            }
            if view.has_bitlocker() {
                return Err(Obstacle::BitLocker);
            }
            match choose_efi(view, wish, None, load.boot, false, &is_in_use) {
                Ok(part) => plan.efi = Place::Part(part.number, part.run),
                Err(why) => plan.new_efi = Some(why),
            }
            let needed = least_beside(view, wish, load) * 512;
            let largest = view.largest_free().map_or(0, |run| run.bytes());
            if largest < needed {
                return Err(Obstacle::NoRoom { needed, largest });
            }
            if !view.free.iter().any(|free| free.first <= run.first && run.end() <= free.end())
                || !run.first.is_multiple_of(MIB)
                || !run.sectors.is_multiple_of(MIB)
                || is_in_use(run)
            {
                return Err(Obstacle::NotFree);
            }
            if run.bytes() < needed {
                return Err(Obstacle::PieceTooSmall { needed, size: run.bytes() });
            }
            plan.neighbours = view.systems();
            plan.local_clock |= view.has_windows();
            (run, LEAST.max(load_sectors))
        }
        _ => {
            if wish.in_use.iter().any(|used| used.sectors > 0) {
                return Err(Obstacle::InUse);
            }
            // A mebibyte at either end is for the table.
            let least = LEAST_ROOT.max(load_sectors);
            let needed = LEAST.max(2 * MIB + new_efi + least);
            if view.sectors < needed {
                return Err(Obstacle::DiskTooSmall(needed * 512));
            }
            (Run::between(MIB, view.sectors / MIB * MIB - MIB), least)
        }
    };
    plan.divide(room, least_root, new_efi, wish.swap);
    plan.add_neighbours(wish.others);
    Ok(plan)
}

/// The EFI partition the boot files go to, which have `boot` bytes: for a new
/// system, or for the one with the volume `root`. One that somebody has left
/// open is only taken if there is no other way, `at_last`, or if DuffOS has
/// files there: then it writes to it at every start as it is. The one that
/// `root` starts from may have little room if there is no other way: what is
/// put there takes the place of what is there.
fn choose_efi<'a>(
    view: &'a DiskView,
    wish: &Wish<'_>,
    root: Option<Guid>,
    boot: u64,
    at_last: bool,
    is_in_use: &dyn Fn(Run) -> bool,
) -> Result<&'a Part, NewEfi> {
    let judge = |part: &Part, efi: &EfiView| {
        let whose = efi.own.as_ref().map(|own| whose(own, view, wish.others));
        let may_be_full = at_last && root.is_some_and(|root| whose == Some(Whose::Of(root)));
        if is_in_use(part.run) {
            Err(NewEfi::InUse)
        } else if let Some(why) = efi.unusable.filter(|why| !(may_be_full && matches!(why, Unusable::Full(_)))) {
            Err(NewEfi::Unusable(why))
        } else if efi.left_open && efi.own.is_none() && !at_last {
            Err(NewEfi::Unusable(Unusable::LeftOpen))
        } else if efi.free < boot * if may_be_full { 1 } else { efi::VERSIONS } {
            Err(NewEfi::Unusable(Unusable::Full(efi.free)))
        } else {
            match whose {
                Some(Whose::Of(id)) if Some(id) == root => Ok(true),
                Some(Whose::Of(_) | Whose::Unclear) => Err(NewEfi::Taken),
                Some(Whose::Nobodys) | None => Ok(false),
            }
        }
    };
    let mut why = NewEfi::None;
    let mut possible = None;
    for (part, efi) in view.efi_parts() {
        match judge(part, efi) {
            // It is the one the system started from until now.
            Ok(true) => return Ok(part),
            Ok(false) => possible = possible.or(Some(part)),
            Err(reason) => why = reason,
        }
    }
    possible.ok_or(why)
}

/// The most sectors a volume can have. FAT32 has 32 bits for the number of its
/// sectors, DuffFS for that of its blocks of 4 KiB.
fn most_sectors(kind: VolumeKind) -> u64 {
    let units = match kind {
        VolumeKind::Fat32 => 1,
        VolumeKind::Duff => 8,
    };
    u32::MAX as u64 * units / MIB * MIB
}

impl Plan {
    /// Divides the room: the EFI partition if there is to be a new one, the
    /// volume, and the room for memory.
    fn divide(&mut self, mut room: Run, least_root: u64, efi: u64, memory: Option<u64>) {
        if self.efi.new_run().is_some() {
            self.efi = Place::New(Run { first: room.first, sectors: efi });
            room = Run::between(room.first + efi, room.end());
        }
        let swap = memory.map_or(0, |memory| swap::sectors_for(memory, room.sectors));
        let swap = if room.sectors - swap < least_root { 0 } else { swap };
        let root = Run { first: room.first, sectors: (room.sectors - swap).min(most_sectors(self.kind)) };
        self.root = Place::New(root);
        self.swap = (swap > 0).then_some(Run { first: root.end(), sectors: swap });
        self.unused = room.sectors - swap - root.sectors;
    }

    /// Other systems on other disks are there afterwards as well. A DuffOS on
    /// one of them is the medium this one is installed from, as a rule.
    fn add_neighbours(&mut self, others: &[DiskView]) {
        for system in others.iter().flat_map(DiskView::systems) {
            if !matches!(system, System::DuffOs(_)) && !self.neighbours.contains(&system) {
                self.neighbours.push(system);
            }
        }
    }

    /// Seconds the choices are shown at every start.
    pub(crate) fn wait(&self) -> u8 {
        let usual = if self.neighbours.is_empty() && !self.has_stranger() { 0 } else { WAIT_BESIDE_OTHERS };
        self.kept_wait.unwrap_or(usual)
    }

    /// Whether a boot record stays, for the system on the volume `root`: it also
    /// says what was before, a version to go back to and whether starts have
    /// failed.
    pub(crate) fn keeps(&self, record: &Record, root: Guid) -> bool {
        record.root() == Some(root) && record.current() == Some(self.version.as_str())
    }

    /// Whether the firmware finds a program on this disk that is not of DuffOS:
    /// there is a system that nothing here knows by its name.
    fn has_stranger(&self) -> bool {
        self.way != Way::Erase && self.view.efi_parts().any(|(_, efi)| efi.without_entry == WithoutEntry::Another)
    }

    /// The parts of the disk that are written to, and no others. Whoever
    /// installs has to be allowed to write to all of them.
    pub fn writes(&self) -> Vec<Run> {
        if self.way == Way::Erase {
            return Vec::from([Run::between(0, self.view.sectors)]);
        }
        let mut writes = Vec::from([self.efi.run()]);
        if self.adds_partitions() || self.restores_table() {
            writes.extend(self.view.table_writes());
        }
        if self.mend != Some(Mend::BootOnly) || self.brings.is_some() {
            writes.push(self.root.run());
        }
        writes.extend(self.swap);
        writes
    }

    pub(crate) fn adds_partitions(&self) -> bool {
        self.efi.new_run().is_some() || self.root.new_run().is_some()
    }

    /// Whether the first copy of the partition table is damaged. The power may
    /// have gone while it was written, for the very DuffOS that is repaired.
    pub(crate) fn restores_table(&self) -> bool {
        self.view.can_restore && self.mend.is_some()
    }

    /// Whether the volume is known to be damaged, and is repaired. To bring a newer version it
    /// is opened in any case.
    fn mends_damage(&self) -> bool {
        let opened = match self.way {
            Way::Bring(number) => Some(number),
            Way::Repair(number) if self.mend != Some(Mend::BootOnly) => Some(number),
            _ => None,
        };
        self.view.roots().any(|(number, _, root)| opened == Some(number) && root.is_damaged)
    }

    /// The version that is on the disk afterwards.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The newer version that is there as well then, and that the next start tries.
    pub fn brings(&self) -> Option<&str> {
        self.brings.as_deref()
    }

    pub fn way(&self) -> Way {
        self.way
    }

    /// How many bytes the partition has that the new volume is made in, if it is to be
    /// encrypted. The [`Lock`](crate::Lock) has to be made for so many.
    pub fn encrypted_bytes(&self) -> Option<u64> {
        self.is_encrypted.then(|| self.root.run().sectors * 512)
    }

    /// What will be done, a sentence each, for a person to read before anything
    /// is written.
    pub fn in_words(&self) -> Vec<Said> {
        let mut words = Vec::new();
        match self.way {
            Way::Erase => {
                words.push(match self.view.losses() {
                    Some(losses) => said!("Everything on this disk is erased: {losses}.", losses = losses),
                    None => said!("This disk is empty, so nothing is lost."),
                });
                if self.view.has_linux_pool() {
                    words.push(said!(
                        "Linux can use this disk together with others (RAID or LVM). What is on those can be lost as well."
                    ));
                }
            }
            Way::Beside(run) => {
                words.push(said!("DuffOS goes into the free room of {size}.", size = Size::of(run)));
                words.push(said!("Every partition that is on the disk stays as it is, with all its files."));
            }
            Way::Repair(_) | Way::Bring(_) => self.say_repair(&mut words),
        }
        if self.mends_damage() {
            words.push(said!(
                "The volume of this DuffOS is damaged, and it is repaired first. Your files, your programs and your settings stay as far as the damage has left them."
            ));
        } else if self.way.is_repair() {
            words.push(said!("Your files, your programs and your settings stay."));
        }
        if self.restores_table() {
            words.push(said!("The partition table of the disk is damaged. It is put in order from its second copy."));
        }
        self.say_efi(&mut words);
        if let Some(run) = self.root.new_run() {
            words.push(said!(
                "A new partition of {size} is made for DuffOS {version} and your files.",
                size = Size::of(run),
                version = Plain(&self.version)
            ));
            if self.kind == VolumeKind::Fat32 {
                words.push(said!(
                    "It gets the file system FAT32, which other systems can read. If the power goes while files are written, more can be lost than with the one DuffOS has of its own."
                ));
            }
        }
        if self.is_encrypted {
            words.push(said!(
                "The new partition is encrypted. The computer asks for a password at every start, and without that or the recovery key nobody can read what is on it, you included."
            ));
            if self.way == Way::Erase && self.view.losses().is_some() {
                words.push(said!(
                    "What was on the disk before is not overwritten at once: until DuffOS needs the room, somebody with the right tools can find parts of it."
                ));
            }
        }
        if let Some(run) = self.swap {
            words.push(said!(
                "A new partition of {size} is made for memory that is not in use for a while.",
                size = Size::of(run)
            ));
        }
        if self.unused > 0 {
            words.push(said!(
                "{size} stay unused, because the volume cannot be larger than {most}.",
                size = Size(self.unused * 512),
                most = Size(most_sectors(self.kind) * 512)
            ));
        }
        if !self.way.is_repair() {
            words.push(if self.along && self.people == People::All {
                said!("The files and settings of all users are taken along, and they sign in with their passwords as before.")
            } else if self.along {
                said!("Your files, your programs and your settings are taken along.")
            } else {
                said!("The new DuffOS begins without your files and settings. The language, the keyboard and the time zone are those of this one.")
            });
        }
        if !self.way.is_repair() && self.along && self.people == People::One {
            words.push(said!("The accounts are not taken along: the new DuffOS asks at its first start who uses it."));
        }
        words.push(said!("The computer starts DuffOS first from then on."));
        words.extend(self.say_secure_boot());
        if self.wait() > 0 {
            let seconds = Plain(self.wait());
            words.push(match joined(self.neighbours.iter().map(|system| Said::of(system)).collect()) {
                Some(others) => said!(
                    "At every start you have {seconds} seconds to choose another system ({others}).",
                    seconds = seconds,
                    others = others
                ),
                None => said!("At every start you have {seconds} seconds to choose another system.", seconds = seconds),
            });
        }
        if self.way != Way::Erase && self.view.systems().contains(&System::Windows) {
            // It keeps parts of the disk in its memory while it sleeps, and
            // turning the computer off is a kind of sleep to it.
            words.push(said!(
                "Windows must not be asleep now. If you have turned the computer off in Windows, start it once more and choose Restart there."
            ));
        }
        if self.has_bitlocker {
            words.push(said!(
                "Have the recovery key of BitLocker at hand: when another system starts first, Windows can ask for it."
            ));
        }
        words
    }

    /// Which version is there, which one this system has, and what the repair does about
    /// it: somebody who has started from a newer medium expects to have that version
    /// afterwards.
    fn say_repair(&self, words: &mut Vec<Said>) {
        let version = Plain(&self.version);
        words.push(match (self.mend, &self.replaced) {
            (Some(Mend::Compare), _) => said!(
                "The files of DuffOS {version} are compared with those of this system, and the ones that are damaged are replaced.",
                version = version
            ),
            (Some(Mend::Replace), Some(there)) => said!(
                "DuffOS {there} is on the disk and lacks files. They are replaced by those of version {version}, which this medium has.",
                there = Plain(there),
                version = version
            ),
            (Some(Mend::Replace), None) => said!(
                "The files of the DuffOS that is there are replaced by those of version {version}.",
                version = version
            ),
            _ => said!("DuffOS {version} gets the files again that start it.", version = version),
        });
        match (&self.brings, &self.offered) {
            (Some(newer), _) => {
                words.push(said!(
                    "After that DuffOS {version} comes to the disk as well, and the next start tries it. If it does not get to the desktop, the computer goes back by itself to the one that is there now.",
                    version = Plain(newer)
                ));
            }
            (None, Some(offered)) if compare_versions(offered, &self.version).is_gt() => words.push(said!(
                "It stays version {version}. This medium has {newer}: to have that one, go back and choose the repair that brings it.",
                version = version,
                newer = Plain(offered)
            )),
            (None, Some(offered)) => words.push(said!(
                "It stays version {version}. This medium has {older}, which is older.",
                version = version,
                older = Plain(offered)
            )),
            (None, None) => {}
        }
    }

    /// What Secure Boot means for the system that is installed. Nothing where the
    /// firmware does not have it.
    fn say_secure_boot(&self) -> Option<Said> {
        Some(match (self.secure_boot, &self.signed) {
            (SecureBoot::NotOffered, _) => return None,
            (SecureBoot::On, Signed::Of(name)) => said!(
                "Secure Boot is on, and the files that start DuffOS are signed with the key \"{name}\".",
                name = Plain(name)
            ),
            (SecureBoot::On, Signed::Nobodys) => said!(
                "Secure Boot is on, and nobody has signed the files that start DuffOS: the computer refuses to start them until you turn Secure Boot off."
            ),
            (SecureBoot::On, Signed::Unread) => said!(
                "Secure Boot is on: the computer starts this DuffOS only if it is signed with a key that the firmware knows."
            ),
            (SecureBoot::Off | SecureBoot::SetupMode, Signed::Of(name)) => said!(
                "Secure Boot is off. If you turn it on, DuffOS starts only if the firmware knows the certificate \"{name}\".",
                name = Plain(name)
            ),
            (SecureBoot::Off | SecureBoot::SetupMode, Signed::Nobodys) => {
                said!("Secure Boot has to stay off, because nobody has signed the files that start DuffOS.")
            }
            (SecureBoot::Off | SecureBoot::SetupMode, Signed::Unread) => return None,
        })
    }

    /// Where the boot files go, and what becomes of those that are there.
    fn say_efi(&self, words: &mut Vec<Said>) {
        let Place::Part(number, _) = self.efi else {
            let size = Size::of(self.efi.run());
            words.push(match self.new_efi {
                None | Some(NewEfi::None) => {
                    said!("A new EFI partition of {size} is made for the files that start DuffOS.", size = size)
                }
                Some(NewEfi::Unusable(why)) => said!(
                    "A new EFI partition of {size} is made for the files that start DuffOS. The one that is there is left alone: {why}.",
                    size = size,
                    why = why
                ),
                Some(NewEfi::Taken) => said!(
                    "A new EFI partition of {size} is made for the files that start DuffOS. The one that is there starts another DuffOS.",
                    size = size
                ),
                Some(NewEfi::InUse) => said!(
                    "A new EFI partition of {size} is made for the files that start DuffOS. The one that is there is in use.",
                    size = size
                ),
            });
            return;
        };
        if self.renews_efi {
            if let Some(NewEfi::Unusable(why)) = self.new_efi {
                words.push(said!(
                    "The EFI partition that is there is made anew, with nothing on it but the files that start DuffOS. It cannot be used as it is: {why}.",
                    why = why
                ));
            }
            return;
        }
        words.push(said!("The files that start DuffOS go to the EFI partition that is there. Nothing else on it changes."));
        if self.opens_efi {
            words.push(said!(
                "That partition is not marked as closed. If another system on this disk is only asleep, start it and shut it down before you go on."
            ));
        }
        let is_left_over = match self.view.part(number).map(|part| &part.kind) {
            Some(Kind::Efi(view)) => view.own.is_some() && self.mend.is_none(),
            _ => false,
        };
        if is_left_over {
            words.push(said!("What is left there of a DuffOS that is not on this computer any more is replaced."));
        }
    }
}

fn repair(
    view: &DiskView,
    wish: &Wish<'_>,
    number: u32,
    load: Option<&Load>,
    volumes: &dyn Volumes,
    is_in_use: &dyn Fn(Run) -> bool,
) -> Result<Plan, Obstacle> {
    let part = view.part(number).ok_or(Obstacle::NoDuffOs)?;
    let (Kind::DuffOs(root), Some(id)) = (&part.kind, part.id) else {
        return Err(Obstacle::NoDuffOs);
    };
    if is_in_use(part.run) {
        return Err(Obstacle::InUse);
    }
    if view.has_overlaps() {
        return Err(Obstacle::Closed(Closed::Overlap));
    }
    if let Some(error) = root.trouble {
        return Err(Obstacle::Damaged(root.kind, error));
    }
    let kind = root.kind.ok_or(Obstacle::Encrypted)?;
    let root_type = volumes.partition_type(kind).ok_or(Obstacle::NoSuchVolume)?;
    let (mend, version) = how_to_mend(root, load)?;
    let brings = match (wish.way, load) {
        (Way::Bring(_), Some(load)) if mend == Mend::BootOnly && compare_versions(&load.version, &version).is_gt() => {
            Some(load.version.clone())
        }
        (Way::Bring(_), _) => return Err(Obstacle::NothingNewer),
        _ => None,
    };

    let mut plan = Plan {
        view: view.clone(),
        way: wish.way,
        along: false,
        people: People::default(),
        kind,
        root_type,
        is_encrypted: false,
        efi: Place::New(Run { first: 0, sectors: 0 }),
        root: Place::Part(number, part.run),
        swap: None,
        mend: Some(mend),
        brings,
        offered: load.map(|load| load.version.clone()).filter(|offered| !offered.eq_ignore_ascii_case(&version)),
        replaced: root.version.clone().filter(|_| mend == Mend::Replace),
        version,
        unused: 0,
        new_efi: None,
        opens_efi: false,
        renews_efi: false,
        kept_wait: None,
        neighbours: systems_of(view.parts.iter().filter(|other| other.number != number)),
        local_clock: false,
        has_bitlocker: wish.others.iter().chain([view]).any(DiskView::has_bitlocker),
        secure_boot: wish.secure_boot,
        signed: load.filter(|_| mend != Mend::BootOnly).map_or(Signed::Unread, Signed::of),
    };
    let efi = |at_last| choose_efi(view, wish, Some(id), load.map_or(0, |load| load.boot), at_last, is_in_use);
    let sectors = efi_partition_bytes(view.sector_bytes) / 512;
    let room = view.free.iter().find(|run| run.sectors >= sectors && !is_in_use(**run)).filter(|_| view.closed.is_none());
    match (efi(false), room) {
        (Ok(part), _) => plan.efi = Place::Part(part.number, part.run),
        (Err(why), Some(room)) => {
            plan.new_efi = Some(why);
            plan.efi = Place::New(Run { first: room.first, sectors });
        }
        // The power may have gone when DuffOS had marked it and not written a
        // file yet. Without it this DuffOS would never start again.
        (Err(why), None) => {
            let part = match efi(true) {
                Ok(part) => {
                    plan.opens_efi = matches!(&part.kind, Kind::Efi(efi) if efi.left_open);
                    part
                }
                Err(_) => {
                    plan.new_efi = Some(why);
                    plan.renews_efi = true;
                    only_for_this_duffos(view, wish.others)
                        .filter(|part| part.run.sectors >= sectors && !is_in_use(part.run))
                        .ok_or(Obstacle::NoEfi)?
                }
            };
            plan.efi = Place::Part(part.number, part.run);
        }
    }
    plan.add_neighbours(wish.others);
    if let Place::Part(number, _) = plan.efi {
        let record = view.efi_parts().find(|(part, _)| part.number == number).and_then(|(_, efi)| efi.own.as_ref()?.record.as_ref());
        plan.kept_wait = record.filter(|record| plan.keeps(record, id)).map(|record| record.wait());
    }
    Ok(plan)
}

/// The EFI partition of a disk, if it is damaged and there is nobody but the one
/// DuffOS on the disk who could have had files on it.
fn only_for_this_duffos<'a>(view: &'a DiskView, others: &[DiskView]) -> Option<&'a Part> {
    let (part, efi) = view.efi_parts().next()?;
    let is_damaged = match efi.unusable {
        // Writing to a disk that cannot be read helps nobody.
        Some(Unusable::Damaged(error)) => !matches!(error, FsError::Disk(_)),
        Some(Unusable::FileSystem(content)) => matches!(content, Content::Unknown | Content::Empty),
        Some(Unusable::NotInOrder) => true,
        _ => false,
    };
    (is_damaged && is_nobody_else_known(view, others)).then_some(part)
}

/// Whether there is one EFI partition on this disk, and nobody but the one DuffOS there
/// who could have files on it. A system on another disk can start from it as well,
/// unless that disk has an EFI partition too.
///
/// Of another disk that cannot be read, or whose table is damaged, nobody knows what is on it. So
/// that is not said then: this is for a system that runs, and there the partition that is left
/// as it is starts the computer all the same. An installation has nothing to lose any more.
pub fn is_only_for_this_duffos(view: &DiskView, others: &[DiskView]) -> bool {
    let is_known = |other: &DiskView| {
        !matches!(other.closed, Some(Closed::Damaged | Closed::OtherSectors | Closed::Unreadable(_))) || other.can_restore
    };
    is_nobody_else_known(view, others) && others.iter().all(is_known)
}

/// The same by what can be seen on the disks.
fn is_nobody_else_known(view: &DiskView, others: &[DiskView]) -> bool {
    let mut all = view.efi_parts();
    let (Some((_, efi)), None) = (all.next(), all.next()) else {
        return false;
    };
    let is_ours = |part: &Part| matches!(part.kind, Kind::Efi(_) | Kind::DuffOs(_) | Kind::DuffOsSwap);
    let needs_none = |other: &DiskView| {
        other.efi_parts().next().is_some() || other.systems().iter().all(|system| matches!(system, System::DuffOs(_)))
    };
    // A table that is odd in any other way may say of it that it is where the
    // table itself is.
    let is_certain = view.closed.is_none() || view.can_restore;
    is_certain && !efi.windows && view.roots().count() == 1 && view.parts.iter().all(is_ours) && others.iter().all(needs_none)
}

/// What a repair does with the files of the system, and which version is there
/// afterwards.
fn how_to_mend(root: &RootView, load: Option<&Load>) -> Result<(Mend, String), Obstacle> {
    let Some(there) = &root.version else {
        // It was cut short, it is one from before there were versions on the disk,
        // or the volume is damaged.
        return replace_by(load, root.recorded.as_deref());
    };
    if let Some(load) = load
        && load.version.eq_ignore_ascii_case(there)
    {
        return Ok((Mend::Compare, there.clone()));
    }
    if root.boot_files {
        return Ok((Mend::BootOnly, there.clone()));
    }
    replace_by(load, Some(there))
}

/// The files of the medium take the place of those that are there. `there`: which version
/// that is, if anything says so.
fn replace_by(load: Option<&Load>, there: Option<&str>) -> Result<(Mend, String), Obstacle> {
    let load = load.ok_or(Obstacle::NeedsMedium)?;
    match there {
        Some(there) if compare_versions(&load.version, there).is_lt() => {
            Err(Obstacle::Later { there: there.into(), here: load.version.clone() })
        }
        _ => Ok((Mend::Replace, load.version.clone())),
    }
}
