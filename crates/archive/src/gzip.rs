//! gzip: one file, packed. What is packed is most often a tar, and then the
//! two together are a `.tar.gz` or `.tgz`.
//!
//! ```text
//! 10     1F 8B, 8 for deflate, flags, when the file was changed, two hints
//! ...    by the flags: more, the name of the file, a comment, a checksum
//! ...    the packed bytes
//! 8      the checksum of the file, and its length without what is above 32 bits
//! ```
//!
//! Several of them behind each other are one file: that of all together.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::Timestamp;
use duffos_fs::crc::Crc32;
use duffos_lang::t;
use duffos_net::time::Zone;

use crate::deflate::{Deflater, Inflater};
use crate::{ArchiveError, Bytes, MAX_NAME_BYTES, Stop, from_seconds, read_exactly, tar, to_seconds, unix_text};

const HEAD_BYTES: usize = 10;
const END_BYTES: usize = 8;
const SIGNATURE: [u8; 2] = [0x1F, 0x8B];
const DEFLATE: u8 = 8;

/// What the flags say is there besides. What the last three mean nobody knows,
/// and so nobody could read what follows.
const CHECKSUM: u8 = 1 << 1;
const EXTRA: u8 = 1 << 2;
const NAME: u8 = 1 << 3;
const COMMENT: u8 = 1 << 4;
const UNKNOWN: u8 = 0xE0;

/// The longest comment that is passed over.
const MAX_COMMENT_BYTES: usize = 64 * 1024;
/// The number that stands for a system that is not known.
const UNKNOWN_SYSTEM: u8 = 255;

/// Unpacks a gzip.
pub struct Reader<'a> {
    bytes: &'a mut dyn Bytes,
    inflater: Inflater,
    name: Option<String>,
    changed: u32,
    /// Of the one of several that is being unpacked.
    crc: Crc32,
    count: u64,
    /// What may still be unpacked in all.
    left: u64,
    finished: bool,
}

/// What a head says, and where the packed bytes begin.
struct Head {
    name: Option<String>,
    changed: u32,
    data: u64,
}

/// Reads text that ends with a zero, and says where it goes on behind that.
fn read_text(bytes: &mut dyn Bytes, mut at: u64, longest: usize) -> Result<(Vec<u8>, u64), ArchiveError> {
    let mut text = Vec::new();
    let mut piece = [0; 64];
    loop {
        let count = bytes.read_at(at, &mut piece)?;
        if count == 0 {
            return Err(ArchiveError::ENDS);
        }
        let end = piece[..count].iter().position(|&byte| byte == 0);
        text.extend_from_slice(&piece[..end.unwrap_or(count)]);
        if text.len() > longest {
            return Err(ArchiveError::Damaged(t!("the text in front of it has no end")));
        }
        match end {
            Some(end) => return Ok((text, at + end as u64 + 1)),
            None => at += count as u64,
        }
    }
}

fn read_head(bytes: &mut dyn Bytes, from: u64) -> Result<Head, ArchiveError> {
    let mut head = [0; HEAD_BYTES];
    read_exactly(bytes, from, &mut head)?;
    let flags = head[3];
    if head[2] != DEFLATE || flags & UNKNOWN != 0 {
        return Err(ArchiveError::NotSupported(t!("a kind of gzip that nobody uses")));
    }
    let mut at = from + HEAD_BYTES as u64;
    if flags & EXTRA != 0 {
        let mut length = [0; 2];
        read_exactly(bytes, at, &mut length)?;
        at += 2 + u64::from(u16::from_le_bytes(length));
    }
    let mut name = None;
    if flags & NAME != 0 {
        let (text, behind) = read_text(bytes, at, MAX_NAME_BYTES)?;
        name = Some(unix_text(&text)).filter(|name| !name.is_empty());
        at = behind;
    }
    if flags & COMMENT != 0 {
        at = read_text(bytes, at, MAX_COMMENT_BYTES)?.1;
    }
    if flags & CHECKSUM != 0 {
        at += 2;
    }
    Ok(Head { name, changed: u32::from_le_bytes([head[4], head[5], head[6], head[7]]), data: at })
}

/// Whether a gzip begins at `at`.
fn begins(bytes: &mut dyn Bytes, at: u64) -> Result<bool, ArchiveError> {
    let mut start = [0; 2];
    match read_exactly(bytes, at, &mut start) {
        Ok(()) => Ok(start == SIGNATURE),
        Err(ArchiveError::Stopped) => Err(ArchiveError::Stopped),
        Err(_) => Ok(false),
    }
}

impl<'a> Reader<'a> {
    /// Begins to unpack. A gzip does not say how much will come of it: the
    /// length at its end can be any number, and a small file can unpack to a
    /// thousand times its length. So `limit` says how many bytes there is room
    /// for, and more is an error.
    pub fn open(bytes: &'a mut dyn Bytes, limit: u64) -> Result<Self, ArchiveError> {
        if !begins(bytes, 0)? {
            return Err(ArchiveError::NotAnArchive);
        }
        let head = read_head(bytes, 0)?;
        let inflater = Inflater::new(head.data, bytes.size());
        Ok(Self {
            bytes,
            inflater,
            name: head.name,
            changed: head.changed,
            crc: Crc32::new(),
            count: 0,
            left: limit,
            finished: false,
        })
    }

