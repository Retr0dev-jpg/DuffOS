//! tar: files one behind the other, each with a head of 512 bytes, filled up
//! with zeros to a multiple of that. Two blocks of zeros are the end.
//!
//! There is no list of what is in it, and packed with [`crate::gzip`] there is
//! no way to jump into the middle either. So a [`Reader`] goes through it once,
//! from the front: it names a thing, and then hands out its bytes or passes them
//! over.
//!
//! The head has room for a hundred letters of a name and for numbers of eleven
//! digits, all in base eight. What does not fit stands in front of the file, in
//! something that looks like a file of its own: GNU tar does it in one way and
//! the standard ("pax") in another. Both are read; the second is written.
//!
//! Folders and files are read. A tar can also have links, and the names of
//! devices, for which there is no place on a volume here: they are left out and
//! counted.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use duffos_fs::Timestamp;
use duffos_lang::t;
use duffos_net::time::Zone;

use crate::names::{is_the_folder_itself, safe_name, with_slashes};
use crate::zip::Along;
use crate::{ArchiveError, Bytes, Entry, Held, MAX_NAME_BYTES, Method, PIECE_BYTES, Stop, from_seconds, to_seconds, unix_text};

const BLOCK_BYTES: usize = 512;
/// The most that may stand in front of a file about it.
const MAX_ABOUT_BYTES: u64 = 1024 * 1024;

/// Where things are in a head.
const NAME: Range<usize> = 0..100;
const MODE: Range<usize> = 100..108;
const OWNER: Range<usize> = 108..116;
const GROUP: Range<usize> = 116..124;
const SIZE: Range<usize> = 124..136;
const CHANGED: Range<usize> = 136..148;
const CHECKSUM: Range<usize> = 148..156;
const KIND: usize = 156;
const MAGIC: Range<usize> = 257..265;
const FRONT: Range<usize> = 345..500;

/// What stands at [`MAGIC`] by the standard. GNU tar has something else there,
/// and then nothing useful at [`FRONT`].
const STANDARD: &[u8; 8] = b"ustar\x0000";

const FOLDER: u8 = b'5';
const FILE: u8 = b'0';
const ABOUT_THE_NEXT: u8 = b'x';
const ABOUT_ALL: u8 = b'g';
const LONG_NAME: u8 = b'L';
const LONG_LINK: u8 = b'K';
const SPARSE: u8 = b'S';

/// Where the bytes of a tar come from, one behind the other.
pub trait Source {
    /// Fills the front of `buffer`, which has room for some, and says how many
    /// bytes it has got. None means that there are no more.
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, ArchiveError>;

    /// Passes over so many. An error if there are fewer.
    fn skip(&mut self, count: u64) -> Result<(), ArchiveError>;

    /// The tar is at its end: whether what it came from was right.
    fn finish(&mut self) -> Result<(), ArchiveError>;
}

/// So that whoever has a source can go through it and have it back.
impl<S: Source + ?Sized> Source for &mut S {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, ArchiveError> {
        (**self).read(buffer)
    }

    fn skip(&mut self, count: u64) -> Result<(), ArchiveError> {
        (**self).skip(count)
    }

    fn finish(&mut self) -> Result<(), ArchiveError> {
        (**self).finish()
    }
}

/// A tar that is not packed.
pub struct Plain<'a> {
    bytes: &'a mut dyn Bytes,
    at: u64,
}

impl<'a> Plain<'a> {
    pub fn new(bytes: &'a mut dyn Bytes) -> Self {
        Self { bytes, at: 0 }
    }
}

impl Source for Plain<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, ArchiveError> {
        let count = self.bytes.read_at(self.at, buffer)?;
        self.at += count as u64;
        Ok(count)
    }

    fn skip(&mut self, count: u64) -> Result<(), ArchiveError> {
        self.at = self.at.checked_add(count).filter(|&at| at <= self.bytes.size()).ok_or(ArchiveError::ENDS)?;
        Ok(())
    }

    fn finish(&mut self) -> Result<(), ArchiveError> {
        Ok(())
    }
}

/// What stands in front of a file about it, in place of what its head says.
#[derive(Default)]
struct About {
    name: Option<String>,
    size: Option<u64>,
    changed: Option<i64>,
}

