//! The changes that can be made to a disk, and why one cannot.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::gpt::Guid;
use duffos_fs::probe::Content;
use duffos_fs::{VolumeKind, duff, fat32};
use duffos_lang::{Plain, Said, Say, Speaker, said, say, tr};
use duffos_setup::{Closed, DiskView, Kind, MIB, Owner, Part, ROOT_NAME, Refused, Run, Size, UNNAMED};

use crate::pieces::{Described, Name, Piece};

/// The volume that a partition gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVolume {
    pub kind: VolumeKind,
    /// Empty for one without a name.
    pub name: String,
}

/// What somebody wants done to a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The partition with this number gets a new volume in the place of what is on it.
    Format { number: u32, volume: NewVolume },
    /// The partition goes out of the table.
    Delete { number: u32 },
    /// A new partition in free room.
    New { run: Run, volume: NewVolume },
    /// The disk gets a new table, with one partition that takes all of it, or with none.
    Table { volume: Option<NewVolume> },
    /// The first copy of the table is damaged, and is made again from the second one.
    Mend,
}

/// The same as far as it is known before anybody has chosen a volume: for a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Format(u32),
    Delete(u32),
    New(Run),
    Table,
    Mend,
}

impl Change {
    pub fn wish(&self) -> Wish {
        match self {
            Change::Format { number, .. } => Wish::Format(*number),
            Change::Delete { number } => Wish::Delete(*number),
            Change::New { run, .. } => Wish::New(*run),
            Change::Table { .. } => Wish::Table,
            Change::Mend => Wish::Mend,
        }
    }

    pub fn volume(&self) -> Option<&NewVolume> {
        match self {
            Change::Format { volume, .. } | Change::New { volume, .. } => Some(volume),
            Change::Table { volume } => volume.as_ref(),
            Change::Delete { .. } | Change::Mend => None,
        }
    }
}

/// Why something cannot be done to a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Obstacle {
    Refused(Refused),
    /// Its table cannot be changed, only be replaced.
    Closed(Closed),
    /// Its table is damaged, and has to be put in order first ([`Change::Mend`]).
    ToBeMended,
    /// There is no such partition.
    NoPartition,
    /// The computer or another system starts from it.
    Starts,
    /// Another system has it.
    Foreign,
    /// The room does not belong to nobody, or not all of it.
    NotFree,
    /// The volume needs this many bytes.
    TooSmall { kind: VolumeKind, needed: u64 },
    TooLarge(VolumeKind),
    /// No volume of this kind can have the name.
    BadName(VolumeKind),
    /// The file has more bytes than the disk.
    ImageTooLarge { image: u64, disk: u64 },
}

impl Say for Obstacle {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Obstacle::Refused(why) => why.say(to),
            Obstacle::Closed(why) => {
                say!(to, "{why} Only a new partition table can be made on it.", why = why)
            }
            Obstacle::ToBeMended => {
                say!(to, "The first copy of the partition table is damaged. It can be repaired from the second one, and nothing is lost.")
            }
            Obstacle::NoPartition => say!(to, "The partition is not there any more."),
            Obstacle::Starts => {
                say!(to, "The computer or another system can start from this partition. It can be deleted, but not formatted.")
            }
            Obstacle::Foreign => {
                say!(to, "This partition belongs to another system. It can be deleted, but not formatted.")
            }
            Obstacle::NotFree => say!(to, "That part of the disk is not free."),
            Obstacle::TooSmall { kind, needed } => {
                say!(to, "{format} needs {needed} on this disk.", format = Plain(content_of(*kind)), needed = Size(*needed))
            }
            Obstacle::TooLarge(kind) => {
                say!(to, "{format} cannot be as large as that. Take the other format.", format = Plain(content_of(*kind)))
            }
            Obstacle::BadName(VolumeKind::Fat32) => {
                say!(to, "With FAT32 a name has at most 11 letters without accents, digits, blanks, - and _")
            }
            Obstacle::BadName(VolumeKind::Duff) => {
                say!(to, "A name has at most 64 letters, and none of  \\ / : * ? \" < > |")
            }
            Obstacle::ImageTooLarge { image, disk } => {
                say!(to, "The image has {image}, and the disk only {disk}.", image = Size(*image), disk = Size(*disk))
            }
        }
    }
}

