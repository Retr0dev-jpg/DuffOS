//! Directory entries: decoding folders and encoding new entries.
//!
//! A folder is a sequence of 32-byte slots. A file occupies one "short" slot
//! (8.3 name, attributes, first cluster, size, time stamps), optionally
//! preceded by up to 20 long-name slots that spell its real name in UTF-16,
//! 13 units per slot, stored last part first.

use alloc::string::String;
use alloc::vec::Vec;

use super::name;
use core::mem;
use core::ops::Range;

use crate::block::SECTOR_SIZE;
use crate::{FsError, Timestamp};
use crate::bytes::u16_at;
use crate::memory::{copy, push};

/// Size of one directory slot.
pub const SLOT_SIZE: usize = 32;
/// Most slots a folder may have (2 MiB of directory data).
pub const MAX_SLOTS: usize = 65536;

pub const ATTR_READ_ONLY: u8 = 0x01;
pub const ATTR_HIDDEN: u8 = 0x02;
pub const ATTR_SYSTEM: u8 = 0x04;
pub const ATTR_VOLUME_ID: u8 = 0x08;
pub const ATTR_DIRECTORY: u8 = 0x10;
pub const ATTR_ARCHIVE: u8 = 0x20;
/// Attribute combination that marks a long-name slot.
pub const ATTR_LONG_NAME: u8 = ATTR_READ_ONLY | ATTR_HIDDEN | ATTR_SYSTEM | ATTR_VOLUME_ID;
const ATTR_LONG_NAME_MASK: u8 = ATTR_LONG_NAME | ATTR_DIRECTORY | ATTR_ARCHIVE;

/// First byte of a slot that was never used; no used slot follows it.
pub const SLOT_END: u8 = 0x00;
/// First byte of a slot whose entry was deleted.
pub const SLOT_DELETED: u8 = 0xE5;

/// The bits beside a short name by which Windows knows files that it has encrypted.
const ENCRYPTED: u8 = 0x03;
/// Flag in the sequence byte of the long-name slot that holds the last part.
const LONG_LAST: u8 = 0x40;
/// Most long-name slots one entry can have (255 units / 13 per slot).
const MAX_LONG_SLOTS: u8 = 20;
/// UTF-16 units per long-name slot.
const LONG_UNITS: usize = 13;
/// Byte offsets of the 13 UTF-16 units inside a long-name slot.
const LONG_UNIT_OFFSETS: [usize; LONG_UNITS] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

/// One file or folder found in a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// The long name if the entry has a valid one, else the short name.
    pub name: String,
    /// The raw 8.3 name.
    pub short_name: [u8; 11],
    /// Case flags of the short name.
    pub case_flags: u8,
    pub attributes: u8,
    pub first_cluster: u32,
    pub size: u32,
    pub modified: Option<Timestamp>,
    /// First slot that belongs to this entry (its first long-name slot, or
    /// the short slot itself).
    pub first_slot: usize,
    /// The slot holding the short entry.
    pub short_slot: usize,
}

impl DirEntry {
    pub fn is_dir(&self) -> bool {
        self.attributes & ATTR_DIRECTORY != 0
    }

    /// Whether this is one of the `.` and `..` entries of a subfolder.
    pub fn is_dot(&self) -> bool {
        self.short_name[0] == b'.'
    }

    /// Whether the entry has a name that it can be found by, and that other systems do
    /// not take for damage. What bytes above ASCII mean nobody knows here.
    pub fn has_usable_name(&self) -> bool {
        // Blanks are allowed anywhere but in front, and there are systems that have used them.
        let is_usable = |&byte: &u8| byte >= b' ' && byte != 0x7F && !br#""*+,./:;<=>?[\]|"#.contains(&byte);
        let (first, others) = (self.short_name[0], &self.short_name[1..]);
        let has_short = first == 0x05 || first != b' ' && is_usable(&first);
        let is_long = self.first_slot < self.short_slot;
        has_short && others.iter().all(is_usable) && !(is_long && name::is_impossible(&self.name))
    }

    /// Whether the short name is one that was made for a long one, and there is no long
    /// one. A power cut leaves that where an entry goes into two sectors and the disk has
    /// written the second one only.
    pub fn has_lost_its_name(&self) -> bool {
        self.first_slot == self.short_slot && self.short_name.contains(&b'~')
    }

    /// Whether `name` names this entry, by its long name or its 8.3 alias.
    pub fn matches(&self, name: &str) -> bool {
        name::names_equal(&self.name, name)
            || name::names_equal(&name::short_name_to_string(&self.short_name, 0), name)
    }
}

/// Result of decoding a folder.
pub struct Scan {
    pub entries: Vec<DirEntry>,
    /// The volume label entry, which only the root folder has.
    pub volume_label: Option<[u8; 11]>,
    /// Index of the first never-used slot (the slot count if all are used).
    pub end_slot: usize,
    /// Long-name slots that belong to no entry, as an interrupted write or a
    /// system without long-name support leaves them behind.
    pub orphans: Vec<usize>,
}