/// Goes through a tar.
pub struct Reader<S> {
    source: S,
    zone: Zone,
    /// The bytes of the last thing that were not handed out yet, and the zeros
    /// behind them.
    left: u64,
    zeros: u64,
    /// The first head was read, so it is a tar.
    begun: bool,
    /// The things in it so far, and how many of them were left out.
    held: Held,
    left_out: usize,
    finished: bool,
    /// How many bytes of the tar are behind us once `left` and `zeros` are.
    place: u64,
}

impl<S: Source> Reader<S> {
    /// `zone` is that of the clock here: a tar has its times in universal time.
    pub fn new(source: S, zone: Zone) -> Self {
        Self { source, zone, left: 0, zeros: 0, begun: false, held: Held::default(), left_out: 0, finished: false, place: 0 }
    }

    /// The next file or folder, or `None` behind the last one.
    pub fn next_entry(&mut self) -> Result<Option<Entry>, ArchiveError> {
        let mut about = About::default();
        // Where the first of the heads begins that are about the next thing.
        let mut from = None;
        while !self.finished {
            self.source.skip(self.left.checked_add(self.zeros).ok_or(ArchiveError::ENDS)?)?;
            (self.left, self.zeros) = (0, 0);
            let head_from = self.place;
            let Some(head) = self.read_block()? else {
                self.finished = true;
                self.source.finish()?;
                break;
            };
            if !is_head(&head) {
                return Err(if self.begun { ArchiveError::Damaged(t!("a head in it makes no sense")) } else { ArchiveError::NotAnArchive });
            }
            self.begun = true;
            self.place += BLOCK_BYTES as u64;
            let kind = head[KIND];
            let size = number(&head[SIZE]).and_then(|size| u64::try_from(size).ok());
            let size = size.ok_or(ArchiveError::Damaged(t!("a length in it makes no sense")))?;
            if matches!(kind, ABOUT_THE_NEXT | ABOUT_ALL | LONG_NAME | LONG_LINK) {
                self.expect(size);
                // What is about all that follow does not go when the next one goes.
                if kind != ABOUT_ALL {
                    from.get_or_insert(head_from);
                }
                match kind {
                    ABOUT_THE_NEXT => read_records(&self.read_about(size)?, &mut about)?,
                    LONG_NAME => about.name = Some(unix_text(until_zero(&self.read_about(size)?))),
                    // Nothing that matters here is said for all files at once,
                    // and links are left out.
                    _ => {}
                }
                continue;
            }
            let about = core::mem::take(&mut about);
            let from = from.take().unwrap_or(head_from);
            let size = about.size.unwrap_or(size);
            let mut name = with_slashes(&about.name.unwrap_or_else(|| name_in(&head)));
            self.held.check(&name)?;
            self.held.add(&name);
            let is_dir = match kind {
                // Only the name says it in tars of the first years.
                FILE | b'\0' | b'7' => name.ends_with('/'),
                FOLDER => true,
                SPARSE => return Err(ArchiveError::NotSupported(t!("a file with holes"))),
                other => {
                    // Links and devices have a length at most for show, but for
                    // links to a file in the same tar.
                    self.expect(if matches!(other, b'2'..=b'6') { 0 } else { size });
                    self.left_out += 1;
                    continue;
                }
            };
            self.expect(if is_dir { 0 } else { size });
            if is_dir {
                if is_the_folder_itself(&name) {
                    continue;
                }
                name.truncate(name.trim_end_matches('/').len().max(1));
            }
            if name.len() > MAX_NAME_BYTES {
                return Err(ArchiveError::Name { name, why: t!("it is too long") });
            }
            let changed = about.changed.or_else(|| number(&head[CHANGED]));
            return Ok(Some(Entry {
                name,
                is_dir,
                size: self.left,
                packed: self.left,
                modified: changed.and_then(|seconds| from_seconds(seconds, self.zone)),
                method: Method::Stored,
                encrypted: false,
                crc: 0,
                from,
                to: self.place,
                along: Along::default(),
            }));
        }
        Ok(None)
    }

    /// Hands the bytes of the file that [`Reader::next_entry`] named last to
    /// `out`, piece by piece. Without this they are passed over.
    ///
    /// A tar has no checksum of what is in its files. Packed with gzip it has
    /// one of everything, which is known to be right at the end.
    pub fn extract(&mut self, out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>) -> Result<(), ArchiveError> {
        let mut buffer = vec![0; PIECE_BYTES];
        while self.left > 0 {
            let most = self.left.min(buffer.len() as u64) as usize;
            match self.source.read(&mut buffer[..most])? {
                0 => return Err(ArchiveError::ENDS),
                count => {
                    self.left -= count as u64;
                    out(&buffer[..count])?;
                }
            }
        }
        Ok(())
    }

