//! Reading a ZIP archive.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fs::crc::Crc32;
use duffos_lang::t;

use super::*;
use crate::deflate::Inflater;
use crate::names::{is_the_folder_itself, with_slashes};
use crate::{ArchiveError, Bytes, Entry, Held, MAX_NAME_BYTES, Method, PIECE_BYTES, Stop, read_exactly};

/// The longest comment behind an archive.
const MAX_COMMENT_BYTES: usize = u16::MAX as usize;

const NOT_WHERE_IT_SAYS: ArchiveError = ArchiveError::Damaged(t!("its list of contents is not where it says"));

/// What the end of an archive says about it.
struct Ending {
    /// Where the directory is, and how long.
    directory: u64,
    directory_bytes: u64,
    /// What stands in front of the archive, such as a program that unpacks it.
    /// The places in the archive do not know about it.
    in_front: u64,
    /// The things in the directory.
    count: u64,
    /// The bits `count` was written with: a writer that does not know numbers
    /// of 64 bits leaves out the others.
    count_mask: u64,
}

/// Looks for the end of an archive, from the last byte on: a comment of any
/// length may follow it, and other things that do not belong there.
///
/// The last one counts, and an archive in which that was cut off is damaged. If
/// one in front of it were taken then, an archive could be made in which other
/// programs find other files than this one.
fn find_end(bytes: &mut dyn Bytes) -> Result<Ending, ArchiveError> {
    let size = bytes.size();
    let tail_bytes = size.min((END_BYTES + MAX_COMMENT_BYTES) as u64) as usize;
    let mut tail = vec![0; tail_bytes];
    let tail_from = size - tail_bytes as u64;
    read_exactly(bytes, tail_from, &mut tail)?;

    for at in (0..tail_bytes).rev() {
        let rest = &tail[at..];
        if !rest.starts_with(&END.to_le_bytes()) {
            continue;
        }
        let end = rest.first_chunk().ok_or(ArchiveError::ENDS)?;
        if let Some(ending) = read_end(bytes, end, tail_from + at as u64)? {
            let comment_bytes = usize::from(u16_at(end, 20));
            return if END_BYTES + comment_bytes > rest.len() { Err(ArchiveError::ENDS) } else { Ok(ending) };
        }
    }
    let mut start = [0; 4];
    let begins_like_one = size >= 4 && read_exactly(bytes, 0, &mut start).is_ok() && u32_at(&start, 0) == LOCAL;
    Err(if begins_like_one { ArchiveError::Damaged(t!("its list of contents is missing")) } else { ArchiveError::NotAnArchive })
}

/// Reads the end of the archive at `place`. `None` if these bytes only look
/// like one, as something in a comment may.
fn read_end(bytes: &mut dyn Bytes, end: &[u8; END_BYTES], place: u64) -> Result<Option<Ending>, ArchiveError> {
    let mut parts = [u32::from(u16_at(end, 4)), u32::from(u16_at(end, 6))];
    let mut counts = [u64::from(u16_at(end, 8)), u64::from(u16_at(end, 10))];
    let mut directory_bytes = u64::from(u32_at(end, 12));
    let mut directory = u64::from(u32_at(end, 16));
    let mut count_mask = u64::from(u16::MAX);
    let mut directory_ends = place;

    let sees_64 = parts.contains(&u32::from(SEE_64_SHORT))
        || counts.contains(&u64::from(SEE_64_SHORT))
        || [directory_bytes, directory].contains(&u64::from(SEE_64));
    if sees_64 && let Some((record, record_place)) = find_end_64(bytes, place)? {
        parts = [u32_at(&record, 16), u32_at(&record, 20)];
        counts = [u64_at(&record, 24), u64_at(&record, 32)];
        directory_bytes = u64_at(&record, 40);
        directory = u64_at(&record, 48);
        count_mask = u64::MAX;
        directory_ends = record_place;
    }

    let Some(in_front) = directory.checked_add(directory_bytes).and_then(|end| directory_ends.checked_sub(end)) else {
        return Ok(None);
    };
    if parts != [0, 0] || counts[0] != counts[1] {
        return Err(ArchiveError::SeveralParts);
    }
    let mut ending = Ending { directory: directory + in_front, directory_bytes, in_front, count: counts[1], count_mask };
    if ending.count > 0 && !is_central(bytes, ending.directory)? {
        // Something lies between the directory and the end, not in front of
        // the archive.
        ending.directory = directory;
        ending.in_front = 0;
        if !is_central(bytes, directory)? {
            return Err(NOT_WHERE_IT_SAYS);
        }
    }
    Ok(Some(ending))
}

