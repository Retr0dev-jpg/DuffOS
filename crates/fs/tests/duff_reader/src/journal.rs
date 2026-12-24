//! The journal: what of the log counts (sections 7.1 to 7.3 of the document).

use std::collections::BTreeSet;
use std::fmt;

use crate::BLOCK;
use crate::blocks::Images;
use crate::findings::{Notes, Place};
use crate::source::Source;
use crate::sum::{Crc, Id, crc, i64_at, is_whole, u32_at, u64_at};
use crate::superblock::Superblock;

/// Something on the volume was found to be damaged.
pub const NEEDS_CHECK: u32 = 1;
/// A repair was begun and not finished.
pub const REPAIR_BEGUN: u32 = 2;

/// One of the two journal headers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    Whole {
        epoch: u64,
        flags: u32,
        /// When the volume was checked last, 0 if never.
        checked: i64,
    },
    Damaged,
    Unreadable,
}

/// A record that counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Where its head begins.
    pub block: u32,
    /// How many blocks it has, with its images.
    pub blocks: u32,
    pub sequence: u32,
    /// The homes of its images.
    pub homes: Vec<u32>,
    /// First byte on the volume and length of each run of contents.
    pub pieces: Vec<(u64, u32)>,
}

/// Why the walk through the log went no further.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// The log has no room for another record.
    Full,
    /// There is no head that fits.
    NoHead,
    /// There is a head that fits, but this image has not arrived.
    Image { home: u32 },
    /// The same for contents that begin at this byte.
    Piece { byte: u64 },
    /// This block of the log cannot be read, or contents from this block on.
    Unreadable { block: u32 },
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full => write!(f, "the log is full"),
            Self::NoHead => write!(f, "no record follows"),
            Self::Image { home } => write!(f, "the next record lacks its image of block {home}"),
            Self::Piece { byte } => write!(f, "the next record lacks the contents at byte {byte}"),
            Self::Unreadable { block } => write!(f, "block {block} cannot be read"),
        }
    }
}

/// What the journal says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    /// The blocks 1 and 2.
    pub headers: [Header; 2],
    pub epoch: u64,
    /// The flags of the header that counts. With no whole header nothing is
    /// known, which is the same as [`NEEDS_CHECK`].
    pub flags: u32,
    pub checked: i64,
    /// The records that count, in their order.
    pub records: Vec<Record>,
    pub end: End,
    /// Whether the first block of the log is there to be read and has the mark
    /// of a record. Without it the log is empty.
    pub marked: bool,
}

/// The head of a record that fits: its bytes and what is in it.
struct Head {
    bytes: Vec<u8>,
    record: Record,
    images: Vec<(u32, u32)>,
    pieces: Vec<(u64, u32, u32)>,
}

impl Journal {
    /// Reads the journal and returns it with the images that count.
    pub fn read(source: &mut dyn Source, superblock: &Superblock, notes: &mut Notes) -> (Self, Images) {
        let mut log = Log { source, superblock };
        let headers = [log.header(1, notes), log.header(2, notes)];
        for (block, header) in [1, 2].into_iter().zip(headers) {
            if let Header::Whole { epoch, .. } = header
                && 1 + epoch % 2 != u64::from(block)
            {
                notes.fault("7.1", Place::Block(block), format!("has the journal header of epoch {epoch}, whose place is the other one"));
            }
        }

        // The header that counts, and the epoch.
        let whole = headers.iter().filter_map(|header| match *header {
            Header::Whole { epoch, flags, checked } => Some((epoch, flags, checked)),
            _ => None,
        });
        let count = whole.clone().count();
        let (mut epoch, flags, checked) = match whole.max_by_key(|(epoch, ..)| *epoch) {
            Some(header) => header,
            None => {
                notes.fault("8, 1", Place::Journal, "neither of its headers is whole");
                (0, NEEDS_CHECK, 0)
            }
        };
        if count < 2 {
            epoch = epoch.max(log.highest_epoch());
        }
        if flags & NEEDS_CHECK != 0 && count > 0 {
            notes.fault("7.1", Place::Journal, "says that the volume needs a check");
        }
        if flags & REPAIR_BEGUN != 0 {
            notes.fault("7.1", Place::Journal, "says that a repair was begun and not finished");
        }

        let marked = log.read(superblock.log).is_ok_and(|bytes| has_mark(&bytes));
        let mut images = Images::new();
        let (records, end) = log.walk(epoch, &mut images, notes);
        (Self { headers, epoch, flags, checked, records, end, marked }, images)
    }
}