    /// How many bytes of the tar the things so far take, and what else stands in
    /// front of its end: another thing can be put in the place that follows.
    pub fn place(&self) -> u64 {
        self.place
    }

    /// How many links, devices and the like were left out so far.
    pub fn left_out(&self) -> usize {
        self.left_out
    }

    /// So many bytes belong to the head that was just read.
    fn expect(&mut self, size: u64) {
        self.left = size;
        self.zeros = zeros_behind(size);
        self.place = self.place.saturating_add(size).saturating_add(self.zeros);
    }

    /// The next block; `None` at the end of the tar, which is a block of zeros,
    /// or nothing.
    fn read_block(&mut self) -> Result<Option<[u8; BLOCK_BYTES]>, ArchiveError> {
        let mut block = [0; BLOCK_BYTES];
        let mut done = 0;
        while done < BLOCK_BYTES {
            match self.source.read(&mut block[done..])? {
                0 if done == 0 && self.begun => return Ok(None),
                0 if !self.begun => return Err(ArchiveError::NotAnArchive),
                0 => return Err(ArchiveError::ENDS),
                count => done += count,
            }
        }
        Ok(block.iter().any(|&byte| byte != 0).then_some(block))
    }

    /// Reads what stands in front of a file about it.
    fn read_about(&mut self, size: u64) -> Result<Vec<u8>, ArchiveError> {
        if size > MAX_ABOUT_BYTES {
            return Err(ArchiveError::Damaged(t!("what it says about a file is too long")));
        }
        let mut about = Vec::with_capacity(size as usize);
        self.extract(&mut |piece| {
            about.extend_from_slice(piece);
            Ok(())
        })?;
        Ok(about)
    }
}

/// How many zeros follow so many bytes, up to the next block.
fn zeros_behind(size: u64) -> u64 {
    let block = BLOCK_BYTES as u64;
    (block - size % block) % block
}

/// The sum of the bytes of a head, with blanks where the sum itself stands.
fn sum(head: &[u8; BLOCK_BYTES]) -> i64 {
    let blanks = CHECKSUM.len() as i64 * i64::from(b' ');
    head.iter().map(|&byte| i64::from(byte)).sum::<i64>() - head[CHECKSUM].iter().map(|&byte| i64::from(byte)).sum::<i64>() + blanks
}

/// Whether a block is a head: its sum is the one that stands in it.
fn is_head(head: &[u8; BLOCK_BYTES]) -> bool {
    // Some old tools took a byte for a number from -128 to 127.
    let above = head.iter().enumerate().filter(|&(at, &byte)| byte >= 0x80 && !CHECKSUM.contains(&at)).count() as i64;
    number(&head[CHECKSUM]).is_some_and(|said| said == sum(head) || said == sum(head) - above * 256)
}

fn until_zero(field: &[u8]) -> &[u8] {
    &field[..field.iter().position(|&byte| byte == 0).unwrap_or(field.len())]
}

/// The name in a head: in one piece, or in two by the standard.
fn name_in(head: &[u8; BLOCK_BYTES]) -> String {
    let name = until_zero(&head[NAME]);
    let front = if head[MAGIC][..6] == STANDARD[..6] { until_zero(&head[FRONT]) } else { &[] };
    if front.is_empty() { unix_text(name) } else { unix_text(&[front, b"/", name].concat()) }
}

/// A number in a head: digits in base eight with blanks or zeros around them,
/// or for what is too large for that, bytes with the highest one first, of
/// which the first has its highest bit set.
fn number(field: &[u8]) -> Option<i64> {
    if field[0] & 0x80 != 0 {
        let first = i128::from(field[0] & 0x3F) - i128::from(field[0] & 0x40);
        let value = field[1..].iter().fold(first, |value, &byte| value << 8 | i128::from(byte));
        return i64::try_from(value).ok();
    }
    let is_around = |byte: &u8| matches!(byte, b' ' | b'\0');
    let digits = field.iter().skip_while(|byte| is_around(byte)).take_while(|byte| !is_around(byte));
    digits.copied().try_fold(0i64, |value, digit| match digit {
        b'0'..=b'7' => value.checked_mul(8)?.checked_add(i64::from(digit - b'0')),
        _ => None,
    })
}