/// Decodes a FAT date and time pair; `None` if it is not a real date.
fn decode_time(date: u16, time: u16) -> Option<Timestamp> {
    let stamp = Timestamp {
        year: 1980 + (date >> 9),
        month: ((date >> 5) & 0x0F) as u8,
        day: (date & 0x1F) as u8,
        hour: (time >> 11) as u8,
        minute: ((time >> 5) & 0x3F) as u8,
        second: ((time & 0x1F) * 2) as u8,
    };
    let valid = (1..=12).contains(&stamp.month)
        && (1..=31).contains(&stamp.day)
        && stamp.hour < 24
        && stamp.minute < 60
        && stamp.second < 60;
    valid.then_some(stamp)
}

/// Encodes a time stamp as FAT (date, time, tenths of a second). Times FAT
/// cannot express are clamped to its range (1980 to 2107).
fn encode_time(stamp: Timestamp) -> (u16, u16, u8) {
    let year = stamp.year.clamp(1980, 2107) - 1980;
    let month = stamp.month.clamp(1, 12) as u16;
    let day = stamp.day.clamp(1, 31) as u16;
    let date = year << 9 | month << 5 | day;
    let second = stamp.second.min(59) as u16;
    let time = (stamp.hour.min(23) as u16) << 11 | (stamp.minute.min(59) as u16) << 5 | (second / 2);
    (date, time, (second % 2 * 100) as u8)
}

/// Collects the long-name slots that precede a short entry.
#[derive(Default)]
struct LongName {
    units: Vec<u16>,
    /// Sequence number the next slot must have; zero when complete.
    expected: u8,
    checksum: u8,
    first_slot: usize,
    active: bool,
}

impl LongName {
    fn reset(&mut self) {
        self.active = false;
        self.units.clear();
    }

    fn push(&mut self, slot: usize, bytes: &[u8]) {
        let number = bytes[0] & !LONG_LAST;
        if number == 0 || number > MAX_LONG_SLOTS {
            self.reset();
            return;
        }
        if bytes[0] & LONG_LAST != 0 {
            self.units.clear();
            self.units.resize(number as usize * LONG_UNITS, 0xFFFF);
            self.checksum = bytes[13];
            self.first_slot = slot;
            self.active = true;
        } else if !self.active || number != self.expected || bytes[13] != self.checksum {
            self.reset();
            return;
        }
        let base = (number as usize - 1) * LONG_UNITS;
        for (index, &offset) in LONG_UNIT_OFFSETS.iter().enumerate() {
            self.units[base + index] = u16_at(bytes, offset);
        }
        self.expected = number - 1;
    }

    /// Returns the name and its first slot if a complete sequence belonging
    /// to `short` was collected.
    fn take(&mut self, short: &[u8; 11]) -> Option<(String, usize)> {
        let complete = self.active && self.expected == 0 && self.checksum == name::checksum(short);
        let result = if complete {
            let len = self.units.iter().position(|&unit| unit == 0).unwrap_or(self.units.len());
            let text: String = char::decode_utf16(self.units[..len].iter().copied())
                .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect();
            (!text.is_empty()).then_some((text, self.first_slot))
        } else {
            None
        };
        self.reset();
        result
    }
}

/// Whether a slot is a part of a long name.
fn is_long(bytes: &[u8; SLOT_SIZE]) -> bool {
    bytes[11] & ATTR_LONG_NAME_MASK == ATTR_LONG_NAME
}

/// Decodes the raw contents of a folder. Slots that make no sense are
/// skipped; it fails only where there is no memory for the lists.
pub fn parse(raw: &[u8]) -> Result<Scan, FsError> {
    let mut scan = Scan {
        entries: Vec::new(),
        volume_label: None,
        end_slot: raw.len() / SLOT_SIZE,
        orphans: Vec::new(),
    };
    let mut long = LongName::default();
    // Long-name slots seen since the last entry.
    let mut long_slots = Vec::new();
    let slots = raw.as_chunks::<SLOT_SIZE>().0;
    // Memory for as many as there can be. A folder can have thousands of entries.
    let used = || slots.iter().take_while(|bytes| bytes[0] != SLOT_END).filter(|bytes| bytes[0] != SLOT_DELETED);
    let long_count = used().filter(|bytes| is_long(bytes)).count();
    scan.entries.try_reserve_exact(used().count() - long_count)?;
    scan.orphans.try_reserve_exact(long_count)?;
    long_slots.try_reserve_exact(long_count)?;
    for (slot, bytes) in slots.iter().enumerate() {
        match bytes[0] {
            SLOT_END => {
                scan.end_slot = slot;
                break;
            }
            SLOT_DELETED => {
                long.reset();
                scan.orphans.append(&mut long_slots);
                continue;
            }
            _ => {}
        }
        let attributes = bytes[11];
        if is_long(bytes) {
            long.push(slot, bytes);
            long_slots.push(slot);
            continue;
        }
        let mut short_name = [0u8; 11];
        short_name.copy_from_slice(&bytes[0..11]);
        if attributes & ATTR_VOLUME_ID != 0 {
            scan.volume_label.get_or_insert(short_name);
            long.reset();
            scan.orphans.append(&mut long_slots);
            continue;
        }
        let case_flags = bytes[12] & (name::CASE_LOWER_BASE | name::CASE_LOWER_EXTENSION);
        let (name, first_slot) = long
            .take(&short_name)
            .unwrap_or_else(|| (name::short_name_to_string(&short_name, case_flags), slot));
        // Whatever long-name slots did not become part of this entry.
        scan.orphans.extend(long_slots.drain(..).filter(|&long_slot| long_slot < first_slot));
        scan.entries.push(DirEntry {
            name,
            short_name,
            case_flags,
            attributes,
            first_cluster: (u16_at(bytes, 20) as u32) << 16 | u16_at(bytes, 26) as u32,
            size: u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]),
            modified: decode_time(u16_at(bytes, 24), u16_at(bytes, 22)),
            first_slot,
            short_slot: slot,
        });
    }
    scan.orphans.append(&mut long_slots);
    Ok(scan)
}

