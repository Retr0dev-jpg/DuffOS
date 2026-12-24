//! What a machine has told its disk to write, in that order, and when it told it to
//! empty its cache (`option record-writes`). QEMU writes that down itself, with its
//! driver "blklogwrites", which sits between the disk of the machine and its file.
//!
//! The file is the one that Linux knows from its "log-writes" target. It counts in
//! sectors of its own, of 512 bytes here, and all numbers are little-endian:
//!
//! | Where | What |
//! |---|---|
//! | sector 0 | the mark (`u64`), the version, which is 1 (`u64`), how many entries there are (`u64`), bytes in a sector (`u32`) |
//! | then, for each entry | a sector with: the first sector of the disk (`u64`), how many (`u64`), what it was (`u64`, the flags below), how many bytes of data follow that no disk has (`u64`) |
//! | | and what was written, for a write |
//!
//! QEMU says how many entries there are now and then only. If it is stopped before
//! it could, there are more than the first sector says: they are read until there is
//! one that is none.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use duffos_fs::block::SECTOR_SIZE;

use crate::Result;

/// The mark at the start of the file: "jsfwshr" with the highest byte
/// first.
const MARK: u64 = 0x006a_7366_7773_6872;
const VERSION: u64 = 1;

/// The cache of the disk was emptied before anything else happened.
const FLUSH: u64 = 1;
/// The write was not to stay in the cache.
const NOT_CACHED: u64 = 2;
/// The sectors have nothing in them any more that anybody wants.
const DISCARD: u64 = 4;

/// One thing that the disk was told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// To write from the sector `lba` on what [`Recording::data`] has there.
    Write { lba: u64, data: Range<usize> },
    /// To empty its cache.
    Flush,
}

/// All that the disk was told while a machine ran.
#[derive(Default)]
pub struct Recording {
    bytes: Vec<u8>,
    pub events: Vec<Event>,
}

/// The file of the recording that belongs to the disk in the file `disk`.
pub fn file_of(disk: &Path) -> PathBuf {
    let mut name = disk.as_os_str().to_owned();
    name.push(".writes");
    name.into()
}