/// The blocks of the journal as they are on the disk.
struct Log<'a> {
    source: &'a mut dyn Source,
    superblock: &'a Superblock,
}

impl Log<'_> {
    fn id(&self) -> &Id {
        &self.superblock.id
    }

    fn end(&self) -> u32 {
        self.superblock.log + self.superblock.log_blocks
    }

    fn read(&mut self, block: u32) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0; BLOCK];
        self.source.read_at(u64::from(block) * BLOCK as u64, &mut bytes)?;
        Ok(bytes)
    }

    fn header(&mut self, block: u32, notes: &mut Notes) -> Header {
        let Ok(bytes) = self.read(block) else { return Header::Unreadable };
        if bytes[4..8] != *b"DJHD" || !is_whole(self.id(), block, &bytes) {
            return Header::Damaged;
        }
        let here = Place::Block(block);
        let flags = u32_at(&bytes, 16);
        if flags & !(NEEDS_CHECK | REPAIR_BEGUN) != 0 {
            notes.remark("7.1", here, format!("has unknown flags in its journal header ({flags:#x})"));
        }
        notes.zeros(here, "what is unused in the journal header", &bytes[20..24]);
        notes.zeros(here, "what is behind the journal header", &bytes[32..]);
        Header::Whole { epoch: u64_at(&bytes, 8), flags, checked: i64_at(&bytes, 24) }
    }

    /// The whole head of a record that begins in `block`, if there is one: the
    /// mark and the sum are right, and the lengths agree and stay in the log.
    fn head(&mut self, block: u32) -> Result<Option<Vec<u8>>, u32> {
        let mut bytes = self.read(block).map_err(|_| block)?;
        if !has_mark(&bytes) {
            return Ok(None);
        }
        let head_bytes = u64::from(u32_at(&bytes, 20));
        let images = u64::from(u32_at(&bytes, 24));
        let pieces = u64::from(u32_at(&bytes, 28));
        if head_bytes != 64 + 8 * images + 16 * pieces {
            return Ok(None);
        }
        let head_blocks = head_bytes.div_ceil(BLOCK as u64);
        if u64::from(block) + head_blocks + images > u64::from(self.end()) {
            return Ok(None);
        }
        for next in block + 1..block + head_blocks as u32 {
            bytes.extend(self.read(next).map_err(|_| next)?);
        }
        Ok(is_whole(self.id(), block, &bytes).then_some(bytes))
    }

    /// The highest epoch of all heads with a right sum, wherever in the log
    /// they are.
    fn highest_epoch(&mut self) -> u64 {
        (self.superblock.log..self.end())
            .filter_map(|block| self.head(block).ok().flatten())
            .map(|head| u64_at(&head, 8))
            .max()
            .unwrap_or(0)
    }

    /// The head of the record that must follow, if it fits.
    fn fitting(&mut self, block: u32, epoch: u64, sequence: u32) -> Result<Option<Head>, u32> {
        let Some(bytes) = self.head(block)? else { return Ok(None) };
        if u64_at(&bytes, 8) != epoch || u32_at(&bytes, 16) != sequence {
            return Ok(None);
        }
        let behind_images = 64 + 8 * u32_at(&bytes, 24) as usize;
        let images: Vec<(u32, u32)> =
            bytes[64..behind_images].as_chunks::<8>().0.iter().map(|image| (u32_at(image, 0), u32_at(image, 4))).collect();
        let pieces: Vec<(u64, u32, u32)> = bytes[behind_images..u32_at(&bytes, 20) as usize]
            .as_chunks::<16>()
            .0
            .iter()
            .map(|piece| (u64_at(piece, 0), u32_at(piece, 8), u32_at(piece, 12)))
            .collect();

        // Images belong to anything behind the log but the second superblock,
        // and no two of them to the same block. Contents are in the data part.
        let volume = self.superblock;
        let homes: Vec<u32> = images.iter().map(|(home, _)| *home).collect();
        let homes_are_right = homes.iter().all(|home| (volume.block_map..volume.blocks - 1).contains(home))
            && homes.iter().collect::<BTreeSet<_>>().len() == homes.len();
        let data = u64::from(volume.data) * BLOCK as u64..=u64::from(volume.blocks - 1) * BLOCK as u64;
        let pieces_are_right = pieces.iter().all(|(byte, length, _)| {
            data.contains(byte) && byte.checked_add(u64::from(*length)).is_some_and(|end| data.contains(&end))
        });
        if !homes_are_right || !pieces_are_right {
            return Ok(None);
        }
        let record = Record {
            block,
            blocks: bytes.len().div_ceil(BLOCK) as u32 + images.len() as u32,
            sequence,
            homes,
            pieces: pieces.iter().map(|(byte, length, _)| (*byte, *length)).collect(),
        };
        Ok(Some(Head { bytes, record, images, pieces }))
    }

    /// Goes from record to record as long as they count, and puts their images
    /// over those that were there before.
    fn walk(&mut self, epoch: u64, images: &mut Images, notes: &mut Notes) -> (Vec<Record>, End) {
        let mut records = Vec::new();
        let mut block = self.superblock.log;
        loop {
            if block == self.end() {
                return (records, End::Full);
            }
            let head = match self.fitting(block, epoch, records.len() as u32) {
                Ok(Some(head)) => head,
                Ok(None) => return (records, End::NoHead),
                Err(block) => return (records, End::Unreadable { block }),
            };
            match self.images_of(&head) {
                Ok(new) => images.extend(new),
                Err(end) => return (records, end),
            }
            let here = Place::Block(block);
            notes.zeros(here, "what is unused in the head of the record", &head.bytes[32..64]);
            let used = 64 + 8 * head.images.len() + 16 * head.pieces.len();
            notes.zeros(here, "what is behind the head of the record", &head.bytes[used..]);
            block += head.record.blocks;
            records.push(head.record);
        }
    }

    /// The images of a record that fits, if all of them and all contents have
    /// arrived.
    fn images_of(&mut self, head: &Head) -> Result<Images, End> {
        let mut images = Images::new();
        let first = head.record.block + head.record.blocks - head.images.len() as u32;
        for (block, (home, expected)) in (first..).zip(&head.images) {
            let bytes = self.read(block).map_err(|_| End::Unreadable { block })?;
            if crc(&bytes) != *expected {
                return Err(End::Image { home: *home });
            }
            images.insert(*home, bytes);
        }
        for &(byte, length, expected) in &head.pieces {
            if self.crc_of(byte, length)? != expected {
                return Err(End::Piece { byte });
            }
        }
        Ok(images)
    }

    fn crc_of(&mut self, byte: u64, length: u32) -> Result<u32, End> {
        let mut crc = Crc::over(&[]);
        let mut buffer = vec![0; (length as usize).min(1 << 20)];
        let mut done = 0;
        while done < length {
            let now = (length - done).min(1 << 20);
            let bytes = &mut buffer[..now as usize];
            let at = byte + u64::from(done);
            self.source
                .read_at(at, bytes)
                .map_err(|_| End::Unreadable { block: (at / BLOCK as u64) as u32 })?;
            crc = crc.and(bytes);
            done += now;
        }
        Ok(crc.finish())
    }
}

fn has_mark(bytes: &[u8]) -> bool {
    bytes[4..8] == *b"DJRC"
}