/// Whether a cluster that begins with `sector` can be a part of a folder that
/// is not its first one: there are entries in it, and nothing that cannot be
/// one. The first part has the entry of the folder itself in front.
pub fn is_later_part(sector: &[u8]) -> bool {
    let mut slots = sector.as_chunks::<SLOT_SIZE>().0.iter().take_while(|slot| slot[0] != SLOT_END).peekable();
    slots.peek().is_some_and(|first| first[0] != b'.') && slots.all(can_be_slot)
}

fn can_be_slot(slot: &[u8; SLOT_SIZE]) -> bool {
    let attributes = slot[11];
    match attributes & ATTR_LONG_NAME_MASK {
        _ if attributes & !ATTR_LONG_NAME_MASK != 0 => false,
        ATTR_LONG_NAME => slot[12] == 0 && slot[26..28] == [0, 0],
        _ => slot[0] != b' ' && slot[1..11].iter().all(|&byte| byte >= b' '),
    }
}

/// The slots of a sector up to the first that was never used.
fn used_slots(sector: &[u8]) -> impl Iterator<Item = &[u8; SLOT_SIZE]> {
    sector.as_chunks::<SLOT_SIZE>().0.iter().take_while(|slot| slot[0] != SLOT_END)
}

/// Whether a cluster that belongs to a folder by its chain does so by what is in it: in
/// some sector of it there are entries and nothing else, or there is nothing at all.
pub fn can_be_part(cluster: &[u8]) -> bool {
    let is_right = |slot: &[u8; SLOT_SIZE]| slot[0] == SLOT_DELETED || can_be_slot(slot);
    let is_part = |sector| used_slots(sector).next().is_some() && used_slots(sector).all(is_right);
    cluster.chunks(SECTOR_SIZE).any(is_part) || cluster.iter().all(|&byte| byte == 0)
}

/// Whether what begins with these sectors is a folder, though it does not say so itself:
/// in some sector most of what is there are entries as every system writes them, or there
/// is nothing at all. In a file that is no accident, and a folder that is damaged itself
/// has the others still.
pub fn looks_like_folder(sectors: &[u8]) -> bool {
    let is_right = |slot: &[u8; SLOT_SIZE]| {
        let is_long = slot[11] & ATTR_LONG_NAME_MASK == ATTR_LONG_NAME;
        // What was deleted has lost the first letter of its name only.
        let is_deleted = slot[0] == SLOT_DELETED;
        let is_blank = is_deleted && slot[1..].iter().all(|&byte| byte == 0);
        is_blank || can_be_slot(slot) && (is_long || is_link(slot) || is_deleted || has_plain_name(slot))
    };
    let is_folder = |sector| {
        let right = used_slots(sector).filter(|slot| is_right(slot)).count();
        right > used_slots(sector).count() / 2
    };
    sectors.chunks(SECTOR_SIZE).any(is_folder) || sectors.iter().all(|&byte| byte == 0)
}

/// Whether a short name is written as every system writes one.
fn has_plain_name(slot: &[u8; SLOT_SIZE]) -> bool {
    let is_name = |&byte: &u8| byte == b' ' || name::is_short_char(byte) || byte >= 0x80;
    slot[0] != b' ' && slot[..11].iter().all(is_name) && slot[12] & !name::CASE_FLAGS == 0
}

/// The slots of a folder that are in use and cannot be a part of an entry.
pub fn nonsense(raw: &[u8], is_root: bool) -> Result<Vec<usize>, FsError> {
    let links = if is_root { (None, None) } else { links(raw) };
    let mut has_label = false;
    let is_nonsense = |&(index, slot): &(usize, &[u8; SLOT_SIZE])| {
        if slot[0] == SLOT_DELETED || index == 0 && links.0.is_some() || index == 1 && links.1.is_some() {
            return false;
        }
        let attributes = slot[11];
        if attributes & ATTR_LONG_NAME_MASK == ATTR_LONG_NAME {
            return !can_be_slot(slot);
        }
        if attributes & ATTR_VOLUME_ID != 0 {
            // The root folder has the name of the volume, once. It leads to nothing.
            let is_label = attributes & ATTR_DIRECTORY == 0 && slot[20..22] == [0, 0] && slot[26..] == [0; 6];
            return !(is_root && is_label && can_be_slot(slot)) || mem::replace(&mut has_label, true);
        }
        // Only the first two names can begin with a dot. A file whose name is right is one,
        // whatever is in the two bits that have no meaning.
        slot[0] == b'.' || !can_be_slot(slot) && !has_plain_name(slot)
    };
    let slots = raw.as_chunks::<SLOT_SIZE>().0.iter().take_while(|slot| slot[0] != SLOT_END);
    let mut found = Vec::new();
    for (index, _) in slots.enumerate().filter(is_nonsense) {
        push(&mut found, index)?;
    }
    Ok(found)
}