/// The end with numbers of 64 bits that belongs to the one at `place`, and
/// where it is.
fn find_end_64(bytes: &mut dyn Bytes, place: u64) -> Result<Option<([u8; END_64_BYTES], u64)>, ArchiveError> {
    let Some(locator_place) = place.checked_sub(LOCATOR_BYTES as u64) else {
        return Ok(None);
    };
    let mut locator = [0; LOCATOR_BYTES];
    read_exactly(bytes, locator_place, &mut locator)?;
    if u32_at(&locator, 0) != LOCATOR {
        return Ok(None);
    }
    let mut record = [0; END_64_BYTES];
    // Where it says, or right in front if there is more in front of the archive
    // than the archive knows of.
    let said = u64_at(&locator, 8);
    let right_in_front = locator_place.checked_sub(END_64_BYTES as u64);
    for record_place in [Some(said), right_in_front].into_iter().flatten() {
        let has_room = record_place.checked_add(END_64_BYTES as u64).is_some_and(|end| end <= locator_place);
        if has_room {
            read_exactly(bytes, record_place, &mut record)?;
            if u32_at(&record, 0) == END_64 {
                return Ok(Some((record, record_place)));
            }
        }
    }
    Err(NOT_WHERE_IT_SAYS)
}

/// Whether a head of the directory begins at `place`.
fn is_central(bytes: &mut dyn Bytes, place: u64) -> Result<bool, ArchiveError> {
    let mut start = [0; 4];
    match read_exactly(bytes, place, &mut start) {
        Ok(()) => Ok(u32_at(&start, 0) == CENTRAL),
        Err(ArchiveError::Stopped) => Err(ArchiveError::Stopped),
        Err(_) => Ok(false),
    }
}

/// Goes through a part of the archive from the front, with little of it in
/// memory.
struct Window<'a> {
    bytes: &'a mut dyn Bytes,
    /// Where the next bytes are fetched, and where the part ends.
    at: u64,
    end: u64,
    /// What was fetched, and up to where it is used up.
    held: Vec<u8>,
    used: usize,
}

impl Window<'_> {
    /// The next `count` bytes.
    fn take(&mut self, count: usize) -> Result<&[u8], ArchiveError> {
        if self.held.len() - self.used < count {
            self.held.drain(..self.used);
            self.used = 0;
            let old = self.held.len();
            let more = (self.end - self.at).min((count.max(PIECE_BYTES) - old) as u64) as usize;
            if old + more < count {
                return Err(ArchiveError::ENDS);
            }
            self.held.resize(old + more, 0);
            read_exactly(self.bytes, self.at, &mut self.held[old..])?;
            self.at += more as u64;
        }
        self.used += count;
        Ok(&self.held[self.used - count..self.used])
    }

    /// The bytes that were not taken yet.
    fn left(&self) -> u64 {
        self.end - self.at + (self.held.len() - self.used) as u64
    }
}

/// The bytes of the field with this number, among those behind a name.
fn field(mut extra: &[u8], number: u16) -> Option<&[u8]> {
    while extra.len() >= 4 {
        let (id, length) = (u16_at(extra, 0), usize::from(u16_at(extra, 2)));
        // What is cut short here belongs to nothing that is needed, or is
        // missed by whoever needs it.
        let content = extra.get(4..4 + length)?;
        if id == number {
            return Some(content);
        }
        extra = &extra[4 + length..];
    }
    None
}