/// What is found on a partition that has such a volume.
pub(crate) fn content_of(kind: VolumeKind) -> Content {
    match kind {
        VolumeKind::Fat32 => Content::Fat32,
        VolumeKind::Duff => Content::Duff,
    }
}

/// Whether something can be done to a disk that was found to be `view`; `refused` is why
/// nothing is written to it.
pub fn can(view: &DiskView, refused: Option<Refused>, wish: Wish) -> Result<(), Obstacle> {
    if let Some(why) = refused {
        return Err(Obstacle::Refused(why));
    }
    if wish == Wish::Table {
        return Ok(());
    }
    if view.can_mend_table() {
        return if wish == Wish::Mend { Ok(()) } else { Err(Obstacle::ToBeMended) };
    }
    if let Some(why) = view.closed {
        return Err(Obstacle::Closed(why));
    }
    match wish {
        Wish::Format(number) => match view.part(number) {
            None => Err(Obstacle::NoPartition),
            Some(Part { kind: Kind::Efi(_), .. }) => Err(Obstacle::Starts),
            Some(part) if is_foreign(part) => Err(Obstacle::Foreign),
            Some(_) => Ok(()),
        },
        Wish::Delete(number) => view.part(number).map(|_| ()).ok_or(Obstacle::NoPartition),
        Wish::New(run) => {
            let is_free = view.free.iter().any(|free| free.first <= run.first && run.end() <= free.end());
            let is_whole = run.sectors > 0 && run.whole_mebibytes() == Some(run);
            if is_free && is_whole { Ok(()) } else { Err(Obstacle::NotFree) }
        }
        // A table that is in order loses nothing when it is written once more.
        Wish::Table | Wish::Mend => Ok(()),
    }
}

/// Why a piece is not formatted, as far as everybody can know it who has not read the disk.
/// Nobody is asked for a password only to hear that. The last word has [`can`].
pub fn is_not_ours(piece: &Piece) -> Option<Obstacle> {
    match piece.owner {
        Owner::Efi => Some(Obstacle::Starts),
        Owner::Windows | Owner::Linux => Some(Obstacle::Foreign),
        Owner::Nobody | Owner::DuffOs | Owner::Other => None,
    }
}

/// Whether another system made a partition for itself. What every system reads and writes,
/// as the formats of sticks and cards, is nobody's.
fn is_foreign(part: &Part) -> bool {
    match part.kind {
        Kind::Windows | Kind::WindowsReserved | Kind::Spread | Kind::Linux | Kind::LinuxPool => true,
        Kind::Efi(_) | Kind::DuffOs(_) | Kind::DuffOsSwap => false,
        Kind::Other => part.content.is_foreign() && !matches!(part.content, Content::Fat16 | Content::ExFat),
    }
}

/// Whether a volume can be made on so many sectors of a disk whose own have `sector_bytes`
/// bytes.
fn can_make(volume: &NewVolume, sectors: u64, sector_bytes: u32) -> Result<(), Obstacle> {
    let kind = volume.kind;
    let too_small = || Obstacle::TooSmall { kind, needed: Run { first: 0, sectors: least_sectors(kind, sector_bytes) }.bytes() };
    match kind {
        VolumeKind::Fat32 => fat32::can_format(sectors, sector_bytes, &volume.name).map_err(|why| match why {
            fat32::FormatError::TooSmall => too_small(),
            fat32::FormatError::BadLabel => Obstacle::BadName(kind),
            _ => Obstacle::TooLarge(kind),
        }),
        VolumeKind::Duff => duff::can_format(sectors, &volume.name).map_err(|why| match why {
            duff::FormatError::TooSmall => too_small(),
            duff::FormatError::BadLabel => Obstacle::BadName(kind),
            _ => Obstacle::TooLarge(kind),
        }),
    }
}