/// Clears the slots of a folder that cannot be a part of an entry, or that belong to
/// none, and what has no meaning in the others: the size of a folder and some of the bits
/// beside each name.
pub fn remove_nonsense(raw: &mut [u8], is_root: bool) -> Result<(), FsError> {
    for slot in nonsense(raw, is_root)? {
        raw[slot * SLOT_SIZE] = SLOT_DELETED;
    }
    for slot in raw.as_chunks_mut::<SLOT_SIZE>().0.iter_mut().take_while(|slot| slot[0] != SLOT_END) {
        slot[11] &= ATTR_LONG_NAME_MASK;
        let is_long = slot[11] == ATTR_LONG_NAME;
        if !is_long && slot[12] & !(name::CASE_FLAGS | ENCRYPTED) != 0 {
            slot[12] &= name::CASE_FLAGS;
        }
    }
    let scan = parse(raw)?;
    clear_leftovers(raw, &scan.entries, &scan.orphans);
    Ok(())
}

/// Clears what does no harm in a folder: parts of names that belong to nothing, and the
/// sizes of folders. Returns the slots that were changed, and maybe some between them.
pub fn clear_leftovers(raw: &mut [u8], entries: &[DirEntry], orphans: &[usize]) -> Option<Range<usize>> {
    for &slot in orphans {
        raw[slot * SLOT_SIZE] = SLOT_DELETED;
    }
    let sized = || entries.iter().filter(|entry| has_wrong_size(entry)).map(|entry| entry.short_slot);
    for slot in sized() {
        raw[slot * SLOT_SIZE..][28..SLOT_SIZE].fill(0);
    }
    let changed = || orphans.iter().copied().chain(sized());
    Some(changed().min()?..changed().max()? + 1)
}

/// Makes an entry for a file one for a folder, or the other way round.
pub fn change_kind(slot: &mut [u8]) {
    slot[11] ^= ATTR_DIRECTORY;
}

/// Whether this is a folder with a size.
pub fn has_wrong_size(entry: &DirEntry) -> bool {
    entry.is_dir() && entry.size != 0
}

/// Whether anything behind the end of a folder is in use.
pub fn is_used_behind(raw: &[u8], end: usize) -> bool {
    let behind = raw.as_chunks::<SLOT_SIZE>().0.iter().skip(end);
    behind.into_iter().any(|slot| !matches!(slot[0], SLOT_END | SLOT_DELETED))
}

/// The entries behind the end of a folder, as if that were a hole. Of each it is said
/// whether all of it is behind the hole. It may not be if it is the first one: then the
/// hole is where a part of its name was never written, which a power cut can leave.
pub fn behind(raw: &[u8], end: usize) -> Result<Vec<(DirEntry, bool)>, FsError> {
    let mut rest = copy(&raw[end.min(raw.len() / SLOT_SIZE) * SLOT_SIZE..])?;
    close_hole(&mut rest, 0, |_| true);
    let first = rest.as_chunks::<SLOT_SIZE>().0.iter().position(|slot| slot[0] != SLOT_DELETED);
    remove_nonsense(&mut rest, true)?;
    let entries = parse(&rest)?.entries;
    let mut found = Vec::new();
    found.try_reserve_exact(entries.len())?;
    found.extend(entries.into_iter().map(|mut entry| {
        let is_long = entry.short_slot > entry.first_slot;
        let has_all = is_long || !entry.short_name.contains(&b'~') && Some(entry.first_slot) != first;
        entry.first_slot += end;
        entry.short_slot += end;
        (entry, has_all)
    }));
    Ok(found)
}

/// Makes the entries behind the end of a folder count again: those that `is_kept` names
/// by their short slots. All other slots up to the last one in use are deleted.
pub fn close_hole(raw: &mut [u8], end: usize, is_kept: impl Fn(usize) -> bool) {
    let slots = raw.as_chunks_mut::<SLOT_SIZE>().0;
    let Some(last) = slots.iter().rposition(|slot| slot[0] != SLOT_END) else {
        return;
    };
    // From the back, because a long name stands in front of what it belongs to.
    let mut is_kept_name = false;
    for (index, slot) in slots.iter_mut().enumerate().take(last + 1).skip(end).rev() {
        if slot[0] != SLOT_END && slot[11] & ATTR_LONG_NAME_MASK != ATTR_LONG_NAME {
            is_kept_name = is_kept(index);
        }
        if slot[0] == SLOT_END || !is_kept_name {
            slot[0] = SLOT_DELETED;
        }
    }
}