/// The name of a file: the one in UTF-8 that some writers add, if it belongs to
/// the one in the head and was not left there when that was changed.
fn name_of(name: &[u8], extra: &[u8]) -> String {
    if let Some([1, crc @ ..]) = field(extra, EXTRA_NAME)
        && let Some((crc, better)) = crc.split_first_chunk::<4>()
        && u32::from_le_bytes(*crc) == crc_of(name)
        && let Ok(better) = core::str::from_utf8(better)
    {
        return String::from(better);
    }
    text(name)
}

pub(super) fn crc_of(data: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.add(data);
    crc.value()
}

/// What is in an archive, in the order of its directory. An archive that
/// contradicts itself in it is refused as a whole.
pub fn list(bytes: &mut dyn Bytes) -> Result<Vec<Entry>, ArchiveError> {
    let ending = find_end(bytes)?;
    let mut window = Window {
        bytes,
        at: ending.directory,
        end: ending.directory + ending.directory_bytes,
        held: Vec::new(),
        used: 0,
    };
    let mut entries = Vec::new();
    let mut held = Held::default();
    // Less than a head at the end is seen by the count.
    while window.left() >= CENTRAL_BYTES as u64 {
        let head = window.take(CENTRAL_BYTES)?;
        let head: [u8; CENTRAL_BYTES] = core::array::from_fn(|index| head[index]);
        match u32_at(&head, 0) {
            CENTRAL => {}
            // A signature under the directory, which nothing writes any more.
            SIGNATURE => break,
            _ => return Err(ArchiveError::Damaged(t!("its list of contents makes no sense"))),
        }
        let entry = read_entry(&mut window, &head, &ending)?;
        held.check(&entry.name)?;
        held.add(&entry.name);
        entries.push(entry);
    }
    if held.things as u64 & ending.count_mask != ending.count {
        return Err(ArchiveError::Damaged(t!("its list of contents is not complete")));
    }
    find_ends(&mut entries, ending.directory)?;
    entries.retain(|entry| !(entry.is_dir && is_the_folder_itself(&entry.name)));
    Ok(entries)
}

/// Reads one thing of the directory; `head` is the front of it.
fn read_entry(window: &mut Window, head: &[u8; CENTRAL_BYTES], ending: &Ending) -> Result<Entry, ArchiveError> {
    let made_by = head[5];
    let flags = u16_at(head, 8);
    let method = Method::from_number(u16_at(head, 10));
    let modified = from_dos(u16_at(head, 14), u16_at(head, 12));
    let crc = u32_at(head, 16);
    let (packed, size) = (u32_at(head, 20), u32_at(head, 24));
    let (name_bytes, extra_bytes) = (usize::from(u16_at(head, 28)), usize::from(u16_at(head, 30)));
    let comment_bytes = usize::from(u16_at(head, 32));
    let part = u16_at(head, 34);
    let attributes = u32_at(head, 38);
    let from = u32_at(head, 42);

    let behind = window.take(name_bytes + extra_bytes)?;
    let (name, extra) = behind.split_at(name_bytes);
    let mut name = with_slashes(&name_of(name, extra));
    // Only the numbers that have no room in the head are in the field, one
    // behind the other.
    let mut wide = field(extra, EXTRA_64).unwrap_or_default();
    let mut number = |short: u32| -> Result<u64, ArchiveError> {
        if short != SEE_64 {
            return Ok(u64::from(short));
        }
        let (number, rest) = wide.split_first_chunk::<8>().ok_or(ArchiveError::Damaged(t!("a length in it is missing")))?;
        wide = rest;
        Ok(u64::from_le_bytes(*number))
    };
    let (size, packed, from) = (number(size)?, number(packed)?, number(from)?);
    window.take(comment_bytes)?;

    if part != 0 && part != SEE_64_SHORT {
        return Err(ArchiveError::SeveralParts);
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(ArchiveError::Name { name, why: t!("it is too long") });
    }
    let slash = name.ends_with('/');
    if slash {
        name.truncate(name.trim_end_matches('/').len().max(1));
    }
    // MS-DOS and Windows, which mark a folder with an attribute.
    let marked = matches!(made_by, 0 | 10 | 11 | 14) && attributes & FOLDER_ATTRIBUTE != 0 && size == 0;
    let from = from.checked_add(ending.in_front).ok_or(ArchiveError::ENDS)?;
    // At least so far. How long the name and the rest of its own head are is
    // known when that is read.
    let to = from.checked_add(LOCAL_BYTES as u64).and_then(|place| place.checked_add(packed)).ok_or(ArchiveError::ENDS)?;
    let along = Along { system: made_by, attributes, flags: flags & HOW_PACKED };
    Ok(Entry { name, is_dir: slash || marked, size, packed, modified, method, encrypted: flags & ENCRYPTED != 0, crc, from, to, along })
}