/// Reads records as the standard has them in front of a file: each is its own
/// length, a blank, a name, `=`, a value and a line feed.
fn read_records(mut records: &[u8], about: &mut About) -> Result<(), ArchiveError> {
    const WRONG: ArchiveError = ArchiveError::Damaged(t!("what it says about a file makes no sense"));
    let decimal = |text: &[u8]| core::str::from_utf8(text).ok()?.parse::<u64>().ok();
    while !records.is_empty() {
        let blank = records.iter().position(|&byte| byte == b' ').ok_or(WRONG)?;
        let length = decimal(&records[..blank]).and_then(|length| usize::try_from(length).ok()).ok_or(WRONG)?;
        let record = records.get(blank + 1..length).and_then(|record| record.strip_suffix(b"\n")).ok_or(WRONG)?;
        records = &records[length..];
        let equals = record.iter().position(|&byte| byte == b'=').ok_or(WRONG)?;
        let (key, value) = (&record[..equals], &record[equals + 1..]);
        match key {
            b"path" => about.name = Some(unix_text(value)),
            b"size" => about.size = Some(decimal(value).ok_or(WRONG)?),
            // With parts of a second, which no volume here has.
            b"mtime" => {
                let whole = value.split(|&byte| byte == b'.').next().unwrap_or_default();
                about.changed = Some(core::str::from_utf8(whole).ok().and_then(|whole| whole.parse().ok()).ok_or(WRONG)?);
            }
            // What follows is not the file, but the pieces of it that are not
            // zero.
            key if key.starts_with(b"GNU.sparse.") => return Err(ArchiveError::NotSupported(t!("a file with holes"))),
            _ => {}
        }
    }
    Ok(())
}

/// Makes a tar, from its first byte to its last.
pub struct Writer<'a> {
    out: &'a mut dyn FnMut(&[u8]) -> Result<(), Stop>,
    zone: Zone,
    held: Held,
}

impl<'a> Writer<'a> {
    /// `out` gets the bytes one behind the other. `zone` is that of the clock
    /// the times are by.
    pub fn new(out: &'a mut dyn FnMut(&[u8]) -> Result<(), Stop>, zone: Zone) -> Self {
        Self { out, zone, held: Held::default() }
    }

    /// Adds a folder. One that is not empty need not be added: a file brings the
    /// folders in its name along.
    pub fn add_folder(&mut self, name: &str, time: Option<Timestamp>) -> Result<(), ArchiveError> {
        safe_name(name)?;
        self.put_head(&format!("{}/", name.trim_end_matches('/')), FOLDER, 0, time)
    }

    /// Adds a file of `size` bytes, whose name has a `/` behind each folder it
    /// lies in. `read` fills the front of a buffer with the next bytes and says
    /// how many, none at the end of the file.
    ///
    /// The length stands in front of the file, so it cannot be changed any more
    /// when the bytes come. Of a file that has grown, the first `size` bytes are
    /// taken. One that is shorter has zeros at its end, the tar stays in order,
    /// and the answer is [`ArchiveError::Shorter`]. After any other error the tar
    /// is worth nothing.
    pub fn add_file(
        &mut self,
        name: &str,
        time: Option<Timestamp>,
        size: u64,
        read: &mut dyn FnMut(&mut [u8]) -> Result<usize, Stop>,
    ) -> Result<(), ArchiveError> {
        safe_name(name)?;
        self.put_head(name, FILE, size, time)?;
        let mut buffer = vec![0; PIECE_BYTES];
        let mut left = size;
        while left > 0 {
            let most = left.min(buffer.len() as u64) as usize;
            match read(&mut buffer[..most])? {
                0 => break,
                count => {
                    (self.out)(&buffer[..count])?;
                    left -= count as u64;
                }
            }
        }
        self.put_zeros(left + zeros_behind(size))?;
        if left > 0 { Err(ArchiveError::Shorter) } else { Ok(()) }
    }

    /// Writes the end. Without it, some programs complain.
    pub fn finish(mut self) -> Result<(), ArchiveError> {
        self.put_zeros(2 * BLOCK_BYTES as u64)
    }

    fn put_zeros(&mut self, mut count: u64) -> Result<(), ArchiveError> {
        let zeros = [0; BLOCK_BYTES];
        while count > 0 {
            let most = count.min(zeros.len() as u64) as usize;
            (self.out)(&zeros[..most])?;
            count -= most as u64;
        }
        Ok(())
    }