    /// The name the file had, if that was written down. It is to go through
    /// [`crate::safe_name`] before it is used.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// When the file was changed, by a clock in `zone`.
    pub fn modified(&self, zone: Zone) -> Option<Timestamp> {
        (self.changed != 0).then(|| from_seconds(self.changed.into(), zone)).flatten()
    }

    /// How many of the packed bytes are used up, to show how far it is.
    pub fn place(&self) -> u64 {
        self.inflater.place()
    }

    /// Unpacks the next bytes into `buffer`, which has room for some, and says
    /// how many. None means that it was all, and that all of it was right.
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize, ArchiveError> {
        while !self.finished {
            let count = self.inflater.read(self.bytes, buffer)?;
            if count == 0 {
                self.go_on()?;
                continue;
            }
            self.left = self.left.checked_sub(count as u64).ok_or(ArchiveError::TooLarge)?;
            self.crc.add(&buffer[..count]);
            self.count += count as u64;
            return Ok(count);
        }
        Ok(0)
    }

    /// Checks what stands behind the packed bytes, and goes on to the next gzip
    /// if there is one. Zeros up to the end are left from the times of tapes.
    /// Anything else may be the next gzip with a damaged head, and whoever unpacks
    /// has to know that something is missing.
    fn go_on(&mut self) -> Result<(), ArchiveError> {
        let at = self.inflater.place();
        let mut end = [0; END_BYTES];
        read_exactly(self.bytes, at, &mut end)?;
        let [crc, length] = [&end[..4], &end[4..]].map(|half| u32::from_le_bytes([half[0], half[1], half[2], half[3]]));
        if crc != self.crc.value() || length != self.count as u32 {
            return Err(ArchiveError::Checksum);
        }
        let next = at + END_BYTES as u64;
        if begins(self.bytes, next)? {
            let head = read_head(self.bytes, next)?;
            self.inflater.restart(head.data);
            self.crc = Crc32::new();
            self.count = 0;
            return Ok(());
        }
        self.finished = true;
        let mut at = next;
        let mut rest = [0; 512];
        loop {
            match self.bytes.read_at(at, &mut rest)? {
                0 => return Ok(()),
                count if rest[..count].iter().all(|&byte| byte == 0) => at += count as u64,
                _ => return Err(ArchiveError::Damaged(t!("what stands behind it does not belong there"))),
            }
        }
    }
}

/// A tar that is packed.
impl tar::Source for Reader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, ArchiveError> {
        Reader::read(self, buffer)
    }

    fn skip(&mut self, mut count: u64) -> Result<(), ArchiveError> {
        let mut buffer = [0; 4096];
        while count > 0 {
            let most = count.min(buffer.len() as u64) as usize;
            match self.read(&mut buffer[..most])? {
                0 => return Err(ArchiveError::ENDS),
                done => count -= done as u64,
            }
        }
        Ok(())
    }

    /// Unpacks the rest as well: the checksum stands behind it.
    fn finish(&mut self) -> Result<(), ArchiveError> {
        let mut buffer = [0; 4096];
        while self.read(&mut buffer)? > 0 {}
        Ok(())
    }
}

/// Packs a file.
pub struct Writer<'a> {
    out: &'a mut dyn FnMut(&[u8]) -> Result<(), Stop>,
    deflater: Deflater,
    crc: Crc32,
    count: u64,
}

impl<'a> Writer<'a> {
    /// `out` gets what is packed. The name is that of the file alone, without
    /// folders; `time` is by a clock in `zone`.
    pub fn new(
        out: &'a mut dyn FnMut(&[u8]) -> Result<(), Stop>,
        name: Option<&str>,
        time: Option<Timestamp>,
        zone: Zone,
    ) -> Result<Self, ArchiveError> {
        // Zero stands for "not known", as for times before 1970.
        let changed = to_seconds(time, zone).and_then(|seconds| u32::try_from(seconds).ok()).unwrap_or(0);
        let name = name.filter(|name| !name.contains('\0'));
        let mut head = Vec::from(SIGNATURE);
        head.extend([DEFLATE, if name.is_some() { NAME } else { 0 }]);
        head.extend(changed.to_le_bytes());
        head.extend([0, UNKNOWN_SYSTEM]);
        if let Some(name) = name {
            head.extend(name.as_bytes());
            head.push(0);
        }
        out(&head)?;
        Ok(Self { out, deflater: Deflater::new(), crc: Crc32::new(), count: 0 })
    }

    /// Packs the next bytes of the file.
    pub fn write(&mut self, data: &[u8]) -> Result<(), ArchiveError> {
        self.crc.add(data);
        self.count += data.len() as u64;
        self.deflater.write(data, self.out)
    }