/// The least that a volume of this kind needs, in whole mebibytes.
pub fn least_sectors(kind: VolumeKind, sector_bytes: u32) -> u64 {
    let is_enough = |mebibytes: u64| match kind {
        VolumeKind::Fat32 => fat32::can_format(mebibytes * MIB, sector_bytes, "").is_ok(),
        VolumeKind::Duff => duff::can_format(mebibytes * MIB, "").is_ok(),
    };
    // Neither needs a gibibyte, whatever the disk is like.
    let (mut too_few, mut enough) = (0, 1024);
    while too_few + 1 < enough {
        let middle = (too_few + enough) / 2;
        if is_enough(middle) { enough = middle } else { too_few = middle }
    }
    enough * MIB
}

/// The word that is typed before a whole disk is erased, in the language in use.
pub fn word() -> &'static str {
    tr("erase")
}

/// Whether that is what somebody has typed.
pub fn is_the_word(typed: &str) -> bool {
    let lower = |text: &str| text.chars().flat_map(char::to_lowercase).collect::<String>();
    lower(typed.trim()) == lower(word())
}

/// How many sectors the second copy of a new table takes at the end of a disk, at most.
const BACKUP_SECTORS: u64 = (16 * 1024 + 4096) / 512;

/// A change that can be made, and what the disk has to be like for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub(crate) view: DiskView,
    pub(crate) change: Change,
}

impl Plan {
    /// The plan for `change` on a disk that was found to be `view`.
    pub fn new(view: &DiskView, refused: Option<Refused>, change: Change) -> Result<Self, Obstacle> {
        can(view, refused, change.wish())?;
        let plan = Self { view: view.clone(), change };
        if let Some(volume) = plan.change.volume() {
            can_make(volume, plan.run().sectors, view.sector_bytes)?;
        }
        Ok(plan)
    }

    pub fn change(&self) -> &Change {
        &self.change
    }

    /// Where the volume begins that the change makes.
    pub fn first_sector(&self) -> u64 {
        self.run().first
    }

    /// Where the partition is that the change is about. Of a disk that gets a new table it is
    /// the one that takes all of it, and nothing if only the table is mended.
    pub(crate) fn run(&self) -> Run {
        match &self.change {
            Change::Format { number, .. } | Change::Delete { number } => {
                self.view.part(*number).map_or(Run { first: 0, sectors: 0 }, |part| part.run)
            }
            Change::New { run, .. } => *run,
            Change::Table { .. } => Run::between(MIB, self.view.sectors.saturating_sub(BACKUP_SECTORS).max(MIB))
                .whole_mebibytes()
                .unwrap_or(Run { first: MIB, sectors: 0 }),
            Change::Mend => Run { first: 0, sectors: 0 },
        }
    }

    /// The parts of the disk that are written to, and nothing else is.
    pub fn writes(&self) -> Vec<Run> {
        if self.erases_the_disk() {
            return Vec::from([Run::between(0, self.view.sectors)]);
        }
        let mut writes = Vec::from(self.view.table_writes());
        writes.extend(self.change.volume().map(|_| self.run()));
        writes
    }

    /// The parts of the disk that nobody else may use while it is done. The partition that is
    /// deleted is one of them, though nothing is written there: a volume that is open on it
    /// has to be closed.
    pub fn takes(&self) -> Vec<Run> {
        let mut takes = self.writes();
        if let Change::Delete { .. } = self.change {
            takes.push(self.run());
        }
        takes
    }

    /// Whether everything on the disk is lost. Then a word is asked for ([`word`]).
    pub fn erases_the_disk(&self) -> bool {
        matches!(self.change, Change::Table { .. })
    }