/// Encodes a short entry.
pub fn encode_short(
    short_name: &[u8; 11],
    case_flags: u8,
    attributes: u8,
    first_cluster: u32,
    size: u32,
    time: Timestamp,
) -> [u8; SLOT_SIZE] {
    let (date, clock, tenths) = encode_time(time);
    let mut slot = [0u8; SLOT_SIZE];
    slot[0..11].copy_from_slice(short_name);
    slot[11] = attributes;
    slot[12] = case_flags;
    slot[13] = tenths;
    slot[14..16].copy_from_slice(&clock.to_le_bytes()); // creation time
    slot[16..18].copy_from_slice(&date.to_le_bytes()); // creation date
    slot[18..20].copy_from_slice(&date.to_le_bytes()); // last access date
    slot[20..22].copy_from_slice(&((first_cluster >> 16) as u16).to_le_bytes());
    slot[22..24].copy_from_slice(&clock.to_le_bytes()); // modification time
    slot[24..26].copy_from_slice(&date.to_le_bytes()); // modification date
    slot[26..28].copy_from_slice(&(first_cluster as u16).to_le_bytes());
    slot[28..32].copy_from_slice(&size.to_le_bytes());
    slot
}

/// Encodes all slots of a new entry, in the order they go on disk: the
/// long-name slots (if `long` is set), then the short entry.
// The arguments are the fields of a directory entry; a struct for them
// would only repeat the list.
#[allow(clippy::too_many_arguments)]
pub fn encode(
    name: &str,
    short_name: &[u8; 11],
    case_flags: u8,
    long: bool,
    attributes: u8,
    first_cluster: u32,
    size: u32,
    time: Timestamp,
) -> Vec<[u8; SLOT_SIZE]> {
    let mut slots = Vec::new();
    if long {
        let mut units: Vec<u16> = name.encode_utf16().collect();
        let count = units.len().div_ceil(LONG_UNITS);
        if !units.len().is_multiple_of(LONG_UNITS) {
            // A name that does not fill its last slot is terminated with a
            // zero and padded with 0xFFFF.
            units.push(0);
            units.resize(count * LONG_UNITS, 0xFFFF);
        }
        let checksum = name::checksum(short_name);
        for number in (1..=count).rev() {
            let mut slot = [0u8; SLOT_SIZE];
            slot[0] = number as u8 | if number == count { LONG_LAST } else { 0 };
            slot[11] = ATTR_LONG_NAME;
            slot[13] = checksum;
            for (index, &offset) in LONG_UNIT_OFFSETS.iter().enumerate() {
                let unit = units[(number - 1) * LONG_UNITS + index];
                slot[offset..offset + 2].copy_from_slice(&unit.to_le_bytes());
            }
            slots.push(slot);
        }
    }
    slots.push(encode_short(short_name, case_flags, attributes, first_cluster, size, time));
    slots
}

/// How many slots an entry with a long name takes.
pub fn slots_for(name: &str) -> usize {
    name.encode_utf16().count().div_ceil(LONG_UNITS) + 1
}

/// Whether one folder can have entries with all these names. Other file systems have no such
/// limit, so it is to be asked before a folder of theirs is copied to a volume with FAT32.
pub fn fit_in_a_folder<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    /// The entries that lead to the folder itself and to the one it is in.
    const LINKS: usize = 2;
    let slots = |name: &str| if name::as_short_name(name).is_some() { 1 } else { slots_for(name) };
    LINKS + names.map(slots).sum::<usize>() <= MAX_SLOTS
}

/// The short name of the entry that leads from a folder to itself.
pub const DOT: [u8; 11] = *b".          ";
/// The short name of the entry that leads from a folder to its parent.
pub const DOT_DOT: [u8; 11] = *b"..         ";

/// Whether an entry has one of these two names, wherever it is.
pub fn is_link(slot: &[u8]) -> bool {
    slot[..11] == DOT || slot[..11] == DOT_DOT
}

/// What the first two entries of a folder say: the cluster it begins with, and that of
/// the folder it is in, each if there is such an entry.
pub fn links(raw: &[u8]) -> (Option<u32>, Option<u32>) {
    let link = |slot: usize, name: [u8; 11]| {
        let slot = &raw[slot * SLOT_SIZE..][..SLOT_SIZE];
        (slot[..11] == name && slot[11] & ATTR_LONG_NAME_MASK & !ATTR_LONG_NAME == ATTR_DIRECTORY)
            .then(|| (u16_at(slot, 20) as u32) << 16 | u16_at(slot, 26) as u32)
    };
    (link(0, DOT), link(1, DOT_DOT))
}

/// Writes these two entries. Those that are there only get the right numbers.
pub fn set_links(raw: &mut [u8], own: u32, parent: u32, now: Timestamp) {
    let there = links(raw);
    let entries = [(0, DOT, own, there.0), (1, DOT_DOT, parent, there.1)];
    for (slot, name, cluster, link) in entries {
        let slot = &mut raw[slot * SLOT_SIZE..][..SLOT_SIZE];
        match link {
            Some(_) => set_first_cluster(slot, cluster),
            None => slot.copy_from_slice(&encode_short(&name, 0, ATTR_DIRECTORY, cluster, 0, now)),
        }
    }
}