    /// Writes the end, without which it cannot be unpacked.
    pub fn finish(mut self) -> Result<(), ArchiveError> {
        self.deflater.finish(self.out)?;
        let mut end = [0; END_BYTES];
        end[..4].copy_from_slice(&self.crc.value().to_le_bytes());
        end[4..].copy_from_slice(&(self.count as u32).to_le_bytes());
        Ok((self.out)(&end)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Numbers;

    fn packed(data: &[u8]) -> Vec<u8> {
        let mut packed = Vec::new();
        let mut out = |piece: &[u8]| {
            packed.extend_from_slice(piece);
            Ok(())
        };
        let mut writer = Writer::new(&mut out, None, None, Zone::UTC).unwrap();
        data.chunks(1234).for_each(|piece| writer.write(piece).unwrap());
        writer.finish().unwrap();
        packed
    }

    fn unpacked(mut bytes: &[u8]) -> Result<Vec<u8>, ArchiveError> {
        let mut reader = Reader::open(&mut bytes, u64::MAX)?;
        let (mut data, mut buffer) = (Vec::new(), vec![0; 40_000]);
        loop {
            match reader.read(&mut buffer)? {
                0 => return Ok(data),
                count => data.extend_from_slice(&buffer[..count]),
            }
        }
    }

    #[test]
    fn what_is_packed_is_unpacked() {
        let mut numbers = Numbers::new(31);
        for size in [0, 1, 32_767, 32_768, 32_769, 200_000] {
            let data = numbers.data(size);
            assert!(unpacked(&packed(&data)).unwrap() == data, "{size}");
        }
        let mut bytes = &packed(b"x")[..];
        let reader = Reader::open(&mut bytes, 1).unwrap();
        assert_eq!((reader.name(), reader.modified(Zone::UTC)), (None, None));
    }

    /// Ten thousand of them behind each other, most of them empty: what is
    /// fetched for one is there for the next.
    #[test]
    fn many_behind_each_other_are_one_file() {
        let mut all = Vec::new();
        let mut expected = Vec::new();
        for number in 0..10_000 {
            let data = if number % 100 == 0 { format!("{number}\n") } else { String::new() };
            all.extend(packed(data.as_bytes()));
            expected.extend(data.into_bytes());
        }
        assert!(unpacked(&all).unwrap() == expected);
    }

    /// Three bytes that are to be copied from one byte in front of the first. If
    /// what was unpacked before were still there, an archive could be made whose
    /// files depend on what else is in it.
    #[test]
    fn nothing_is_left_of_what_was_unpacked_before() {
        let mut all = packed(&[b's'; 40_000]);
        all.extend([SIGNATURE[0], SIGNATURE[1], DEFLATE, 0, 0, 0, 0, 0, 0, 0, 0x03, 0x02, 0x00]);
        let mut crc = Crc32::new();
        crc.add(b"sss");
        all.extend(crc.value().to_le_bytes());
        all.extend(3u32.to_le_bytes());
        assert!(matches!(unpacked(&all), Err(ArchiveError::Checksum | ArchiveError::Damaged(_))));
    }

    #[test]
    fn all_that_can_stand_in_front() {
        let plain = packed(b"hello");
        let with = |flags: u8, front: &[u8]| {
            let mut all = plain.clone();
            all[3] = flags;
            all.splice(HEAD_BYTES..HEAD_BYTES, front.iter().copied());
            all
        };
        let long = [vec![b'n'; 4000], vec![0]].concat();
        for (flags, front) in [
            (0, &b""[..]),
            (1, b""),
            (EXTRA, b"\x03\0abc"),
            (NAME, b"x\0"),
            (NAME, &long),
            (COMMENT, b"\0"),
            (CHECKSUM, b"??"),
            (EXTRA | NAME | COMMENT | CHECKSUM, b"\0\0name\0about\0??"),
        ] {
            assert_eq!(unpacked(&with(flags, front)).unwrap(), b"hello", "{flags}");
        }
        assert!(matches!(unpacked(&with(0x20, b"")), Err(ArchiveError::NotSupported(_))));
        assert!(matches!(unpacked(&with(NAME, &[b'n'; 5000])), Err(ArchiveError::Damaged(_))));
        // A field that is longer than the file.
        assert_eq!(unpacked(&with(EXTRA, b"\xFF\xFF")), Err(ArchiveError::ENDS));
    }

    #[test]
    fn what_stands_behind_it_has_to_be_right() {
        let one = packed(b"hello");
        assert_eq!(unpacked(&[&one[..], &[0; 2000]].concat()).unwrap(), b"hello");
        assert_eq!(unpacked(&[&one[..], &[0; 2000], b"x"].concat()).unwrap_err().to_string(), "it is damaged (what stands behind it does not belong there)");
        for at in [one.len() - 1, one.len() - 8] {
            let mut wrong = one.clone();
            wrong[at] ^= 1;
            assert_eq!(unpacked(&wrong), Err(ArchiveError::Checksum));
        }
        assert_eq!(unpacked(&one[..one.len() - 1]), Err(ArchiveError::ENDS));
    }
}