    /// What a person is asked before it is done, with the disk by the name `disk` and its
    /// `pieces` as they are seen. `None` where there is nothing to think about: whoever makes
    /// something in free room loses nothing.
    pub fn question(&self, disk: &str, pieces: &[Piece]) -> Option<Said> {
        let named = |number: &u32| {
            let words = pieces.iter().find(|piece| piece.number == Some(*number)).map(Described);
            words.map_or_else(|| Said::of(&Plain(number)), |words| said!("{number} {what}", number = Plain(number), what = words))
        };
        match &self.change {
            Change::New { .. } => None,
            Change::Format { number, .. } => Some(said!(
                "Format partition {partition} of {disk}? Everything on it is lost.",
                partition = named(number),
                disk = Plain(disk)
            )),
            Change::Delete { number } => Some(said!(
                "Delete partition {partition} of {disk}? Everything on it is lost.",
                partition = named(number),
                disk = Plain(disk)
            )),
            Change::Table { .. } => Some(said!(
                "Make a new partition table on {disk}? {losses}",
                disk = Plain(disk),
                losses = losses(&self.view, pieces)
            )),
            Change::Mend => Some(said!(
                "Repair the partition table of {disk}? The partitions that are shown here stay, with everything on them.",
                disk = Plain(disk)
            )),
        }
    }

    /// What somebody has to know besides, before he says yes.
    pub fn warnings(&self) -> Vec<Said> {
        let mut words = Vec::new();
        let has_pool = |part: &Part| part.kind == Kind::LinuxPool;
        match &self.change {
            Change::Delete { number } | Change::Format { number, .. } => {
                let Some(part) = self.view.part(*number) else {
                    return words;
                };
                match &part.kind {
                    Kind::Efi(_) => words.push(said!(
                        "What starts from this disk starts from this partition: without it none of the systems on it does."
                    )),
                    Kind::DuffOs(_) => words.push(said!("The DuffOS on it does not start any more.")),
                    Kind::Windows | Kind::WindowsReserved => {
                        words.push(said!("Windows made it for itself, and may not start any more without it."));
                    }
                    kind if *kind == Kind::LinuxPool => words.push(pool()),
                    _ => {}
                }
            }
            Change::Table { .. } if self.view.parts.iter().any(has_pool) => words.push(pool()),
            _ => {}
        }
        words
    }
}

fn pool() -> Said {
    said!("Linux can use it together with others (RAID or LVM). What is on those can be lost as well.")
}

/// What is lost on a disk that is erased. What people have files on is called there as it is
/// in the list of its `pieces`: the table of an older disk has no names, nor has a disk that is
/// one volume.
pub(crate) fn losses(view: &DiskView, pieces: &[Piece]) -> Said {
    let name_of = |number: u32| {
        let piece = pieces.iter().find(|piece| piece.number == Some(number) && piece.owner == Owner::Other)?;
        match &piece.name {
            Name::Own(name) => Some(name.clone()),
            Name::Words(_) => None,
        }
    };
    match view.losses_by_name(&name_of) {
        Some(losses) => said!("Everything on it is lost: {losses}.", losses = losses),
        None => said!("There is nothing on it."),
    }
}

/// What the partition of a volume is called in the table.
pub(crate) fn partition_name(volume: &NewVolume) -> String {
    /// More has no room there.
    const UNITS: usize = 36;
    let name = match volume.kind {
        // Its volume has it in capitals.
        VolumeKind::Fat32 => volume.name.to_ascii_uppercase(),
        VolumeKind::Duff => volume.name.clone(),
    };
    let mut short = String::new();
    for letter in name.trim().chars() {
        if short.encode_utf16().count() + letter.len_utf16() > UNITS {
            break;
        }
        short.push(letter);
    }
    match short.trim_end() {
        "" => String::from(UNNAMED),
        // That is what the system looks for when it starts.
        ROOT_NAME => alloc::format!("{ROOT_NAME} files"),
        name => String::from(name),
    }
}

/// The type of the partition that such a volume is on.
pub(crate) fn partition_type(kind: VolumeKind) -> Guid {
    match kind {
        VolumeKind::Fat32 => Guid::BASIC_DATA,
        // No other system knows it, so none offers to format the partition.
        VolumeKind::Duff => Guid::DUFFOS_DATA,
    }
}