/// Finds out where the bytes that belong to each file end at the latest: where
/// the next one begins, or the directory.
///
/// Two files that share bytes are a trap: a few megabytes can be listed a
/// thousand times, each time as a file of its own that unpacks to gigabytes.
fn find_ends(entries: &mut [Entry], directory: u64) -> Result<(), ArchiveError> {
    let mut order: Vec<(u64, usize)> = entries.iter().enumerate().map(|(index, entry)| (entry.from, index)).collect();
    order.sort_unstable();
    for place in 0..order.len() {
        let next = order.get(place + 1).map_or(directory, |&(from, _)| from);
        let entry = &mut entries[order[place].1];
        if entry.to > next {
            return Err(ArchiveError::Damaged(t!("files in it lie over each other")));
        }
        entry.to = next;
    }
    Ok(())
}

/// Unpacks a file of the archive that [`list`] has named, and hands it to `out`
/// piece by piece. `out` never gets more than the `size` of the entry.
///
/// Whether the bytes are the right ones is known at the end. If this returns an
/// error, what `out` has got by then is worth nothing.
pub fn extract(
    bytes: &mut dyn Bytes,
    entry: &Entry,
    out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>,
) -> Result<(), ArchiveError> {
    if entry.encrypted {
        return Err(ArchiveError::Encrypted);
    }
    if let Method::Other(_) = entry.method {
        return Err(ArchiveError::Method(entry.method));
    }
    let from = find_data(bytes, entry)?;
    let mut inflater = match entry.method {
        Method::Deflated => Some(Inflater::new(from, from + entry.packed)),
        _ => None,
    };
    let mut buffer = vec![0; PIECE_BYTES];
    let mut crc = Crc32::new();
    let mut done = 0;
    loop {
        let count = match &mut inflater {
            Some(inflater) => inflater.read(bytes, &mut buffer)?,
            None => {
                let count = (entry.packed - done).min(buffer.len() as u64) as usize;
                read_exactly(bytes, from + done, &mut buffer[..count])?;
                count
            }
        };
        if count == 0 {
            break;
        }
        done += count as u64;
        if done > entry.size {
            return Err(ArchiveError::Damaged(t!("a file in it is longer than it says")));
        }
        crc.add(&buffer[..count]);
        out(&buffer[..count])?;
    }
    if done < entry.size {
        return Err(ArchiveError::Damaged(t!("a file in it is shorter than it says")));
    }
    if crc.value() != entry.crc { Err(ArchiveError::Checksum) } else { Ok(()) }
}

/// Where the bytes of a file begin, behind its own head.
pub(super) fn find_data(bytes: &mut dyn Bytes, entry: &Entry) -> Result<u64, ArchiveError> {
    let mut head = [0; LOCAL_BYTES];
    read_exactly(bytes, entry.from, &mut head)?;
    if u32_at(&head, 0) != LOCAL {
        return Err(ArchiveError::Damaged(t!("a file in it is not where the list says")));
    }
    let behind = LOCAL_BYTES as u64 + u64::from(u16_at(&head, 26)) + u64::from(u16_at(&head, 28));
    let from = entry.from.checked_add(behind).ok_or(ArchiveError::ENDS)?;
    match from.checked_add(entry.packed) {
        Some(end) if end <= entry.to => Ok(from),
        _ => Err(ArchiveError::Damaged(t!("files in it lie over each other"))),
    }
}