    /// Writes the head of something, and in front of it what has no room there.
    fn put_head(&mut self, name: &str, kind: u8, size: u64, time: Option<Timestamp>) -> Result<(), ArchiveError> {
        const MAX_OCTAL: u64 = 0o777_7777_7777;
        self.held.check(name)?;
        self.held.add(name);
        let mut records = String::new();
        if name.len() > NAME.len() {
            records.push_str(&record("path", name));
        }
        if size > MAX_OCTAL {
            records.push_str(&record("size", &format!("{size}")));
        }
        let changed = to_seconds(time, self.zone).and_then(|seconds| u64::try_from(seconds).ok()).unwrap_or(0);
        // From the year 2242 on.
        if changed > MAX_OCTAL {
            records.push_str(&record("mtime", &format!("{changed}")));
        }
        let [size, changed] = [size, changed].map(|number| if number > MAX_OCTAL { 0 } else { number });
        if !records.is_empty() {
            let about = head("PaxHeaders/about", ABOUT_THE_NEXT, records.len() as u64, changed);
            (self.out)(&about)?;
            (self.out)(records.as_bytes())?;
            self.put_zeros(zeros_behind(records.len() as u64))?;
        }
        (self.out)(&head(name, kind, size, changed))?;
        Ok(())
    }
}

/// A record in front of a file. The length it begins with counts itself.
fn record(key: &str, value: &str) -> String {
    let others = key.len() + value.len() + 3;
    let mut length = others;
    // The length has more digits, or it is right.
    while others + format!("{length}").len() != length {
        length = others + format!("{length}").len();
    }
    format!("{length} {key}={value}\n")
}