/// The part of a short entry that goes along when the entry gets another
/// name: the times, the first cluster and the size.
pub const CARRIED_FIELDS: core::ops::Range<usize> = 13..SLOT_SIZE;

/// Makes the short entry of a file lead to the contents of another one:
/// first cluster, size, attributes, and the times that belong to them. The
/// entry keeps its name, and the time it was made if that comes before the
/// one that `from` gives ([`made`]). If it does not, because both were made in
/// the same second or a clock was wrong, it was made a moment before the other
/// one from now on.
pub fn take_contents(slot: &mut [u8], from: &[u8; SLOT_SIZE]) {
    slot[11] = from[11];
    slot[18..].copy_from_slice(&from[18..]);
    if made(slot) >= made(from) {
        slot[13..18].copy_from_slice(&a_moment_before(made(from)).to_le_bytes()[..5]);
    }
}

/// When a short entry says it was made, as a number that is larger for a
/// later time, and zero if it does not say. Not checked: whatever is there
/// can be compared.
pub fn made(slot: &[u8]) -> u64 {
    // In the order of the entry: hundredths, time of day and date, each with
    // its low byte first.
    u64::from_le_bytes([slot[13], slot[14], slot[15], slot[16], slot[17], 0, 0, 0])
}

/// The latest time that comes before this one, both as [`made`] gives them,
/// but for the last days of long months. Nothing comes before zero.
fn a_moment_before(mut time: u64) -> u64 {
    // The parts of a time from the smallest to the largest: the lowest of its
    // bits, how many it has, and its first and its last value.
    const PARTS: [(u32, u32, u64, u64); 7] = [
        // Hundredths of the two seconds that the next part counts.
        (0, 8, 0, 199),
        (8, 5, 0, 29),
        (13, 6, 0, 59),
        (19, 5, 0, 23),
        // Every month has this many days.
        (24, 5, 1, 28),
        (29, 4, 1, 12),
        (33, 7, 0, 127),
    ];
    for (place, bits, first, last) in PARTS {
        let mask = ((1 << bits) - 1) << place;
        if (time & mask) >> place > first {
            return time - (1 << place);
        }
        time = time & !mask | last << place;
    }
    0
}

/// Makes a short entry lead to another first cluster.
pub fn set_first_cluster(slot: &mut [u8], first_cluster: u32) {
    slot[20..22].copy_from_slice(&((first_cluster >> 16) as u16).to_le_bytes());
    slot[26..28].copy_from_slice(&(first_cluster as u16).to_le_bytes());
}

/// Makes a short entry lead to other contents, or to fewer of them.
pub fn set_contents(slot: &mut [u8], first_cluster: u32, size: u32) {
    set_first_cluster(slot, first_cluster);
    slot[28..32].copy_from_slice(&size.to_le_bytes());
}

/// Updates the fields of a short entry that change when a file is written.
pub fn update_short(slot: &mut [u8], first_cluster: u32, size: u32, time: Timestamp) {
    let (date, _, _) = encode_time(time);
    slot[11] |= ATTR_ARCHIVE;
    slot[18..20].copy_from_slice(&date.to_le_bytes());
    set_modified(slot, time);
    set_contents(slot, first_cluster, size);
}