impl Recording {
    /// Reads the recording of the disk in the file `disk`.
    pub fn read(disk: &Path) -> Result<Self> {
        let file = file_of(disk);
        let bytes = fs::read(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        Self::parse(bytes).map_err(|e| format!("{}: {e}", file.display()).into())
    }

    fn parse(bytes: Vec<u8>) -> Result<Self> {
        let number = |at: usize| bytes.get(at..at + 8).map(|bytes| u64::from_le_bytes(bytes.try_into().expect("eight")));
        if (number(0), number(8)) != (Some(MARK), Some(VERSION)) {
            return Err("this is no recording of what a disk was told to write".into());
        }
        let sector_bytes = number(24).unwrap_or(0) as u32;
        if sector_bytes as usize != SECTOR_SIZE {
            return Err(format!("it counts in sectors of {sector_bytes} bytes").into());
        }
        let known = number(16).unwrap_or(0);
        let mut events = Vec::new();
        let mut at = SECTOR_SIZE;
        while let (Some(lba), Some(sectors), Some(flags)) = (number(at), number(at + 8), number(at + 16)) {
            at += SECTOR_SIZE;
            let bytes_there = (sectors as usize).saturating_mul(SECTOR_SIZE);
            let data = at..at.saturating_add(bytes_there);
            match flags {
                FLUSH if sectors == 0 => events.push(Event::Flush),
                0 if sectors > 0 && data.end <= bytes.len() => {
                    at = data.end;
                    events.push(Event::Write { lba, data });
                }
                // Behind the last entry there is nothing, or a part of one that QEMU was
                // writing when it was stopped.
                _ if events.len() as u64 >= known => break,
                NOT_CACHED | DISCARD => {
                    return Err(format!("entry {} is of a kind that DuffOS does not use ({flags})", events.len()).into());
                }
                _ => return Err(format!("entry {} makes no sense", events.len()).into()),
            }
        }
        if (events.len() as u64) < known {
            return Err(format!("it ends after {} of its {known} entries", events.len()).into());
        }
        Ok(Self { bytes, events })
    }

    /// The bytes of a write.
    pub fn data(&self, place: &Range<usize>) -> &[u8] {
        &self.bytes[place.clone()]
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk};

    use super::*;

    impl Recording {
        fn write(&mut self, lba: u64, data: &[u8]) {
            let start = self.bytes.len();
            self.bytes.extend_from_slice(data);
            self.events.push(Event::Write { lba, data: start..self.bytes.len() });
        }

        /// The same without the event with this number.
        pub fn without(&self, number: usize) -> Self {
            let mut events = self.events.clone();
            events.remove(number);
            Self { bytes: self.bytes.clone(), events }
        }
    }

    /// A disk that writes down what it is told.
    #[derive(Clone)]
    pub struct Recorded {
        disk: Rc<RefCell<(MemoryDisk, Recording)>>,
    }

    impl Recorded {
        pub fn new(volume: Vec<u8>) -> Self {
            Self { disk: Rc::new(RefCell::new((MemoryDisk::from_vec(volume), Recording::default()))) }
        }

        /// What it was told so far.
        pub fn take(&self) -> Recording {
            std::mem::take(&mut self.disk.borrow_mut().1)
        }
    }

    impl BlockDevice for Recorded {
        fn sector_count(&self) -> u64 {
            self.disk.borrow().0.sector_count()
        }

        fn read(&mut self, lba: u64, buffer: &mut [u8]) -> std::result::Result<(), BlockError> {
            self.disk.borrow_mut().0.read(lba, buffer)
        }

        fn write(&mut self, lba: u64, data: &[u8]) -> std::result::Result<(), BlockError> {
            let (disk, recording) = &mut *self.disk.borrow_mut();
            recording.write(lba, data);
            disk.write(lba, data)
        }

        fn flush(&mut self) -> std::result::Result<(), BlockError> {
            self.disk.borrow_mut().1.events.push(Event::Flush);
            Ok(())
        }
    }

    /// A file as QEMU makes it, with `known` entries by its first sector.
    fn file(known: u64, entries: &[(u64, u64, &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let sector = |numbers: &[u64]| {
            let mut sector = vec![0; SECTOR_SIZE];
            for (place, number) in sector.chunks_mut(8).zip(numbers) {
                place.copy_from_slice(&number.to_le_bytes());
            }
            sector
        };
        bytes.extend(sector(&[MARK, VERSION, known, SECTOR_SIZE as u64]));
        for (lba, flags, data) in entries {
            bytes.extend(sector(&[*lba, (data.len() / SECTOR_SIZE) as u64, *flags, 0]));
            bytes.extend_from_slice(data);
        }
        bytes
    }

    #[test]
    fn what_qemu_wrote_down_is_read() {
        let (one, two) = ([1; SECTOR_SIZE], [2; 3 * SECTOR_SIZE]);
        let bytes = file(1, &[(7, 0, &one), (0, FLUSH, &[]), (100, 0, &two)]);
        let whole = Recording::parse(bytes.clone()).unwrap();
        // More than the first sector says.
        let seen: Vec<Option<(u64, &[u8])>> = whole
            .events
            .iter()
            .map(|event| match event {
                Event::Write { lba, data } => Some((*lba, whole.data(data))),
                Event::Flush => None,
            })
            .collect();
        assert_eq!(seen, [Some((7, &one[..])), None, Some((100, &two[..]))]);

        // The end of the last one is missing, or there are only zeros behind it.
        let cut = Recording::parse(bytes[..bytes.len() - 1].to_vec()).unwrap();
        assert_eq!(cut.events, whole.events[..2]);
        let mut longer = bytes.clone();
        longer.resize(bytes.len() + 5 * SECTOR_SIZE, 0);
        assert_eq!(Recording::parse(longer).unwrap().events, whole.events);

        for (wrong, why) in [
            (vec![0; 4096], "this is no recording of what a disk was told to write"),
            (file(3, &[(7, 0, &one)]), "it ends after 1 of its 3 entries"),
            (file(2, &[(7, 0, &one), (7, DISCARD, &one)]), "entry 1 is of a kind that DuffOS does not use (4)"),
            (file(2, &[(7, 0, &one), (7, 99, &one)]), "entry 1 makes no sense"),
        ] {
            assert_eq!(Recording::parse(wrong).err().unwrap().to_string(), why);
        }
    }
}