/// The head of something. Of a name that is too long, it has the beginning.
fn head(name: &str, kind: u8, size: u64, changed: u64) -> [u8; BLOCK_BYTES] {
    let mut head = [0; BLOCK_BYTES];
    let name = &name.as_bytes()[..name.floor_char_boundary(NAME.len())];
    head[..name.len()].copy_from_slice(name);
    head[MAGIC].copy_from_slice(STANDARD);
    head[KIND] = kind;
    // All digits but the last place, which is a zero.
    let mut put = |field: Range<usize>, value: u64| {
        let digits = format!("{value:0width$o}", width = field.len() - 1);
        head[field.start..field.start + digits.len()].copy_from_slice(digits.as_bytes());
    };
    put(MODE, if kind == FOLDER { 0o755 } else { 0o644 });
    put(OWNER, 0);
    put(GROUP, 0);
    put(SIZE, size);
    put(CHANGED, changed);
    let sum = format!("{:06o}\0 ", sum(&head));
    head[CHECKSUM].copy_from_slice(sum.as_bytes());
    head
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Numbers, from};
    use crate::{MAX_ALL_NAMES_BYTES, MAX_ENTRIES, gzip, total_size};

    const WHEN: Timestamp = Timestamp { year: 2026, month: 12, day: 6, hour: 12, minute: 50, second: 11 };
    /// Rome in winter.
    const ZONE: Zone = Zone(60);

    /// A file, or a folder if it has no bytes.
    type Given<'a> = (&'a str, Option<&'a [u8]>);

    fn write(files: &[Given], out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>) {
        let mut writer = Writer::new(out, ZONE);
        for (name, data) in files {
            match data {
                Some(data) => writer.add_file(name, Some(WHEN), data.len() as u64, &mut from(data)).unwrap(),
                None => writer.add_folder(name, Some(WHEN)).unwrap(),
            }
        }
        writer.finish().unwrap();
    }

    fn written(files: &[Given]) -> Vec<u8> {
        let mut tar = Vec::new();
        write(files, &mut |piece| {
            tar.extend_from_slice(piece);
            Ok(())
        });
        tar
    }

    fn read(source: impl Source) -> Result<Vec<(Entry, Vec<u8>)>, ArchiveError> {
        let mut reader = Reader::new(source, ZONE);
        let mut found = Vec::new();
        while let Some(entry) = reader.next_entry()? {
            let mut data = Vec::new();
            reader.extract(&mut |piece| {
                data.extend_from_slice(piece);
                Ok(())
            })?;
            assert_eq!(data.len() as u64, entry.size);
            found.push((entry, data));
        }
        assert_eq!(reader.next_entry(), Ok(None));
        Ok(found)
    }

    fn assert_holds(found: &[(Entry, Vec<u8>)], files: &[Given]) {
        assert_eq!(found.len(), files.len());
        for ((entry, bytes), (name, data)) in found.iter().zip(files) {
            assert_eq!((entry.name.as_str(), entry.is_dir, entry.modified), (*name, data.is_none(), Some(WHEN)));
            assert!(bytes == data.unwrap_or_default(), "{name}");
        }
    }

    #[test]
    fn what_is_written_is_read() {
        let mut numbers = Numbers::new(23);
        let data: Vec<Vec<u8>> = [0, 1, 511, 512, 513, 32_768, 100_000].iter().map(|&size| numbers.data(size)).collect();
        // Names around the length that has room in the head, also with a letter
        // of two bytes over the edge.
        let names: Vec<String> = [1, 98, 99, 100, 101, 200].iter().map(|&length| "n".repeat(length)).collect();
        let odd = format!("{}\u{e8}\u{e8}/x", "o".repeat(98));
        let deep = "a folder with a long name/".repeat(40);
        let mut files: Vec<Given> = names.iter().zip(&data).map(|(name, data)| (name.as_str(), Some(&data[..]))).collect();
        files.extend([(odd.as_str(), Some(&data[6][..])), (deep.trim_end_matches('/'), None), ("Pictures", None), ("caff\u{e8}", Some(b""))]);
        let tar = written(&files);
        assert_eq!(tar.len() % BLOCK_BYTES, 0);
        assert_holds(&read(Plain::new(&mut &tar[..])).unwrap(), &files);
        assert_eq!(read(Plain::new(&mut &written(&[])[..])), Ok(Vec::new()));

        // The same, packed on its way.
        let mut packed = Vec::new();
        let mut out = |piece: &[u8]| {
            packed.extend_from_slice(piece);
            Ok(())
        };
        let mut writer = gzip::Writer::new(&mut out, Some("files.tar"), Some(WHEN), ZONE).unwrap();
        write(&files, &mut |piece| writer.write(piece).map_err(|_| Stop));
        writer.finish().unwrap();
        assert!(packed.len() < tar.len() / 2);
        let mut bytes = &packed[..];
        let reader = gzip::Reader::open(&mut bytes, tar.len() as u64).unwrap();
        assert_eq!((reader.name(), reader.modified(ZONE)), (Some("files.tar"), Some(WHEN)));
        assert_holds(&read(reader).unwrap(), &files);
        let mut bytes = &packed[..];
        let too_little = gzip::Reader::open(&mut bytes, tar.len() as u64 - 1).unwrap();
        assert_eq!(read(too_little), Err(ArchiveError::TooLarge));

        // What is wrong behind the last file is seen as well.
        let end = packed.len() - 5;
        packed[end] ^= 1;
        let mut bytes = &packed[..];
        assert_eq!(read(gzip::Reader::open(&mut bytes, u64::MAX).unwrap()), Err(ArchiveError::Checksum));
    }

    #[test]
    fn a_file_that_became_shorter_does_not_spoil_the_others() {
        let mut tar = Vec::new();
        let mut out = |piece: &[u8]| {
            tar.extend_from_slice(piece);
            Ok(())
        };
        let mut writer = Writer::new(&mut out, ZONE);
        assert_eq!(writer.add_file("short", None, 1000, &mut from(b"was longer")), Err(ArchiveError::Shorter));
        writer.add_file("long", None, 3, &mut from(b"was shorter")).unwrap();
        assert_eq!(writer.add_file("bad", None, 0, &mut |_| Err(Stop)), Ok(()));
        writer.finish().unwrap();
        let found = read(Plain::new(&mut &tar[..])).unwrap();
        let short = [&b"was longer"[..], &[0; 990]].concat();
        assert!(found[0].1 == short && found[1].1 == b"was" && found.len() == 3);
        // The time was not known, which is zero.
        assert_eq!(found[0].0.modified, Some(Timestamp { year: 1970, month: 1, day: 1, hour: 1, minute: 0, second: 0 }));

        let mut ignore = |_: &[u8]| Ok(());
        let mut writer = Writer::new(&mut ignore, ZONE);
        assert_eq!(writer.add_file("bad", None, 10, &mut |_| Err(Stop)), Err(ArchiveError::Stopped));
        assert!(matches!(writer.add_file("../bad", None, 0, &mut from(b"")), Err(ArchiveError::Name { .. })));
        let mut full = |_: &[u8]| Err(Stop);
        assert_eq!(Writer::new(&mut full, ZONE).add_folder("x", None), Err(ArchiveError::Stopped));
    }

    #[test]
    fn numbers_in_a_head() {
        for (field, value) in [
            (&b"0000644\0"[..], Some(0o644)),
            (b"   644 \0", Some(0o644)),
            (b"        ", Some(0)),
            (b"\0\0\0\0", Some(0)),
            (b"77777777777\0", Some(0o777_7777_7777)),
            (b"0000649\0", None),
            (b"-000001\0", None),
            (b"\x80\0\0\0\0\0\0\x02\0\0\0\x05", Some(2 << 32 | 5)),
            (b"\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFE", Some(-2)),
            (b"\x80\x01\0\0\0\0\0\0\0\0\0\0", None),
            (b"777777777777777777777777777777", None),
        ] {
            assert_eq!(number(field), value, "{field:?}");
        }
    }

    /// A head with a right sum around whatever is in it.
    fn with_sum(mut head: [u8; BLOCK_BYTES]) -> [u8; BLOCK_BYTES] {
        let said = format!("{:06o}\0 ", sum(&head));
        head[CHECKSUM].copy_from_slice(said.as_bytes());
        head
    }

    /// A tar of one thing that is described by `records`, or by nothing.
    fn described(records: &str, size: u64, data: &[u8]) -> Vec<u8> {
        let mut tar = Vec::new();
        if !records.is_empty() {
            tar.extend(head("about", ABOUT_THE_NEXT, records.len() as u64, 0));
            tar.extend(records.as_bytes());
            tar.resize(tar.len().next_multiple_of(BLOCK_BYTES), 0);
        }
        tar.extend(head("a", FILE, size, 0));
        tar.extend(data);
        tar.resize(tar.len().next_multiple_of(BLOCK_BYTES), 0);
        tar.extend([0; 2 * BLOCK_BYTES]);
        tar
    }

    fn read_described(records: &str, size: u64, data: &[u8]) -> Result<Vec<(Entry, Vec<u8>)>, ArchiveError> {
        read(Plain::new(&mut &described(records, size, data)[..]))
    }

    #[test]
    fn what_stands_in_front_of_a_file() {
        let records = [record("comment", "an = in it\nand a line"), record("path", "b/c\u{e8}"), record("mtime", "1796557811.75"), record("size", "5")];
        let found = read_described(&records.concat(), 0, b"hello").unwrap();
        assert_eq!((found[0].0.name.as_str(), found[0].1.as_slice(), found[0].0.modified), ("b/c\u{e8}", &b"hello"[..], Some(WHEN)));
        // Lengths of records at which their own length gets another digit.
        for length in 0..1200 {
            let text = record("path", &"x".repeat(length));
            assert_eq!(text.split_once(' ').unwrap().0.parse::<usize>().unwrap(), text.len());
        }
        for wrong in ["x", "5 a=b", "5 a=b\n\n", "99 path=a\n", "0 a=b\n", "3 a=b\n", "7 path=", "9 path a\n", "18446744073709551616 a=b\n", "9 size=x\n", "10 size=-1\n"] {
            let why = "it is damaged (what it says about a file makes no sense)";
            assert_eq!(read_described(wrong, 0, b"").unwrap_err().to_string(), why, "{wrong:?}");
        }
        // The name of a link to the folder outside is no matter: it is left out.
        let mut tar = Vec::new();
        let mut link = head("out", b'2', 0, 0);
        link[157..160].copy_from_slice(b"../");
        tar.extend(with_sum(link));
        tar.extend(described("", 5, b"hello"));
        let mut bytes = &tar[..];
        let mut reader = Reader::new(Plain::new(&mut bytes), ZONE);
        assert_eq!(reader.next_entry().unwrap().unwrap().name, "a");
        assert_eq!(reader.left_out(), 1);
    }

    #[test]
    fn lengths_are_not_believed() {
        // Longer than the archive.
        assert_eq!(read_described("", 5000, b"hello"), Err(ArchiveError::ENDS));
        assert_eq!(read_described(&record("size", &format!("{}", u64::MAX)), 0, b""), Err(ArchiveError::ENDS));
        assert_eq!(read_described(&record("size", &format!("{}", u64::MAX - 100)), 0, b""), Err(ArchiveError::ENDS));
        // Listing passes over what is not there, and sees it.
        let tar = described(&record("size", "99999999999"), 0, b"");
        let mut bytes = &tar[..];
        let mut reader = Reader::new(Plain::new(&mut bytes), ZONE);
        let claimed = reader.next_entry().unwrap().unwrap();
        assert_eq!(total_size(&[claimed]), 99_999_999_999);
        assert_eq!(reader.next_entry(), Err(ArchiveError::ENDS));
        // A length below zero, and something about a file that is a gigabyte.
        let mut negative = head("a", FILE, 0, 0);
        negative[SIZE].fill(0xFF);
        assert!(matches!(read(Plain::new(&mut &with_sum(negative)[..])), Err(ArchiveError::Damaged(_))));
        let about = head("a", LONG_NAME, 1 << 30, 0);
        assert!(matches!(read(Plain::new(&mut &about[..])), Err(ArchiveError::Damaged("what it says about a file is too long"))));
        let long = described(&record("path", &"x/".repeat(3000)), 0, b"");
        assert!(matches!(read(Plain::new(&mut &long[..])), Err(ArchiveError::Name { .. })));
    }

    /// A tar that is the same thing again and again. Packed, it is a small file.
    struct Endless {
        thing: Vec<u8>,
        at: usize,
    }

    impl Source for Endless {
        fn read(&mut self, buffer: &mut [u8]) -> Result<usize, ArchiveError> {
            let rest = &self.thing[self.at % self.thing.len()..];
            let count = buffer.len().min(rest.len());
            buffer[..count].copy_from_slice(&rest[..count]);
            self.at += count;
            Ok(count)
        }

        fn skip(&mut self, count: u64) -> Result<(), ArchiveError> {
            self.at += count as usize;
            Ok(())
        }

        fn finish(&mut self) -> Result<(), ArchiveError> {
            Ok(())
        }
    }

    /// So many things are read, and then there is an error. What is written ends
    /// at the same place.
    #[test]
    fn there_is_a_limit_to_what_is_in_memory() {
        let long = "a folder with a long name/".repeat(60) + "file";
        for (name, most, why) in [
            ("a", MAX_ENTRIES, ArchiveError::TooMany),
            (&long, MAX_ALL_NAMES_BYTES / long.len(), ArchiveError::TooLarge),
        ] {
            let mut thing = written(&[(name, Some(b""))]);
            thing.truncate(thing.len() - 2 * BLOCK_BYTES);
            let mut reader = Reader::new(Endless { thing, at: 0 }, ZONE);
            for number in 0..most {
                assert!(matches!(reader.next_entry(), Ok(Some(_))), "{number}");
            }
            assert_eq!(reader.next_entry(), Err(why.clone()));

            let mut ignore = |_: &[u8]| Ok(());
            let mut writer = Writer::new(&mut ignore, ZONE);
            (0..most).for_each(|_| writer.add_file(name, None, 0, &mut from(b"")).unwrap());
            assert_eq!(writer.add_file(name, None, 0, &mut from(b"")), Err(why));
        }
    }

    /// Eleven digits in base eight end in the year 2242.
    #[test]
    fn a_time_may_be_far_away() {
        for (year, records) in [(2242, false), (2243, true), (9999, true)] {
            let time = Timestamp { year, month: 2, ..WHEN };
            let mut tar = Vec::new();
            let mut out = |piece: &[u8]| {
                tar.extend_from_slice(piece);
                Ok(())
            };
            Writer::new(&mut out, ZONE).add_file("a", Some(time), 0, &mut from(b"")).unwrap();
            assert_eq!((tar[KIND] == ABOUT_THE_NEXT, tar.len() > BLOCK_BYTES), (records, records), "{year}");
            assert_eq!(read(Plain::new(&mut &tar[..])).unwrap()[0].0.modified, Some(time));
        }
    }

    #[test]
    fn a_head_has_to_have_the_right_sum() {
        let mut tar = written(&[("a", Some(b"hello")), ("b", Some(b"again"))]);
        let second = 2 * BLOCK_BYTES;
        tar[second] = b'x';
        assert_eq!(read(Plain::new(&mut &tar[..])).unwrap_err(), ArchiveError::Damaged("a head in it makes no sense"));
        tar[0] = b'x';
        assert_eq!(read(Plain::new(&mut &tar[..])).unwrap_err(), ArchiveError::NotAnArchive);
        // Sums of tools that took a byte for a number with a sign.
        let mut head = head("caff\u{e8}", FILE, 0, 0);
        let said = format!("{:06o}\0 ", sum(&head) - 2 * 256);
        head[CHECKSUM].copy_from_slice(said.as_bytes());
        assert_eq!(read(Plain::new(&mut &head[..])).unwrap()[0].0.name, "caff\u{e8}");
    }
}