/// Sets the time of the last change in a short entry.
pub fn set_modified(slot: &mut [u8], time: Timestamp) {
    let (date, clock, _) = encode_time(time);
    slot[22..24].copy_from_slice(&clock.to_le_bytes());
    slot[24..26].copy_from_slice(&date.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: Timestamp = Timestamp {
        year: 2026,
        month: 12,
        day: 6,
        hour: 14,
        minute: 37,
        second: 41,
    };

    fn flatten(slots: &[[u8; SLOT_SIZE]]) -> Vec<u8> {
        slots.iter().flatten().copied().collect()
    }

    #[test]
    fn time_round_trip() {
        let (date, clock, tenths) = encode_time(TIME);
        // FAT stores seconds in steps of two; the odd second goes to the tenths.
        assert_eq!(tenths, 100);
        assert_eq!(
            decode_time(date, clock),
            Some(Timestamp {
                second: 40,
                ..TIME
            })
        );
        assert_eq!(decode_time(0, 0), None, "month and day zero are not a date");
        assert_eq!(decode_time(0x0021, 0xC000), None, "hour 24 does not exist");
        let (date, _, _) = encode_time(Timestamp {
            year: 1960,
            ..TIME
        });
        assert_eq!(decode_time(date, 0).unwrap().year, 1980);
    }

    #[test]
    fn a_moment_before_is_earlier_and_a_time() {
        let entry = |time| encode_short(b"A          ", 0, ATTR_ARCHIVE, 5, 9, time);
        let as_time = |time: u64| decode_time((time >> 24) as u16, (time >> 8) as u16);
        assert_eq!(a_moment_before(made(&entry(TIME))), made(&entry(TIME)) - 1);
        // Across the end of everything at once.
        let new_year = Timestamp {
            year: 2027,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        };
        let before = a_moment_before(made(&entry(new_year)));
        let last = Timestamp {
            year: 2026,
            month: 12,
            day: 28,
            hour: 23,
            minute: 59,
            second: 58,
        };
        assert_eq!((as_time(before), before & 0xFF), (Some(last), 199));
        // Many in a row, over a day and more.
        let mut time = made(&entry(TIME));
        for _ in 0..10_000_000 {
            let before = a_moment_before(time);
            assert!(before < time && as_time(before).is_some(), "{before:#x} before {time:#x}");
            time = before;
        }
        // The first time there is, and none at all.
        assert_eq!(a_moment_before(made(&entry(Timestamp::EPOCH))), 0);
        assert_eq!(a_moment_before(0), 0);
        assert!(a_moment_before(u64::MAX >> 24) < u64::MAX >> 24);
    }

    #[test]
    fn an_entry_that_takes_contents_over_is_the_older_one() {
        let entry = |name: &[u8; 11], first_cluster, time| encode_short(name, 0, ATTR_ARCHIVE, first_cluster, 9, time);
        let later = Timestamp { second: 59, ..TIME };
        for (old, new) in [(TIME, later), (TIME, TIME), (later, TIME)] {
            let (before, from) = (entry(b"OLD        ", 5, old), entry(b"NEW        ", 0x0007_0008, new));
            let mut after = before;
            take_contents(&mut after, &from);
            assert!(made(&after) < made(&from));
            assert_eq!(made(&after) == made(&before), old < new, "it is only changed where it has to be");
            assert_eq!((&after[..11], &after[18..]), (&before[..11], &from[18..]));
        }
    }

    #[test]
    fn short_entry_round_trip() {
        let raw = flatten(&encode("readme.txt", b"README  TXT", 0x18, false, ATTR_ARCHIVE, 0x0012_3456, 789, TIME));
        assert_eq!(raw.len(), SLOT_SIZE);
        let scan = parse(&raw).unwrap();
        assert_eq!(scan.end_slot, 1);
        let entry = &scan.entries[0];
        assert_eq!(entry.name, "readme.txt");
        assert_eq!(entry.first_cluster, 0x0012_3456);
        assert_eq!(entry.size, 789);
        assert_eq!((entry.first_slot, entry.short_slot), (0, 0));
        assert!(!entry.is_dir());
        assert_eq!(entry.modified.unwrap().minute, 37);
    }

    #[test]
    fn long_entry_round_trip() {
        for name in [
            "a long file name.text",
            "exactly13char",
            "exactly 26 characters long",
            "\u{1F600} caf\u{e9} \u{4e2d}\u{6587}.txt",
            &"x".repeat(255),
        ] {
            let slots = encode(name, b"ALONGF~1TEX", 0, true, ATTR_DIRECTORY, 5, 0, TIME);
            let units = name.encode_utf16().count();
            assert_eq!(slots.len(), units.div_ceil(13) + 1, "{name:?}");
            let scan = parse(&flatten(&slots)).unwrap();
            assert_eq!(scan.entries.len(), 1);
            let entry = &scan.entries[0];
            assert_eq!(entry.name, name);
            assert_eq!(entry.first_slot, 0);
            assert_eq!(entry.short_slot, slots.len() - 1);
            assert!(entry.is_dir());
            assert!(entry.matches(&name.to_uppercase()));
            assert!(entry.matches("alongf~1.tex"), "the 8.3 alias also names the entry");
        }
    }

    #[test]
    fn orphaned_long_slots_are_ignored() {
        let mut slots = encode("some long name.txt", b"SOMELO~1TXT", 0, true, ATTR_ARCHIVE, 5, 1, TIME);
        // Wrong checksum in the long slots: the entry falls back to its alias.
        let last = slots.len() - 1;
        slots[last][0..11].copy_from_slice(b"OTHER   TXT");
        let scan = parse(&flatten(&slots)).unwrap();
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].name, "OTHER.TXT");
        assert_eq!(scan.entries[0].first_slot, last);
        assert_eq!(scan.orphans, [0, 1]);

        // A sequence with a missing middle part.
        let mut slots = encode(&"n".repeat(30), b"NNNNNN~1   ", 0, true, ATTR_ARCHIVE, 5, 1, TIME);
        slots.remove(1);
        let scan = parse(&flatten(&slots)).unwrap();
        assert_eq!(scan.entries[0].name, "NNNNNN~1");
        assert_eq!(scan.orphans, [0, 1]);

        // Long slots followed by a deleted slot and then an unrelated entry.
        let mut raw = flatten(&encode("another long name", b"ANOTHE~1   ", 0, true, ATTR_ARCHIVE, 5, 1, TIME));
        let short_at = raw.len() - SLOT_SIZE;
        raw[short_at] = SLOT_DELETED;
        raw.extend_from_slice(&encode_short(b"ANOTHE~1   ", 0, ATTR_ARCHIVE, 9, 9, TIME));
        let scan = parse(&raw).unwrap();
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].name, "ANOTHE~1");
        assert_eq!(scan.orphans, [0, 1]);

        // The start of one name directly followed by a complete other entry,
        // and long slots at the very end of the folder.
        let interrupted = encode("a name that was never finished", b"ANAMET~1   ", 0, true, ATTR_ARCHIVE, 0, 0, TIME);
        let complete = encode("a complete name.txt", b"ACOMPL~1TXT", 0, true, ATTR_ARCHIVE, 5, 1, TIME);
        let mut raw = flatten(&interrupted[..2]);
        raw.extend_from_slice(&flatten(&complete));
        raw.extend_from_slice(&flatten(&interrupted[..1]));
        raw.extend_from_slice(&[0u8; SLOT_SIZE]);
        let scan = parse(&raw).unwrap();
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].name, "a complete name.txt");
        assert_eq!((scan.entries[0].first_slot, scan.entries[0].short_slot), (2, 4));
        assert_eq!(scan.orphans, [0, 1, 5]);
        assert_eq!(scan.end_slot, 6);

        // A well-formed folder has none.
        assert!(parse(&flatten(&complete)).unwrap().orphans.is_empty());
    }

    #[test]
    fn malformed_sequence_numbers_do_not_panic() {
        for sequence in [LONG_LAST, 0x15 | LONG_LAST, 0x3F | LONG_LAST, 0x80, 0xC0, 0x7F, 0x15] {
            let mut slots = encode("needs a long name", b"NEEDSA~1   ", 0, true, ATTR_ARCHIVE, 5, 1, TIME);
            slots[0][0] = sequence;
            slots[1][0] = sequence;
            let scan = parse(&flatten(&slots)).unwrap();
            assert_eq!(scan.entries.len(), 1, "sequence {sequence:#x}");
        }
    }

    #[test]
    fn end_marker_volume_label_and_deleted_slots() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&encode_short(b"DUFFOS     ", 0, ATTR_VOLUME_ID, 0, 0, TIME));
        raw.extend_from_slice(&encode_short(b"GONE    TXT", 0, ATTR_ARCHIVE, 3, 3, TIME));
        raw.extend_from_slice(&encode_short(b"KEPT    TXT", 0, ATTR_ARCHIVE, 4, 4, TIME));
        raw.extend_from_slice(&[0u8; SLOT_SIZE]);
        // Garbage after the end marker must never be looked at.
        raw.extend_from_slice(&encode_short(b"GHOST   TXT", 0, ATTR_ARCHIVE, 5, 5, TIME));
        raw[SLOT_SIZE] = SLOT_DELETED;
        let scan = parse(&raw).unwrap();
        assert_eq!(scan.volume_label, Some(*b"DUFFOS     "));
        assert_eq!(scan.end_slot, 3);
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].name, "KEPT.TXT");
        assert_eq!(scan.entries[0].short_slot, 2);

        let full = parse(&raw[..3 * SLOT_SIZE]).unwrap();
        assert_eq!(full.end_slot, 3, "a folder without end marker ends with its last slot");
        assert_eq!(parse(&[]).unwrap().end_slot, 0);
    }

    #[test]
    fn update_changes_only_what_a_write_changes() {
        let mut slot = encode_short(b"FILE    BIN", 0, ATTR_READ_ONLY, 0, 0, Timestamp::EPOCH);
        update_short(&mut slot, 0x00AB_CDEF, 4242, TIME);
        let scan = parse(&slot).unwrap();
        let entry = &scan.entries[0];
        assert_eq!(entry.first_cluster, 0x00AB_CDEF);
        assert_eq!(entry.size, 4242);
        assert_eq!(entry.attributes, ATTR_READ_ONLY | ATTR_ARCHIVE);
        assert_eq!(entry.modified.unwrap().year, 2026);
        // The creation date stays what it was.
        assert_eq!(u16_at(&slot, 16), encode_time(Timestamp::EPOCH).0);
    }

    #[test]
    fn later_parts_of_folders() {
        let entry = |name: &[u8; 11]| encode_short(name, 0, ATTR_ARCHIVE, 5, 100, Timestamp::EPOCH).to_vec();
        let sector = |slots: &[Vec<u8>]| {
            let mut sector = slots.concat();
            sector.resize(512, 0);
            sector
        };
        let long: Vec<u8> =
            encode("a longer name.text", b"ALONGE~1TEX", 0, true, ATTR_ARCHIVE, 5, 100, Timestamp::EPOCH).concat();
        let mut deleted = entry(b"GONE    TXT");
        deleted[0] = SLOT_DELETED;
        assert!(is_later_part(&sector(&[entry(b"FILE    TXT")])));
        assert!(is_later_part(&sector(&[deleted, long.clone(), entry(b"\x05FILE   TXT")])));
        assert!(is_later_part(&vec![entry(b"FILE    TXT"); 16].concat()), "it need not have an end");
        assert!(is_later_part(&long[32..]), "the end of a name whose beginning is in the part before");
        assert!(!is_later_part(&[0; 512]), "empty");
        assert!(!is_later_part(&sector(&[entry(b".          "), entry(b"..         ")])), "the first part");
        assert!(!is_later_part(&sector(&[entry(b"FILE    TXT"), vec![0xFF; 32]])));
        assert!(!is_later_part(&[b' '; 512]));
        assert!(!is_later_part(&[0xE5; 512]));
        let text = b"What a text has in the place of the marks of a file is a letter, nearly always.\n".repeat(7);
        assert!(!is_later_part(&text[..512]));
    }
}
