//! Disks for the tests: of any size without taking the memory for it, disks that
//! write down what they are told, and what a power cut can leave of one.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};

const PAGE: usize = 4096;
const SECTORS_PER_PAGE: u64 = (PAGE / SECTOR_SIZE) as u64;
type Page = [u8; PAGE];

/// What is on a disk. Only what is not zero takes memory, and a copy shares it.
#[derive(Clone)]
pub struct Contents {
    pub sectors: u64,
    pub sector_bytes: u32,
    pages: HashMap<u64, Rc<Page>>,
}

impl Contents {
    pub fn new(sectors: u64, sector_bytes: u32) -> Self {
        Self { sectors, sector_bytes, pages: HashMap::new() }
    }

    pub fn sector(&self, lba: u64) -> [u8; SECTOR_SIZE] {
        match self.pages.get(&(lba / SECTORS_PER_PAGE)) {
            Some(page) => page[(lba % SECTORS_PER_PAGE) as usize * SECTOR_SIZE..][..SECTOR_SIZE].try_into().unwrap(),
            None => [0; SECTOR_SIZE],
        }
    }

    pub fn put_sector(&mut self, lba: u64, sector: &[u8]) {
        let (page, at) = (lba / SECTORS_PER_PAGE, (lba % SECTORS_PER_PAGE) as usize * SECTOR_SIZE);
        if !self.pages.contains_key(&page) && sector.iter().all(|&byte| byte == 0) {
            return;
        }
        let page = Rc::make_mut(self.pages.entry(page).or_insert_with(|| Rc::new([0; PAGE])));
        page[at..at + SECTOR_SIZE].copy_from_slice(sector);
    }

    /// The numbers of the sectors in which two disks differ, within a part of
    /// them, up to a few.
    pub fn differences(&self, other: &Self, first: u64, sectors: u64) -> Vec<u64> {
        self.all_differences(other, first, sectors).into_iter().take(8).collect()
    }

    /// The same with all of them.
    pub fn all_differences(&self, other: &Self, first: u64, sectors: u64) -> Vec<u64> {
        let mut pages: Vec<u64> = self.pages.keys().chain(other.pages.keys()).copied().collect();
        pages.sort_unstable();
        pages.dedup();
        let same = |page: &u64| match (self.pages.get(page), other.pages.get(page)) {
            (Some(one), Some(other)) => Rc::ptr_eq(one, other) || one == other,
            _ => false,
        };
        pages
            .iter()
            .filter(|page| !same(page))
            .flat_map(|page| page * SECTORS_PER_PAGE..(page + 1) * SECTORS_PER_PAGE)
            .filter(|lba| (first..first + sectors).contains(lba) && self.sector(*lba) != other.sector(*lba))
            .collect()
    }

    /// A disk with sectors of 512 bytes from a file.
    pub fn load(path: &std::path::Path) -> io::Result<Self> {
        let mut file = std::fs::File::open(path)?;
        let mut contents = Self::new(file.metadata()?.len() / SECTOR_SIZE as u64, 512);
        let mut piece = vec![0; 1 << 20];
        for first in (0..contents.sectors).step_by(piece.len() / SECTOR_SIZE) {
            let sectors = (contents.sectors - first).min((piece.len() / SECTOR_SIZE) as u64) as usize;
            file.read_exact(&mut piece[..sectors * SECTOR_SIZE])?;
            contents.write(first, &piece[..sectors * SECTOR_SIZE]).unwrap();
        }
        Ok(contents)
    }

    /// Everything on it, for a tool outside of the tests.
    pub fn save(&self, path: &std::path::Path) -> io::Result<()> {
        let mut file = std::fs::File::create(path)?;
        file.set_len(self.sectors * SECTOR_SIZE as u64)?;
        for (page, contents) in &self.pages {
            file.seek(SeekFrom::Start(page * PAGE as u64))?;
            file.write_all(&contents[..])?;
        }
        Ok(())
    }
}

impl BlockDevice for Contents {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn native_sector_bytes(&self) -> u32 {
        self.sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, buffer.len())?;
        // Page by page: this is where the tests spend their time.
        let (mut lba, mut rest) = (lba, buffer);
        while !rest.is_empty() {
            let at = (lba % SECTORS_PER_PAGE) as usize * SECTOR_SIZE;
            let (piece, behind) = rest.split_at_mut((PAGE - at).min(rest.len()));
            match self.pages.get(&(lba / SECTORS_PER_PAGE)) {
                Some(page) => piece.copy_from_slice(&page[at..at + piece.len()]),
                None => piece.fill(0),
            }
            lba += (piece.len() / SECTOR_SIZE) as u64;
            rest = behind;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, data.len())?;
        for (at, sector) in (lba..).zip(data.as_chunks::<SECTOR_SIZE>().0) {
            self.put_sector(at, sector);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// Something a disk was told.
#[derive(Clone)]
pub enum Event {
    Write { lba: u64, data: Rc<[u8]> },
    Flush,
}

/// Which requests a disk fails.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Fails {
    #[default]
    Never,
    /// The write with this number, counted from zero. Half of it is carried
    /// out.
    Once(usize),
    /// That one and everything after it.
    FromThen(usize),
    /// The disk is taken out.
    Removed(usize),
    /// The flush with this number.
    Flush(usize),
}

/// A disk that does what it is told and writes it down.
pub struct Recorder {
    pub contents: Contents,
    pub events: Vec<Event>,
    pub fails: Fails,
    /// Sectors that cannot be read until something is written there, as those of a
    /// medium that wears out: the disk takes another place for them then.
    pub worn: Vec<u64>,
    writes: usize,
    flushes: usize,
}

impl Recorder {
    pub fn new(contents: Contents) -> Self {
        Self::failing(contents, Fails::Never)
    }

    pub fn failing(contents: Contents, fails: Fails) -> Self {
        Self { contents, events: Vec::new(), fails, worn: Vec::new(), writes: 0, flushes: 0 }
    }

    pub fn writes(&self) -> usize {
        self.writes
    }

    pub fn flushes(&self) -> usize {
        self.flushes
    }

    /// What it answers when the write with number `write` is the next.
    fn answer(&self, write: usize) -> Result<(), BlockError> {
        match self.fails {
            Fails::Once(failed) if write == failed => Err(BlockError::DeviceError),
            Fails::FromThen(first) if write >= first => Err(BlockError::Timeout),
            Fails::Removed(first) if write >= first => Err(BlockError::Removed),
            _ => Ok(()),
        }
    }
}

impl BlockDevice for Recorder {
    fn sector_count(&self) -> u64 {
        self.contents.sectors
    }

    fn native_sector_bytes(&self) -> u32 {
        self.contents.sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        // A disk that has failed for good does not answer reads either. The
        // number is the one of the last write.
        if !matches!(self.fails, Fails::Once(_)) && self.writes > 0 {
            self.answer(self.writes - 1)?;
        }
        let asked = lba..lba + (buffer.len() / SECTOR_SIZE) as u64;
        if self.worn.iter().any(|sector| asked.contains(sector)) {
            return Err(BlockError::DeviceError);
        }
        self.contents.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.contents.sectors, lba, data.len())?;
        assert!(
            data.len().is_multiple_of(self.contents.sector_bytes as usize)
                && (lba * SECTOR_SIZE as u64).is_multiple_of(self.contents.sector_bytes as u64),
            "the installation writes whole sectors of the disk"
        );
        let answer = self.answer(self.writes);
        self.writes += 1;
        if answer.is_err() {
            if let Fails::Once(_) = self.fails {
                let half = (data.len() / 2).next_multiple_of(SECTOR_SIZE).min(data.len());
                self.contents.write(lba, &data[..half])?;
            }
            return answer;
        }
        let written = lba..lba + (data.len() / SECTOR_SIZE) as u64;
        self.worn.retain(|sector| !written.contains(sector));
        self.events.push(Event::Write { lba, data: data.into() });
        self.contents.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        if self.writes > 0 && !matches!(self.fails, Fails::Once(_)) {
            self.answer(self.writes - 1)?;
        }
        self.flushes += 1;
        if self.fails == Fails::Flush(self.flushes - 1) {
            return Err(BlockError::DeviceError);
        }
        self.events.push(Event::Flush);
        Ok(())
    }
}

/// A small generator of numbers that are the same in every run.
pub struct Rng(pub u64);

impl Rng {
    pub fn new(number: u64) -> Self {
        Self((number ^ 0x9E37_79B9_7F4A_7C15).wrapping_mul(0xBF58_476D_1CE4_E5B9) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() >> 24) as u8).collect()
    }
}

/// What a power cut took of what the disk was told since the last flush.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lost {
    Nothing,
    Everything,
    /// The last write and nothing else.
    Last,
    /// The one with this number, although the later ones are there.
    One(usize),
    /// Some sectors, by this throw of the dice.
    Some(u64),
}

/// What is on the medium when the power goes after each event. `see` gets the
/// number of events, what was lost, and the disk.
pub fn each_cut(before: &Contents, events: &[Event], ways: &[Lost], mut see: impl FnMut(usize, Lost, Contents)) {
    // Everything up to the last flush is on the medium.
    let mut safe = before.clone();
    let mut since: Vec<(u64, Rc<[u8]>)> = Vec::new();
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Flush => {
                for (lba, data) in since.drain(..) {
                    safe.write(lba, &data).unwrap();
                }
            }
            Event::Write { lba, data } => since.push((*lba, data.clone())),
        }
        for &lost in ways {
            // The last one has a name of its own.
            let is_there = match lost {
                Lost::Everything => true,
                Lost::One(number) => number + 1 < since.len(),
                _ => !since.is_empty(),
            };
            if !is_there {
                continue;
            }
            let mut medium = safe.clone();
            let mut dice = match lost {
                Lost::Some(seed) => Rng::new(seed ^ (index as u64) << 16),
                _ => Rng::new(0),
            };
            for (number, (lba, data)) in since.iter().enumerate() {
                let is_lost = match lost {
                    Lost::Nothing | Lost::Some(_) => false,
                    Lost::Everything => true,
                    Lost::Last => number + 1 == since.len(),
                    Lost::One(lost) => number == lost,
                };
                if is_lost {
                    continue;
                }
                // A disk writes a sector of its own as a whole or not at all.
                let own = medium.sector_bytes as usize;
                for (sector, data) in data.chunks(own).enumerate() {
                    if !matches!(lost, Lost::Some(_)) || dice.next() & 0x100 != 0 {
                        medium.write(lba + (sector * own / SECTOR_SIZE) as u64, data).unwrap();
                    }
                }
            }
            see(index + 1, lost, medium);
        }
    }
}

/// A part of a disk as a file, for the independent FAT driver.
pub struct Slice {
    disk: Rc<RefCell<Contents>>,
    first: u64,
    bytes: u64,
    at: u64,
}

impl Slice {
    pub fn new(disk: Rc<RefCell<Contents>>, first: u64, sectors: u64) -> Self {
        Self { disk, first, bytes: sectors * SECTOR_SIZE as u64, at: 0 }
    }

    /// The sector the next byte is in, its place there, and how many bytes of
    /// `wanted` there are in it.
    fn here(&self, wanted: usize) -> (u64, usize, usize) {
        let within = (self.at % SECTOR_SIZE as u64) as usize;
        let left = (self.bytes - self.at).min((SECTOR_SIZE - within) as u64) as usize;
        (self.first + self.at / SECTOR_SIZE as u64, within, left.min(wanted))
    }
}

impl Read for Slice {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let (lba, within, len) = self.here(buffer.len());
        buffer[..len].copy_from_slice(&self.disk.borrow().sector(lba)[within..within + len]);
        self.at += len as u64;
        Ok(len)
    }
}

impl Write for Slice {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let (lba, within, len) = self.here(data.len());
        let mut sector = self.disk.borrow().sector(lba);
        sector[within..within + len].copy_from_slice(&data[..len]);
        self.disk.borrow_mut().put_sector(lba, &sector);
        self.at += len as u64;
        Ok(len)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Slice {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => at as i64,
            SeekFrom::End(by) => self.bytes as i64 + by,
            SeekFrom::Current(by) => self.at as i64 + by,
        };
        self.at = u64::try_from(at).map_err(|_| io::ErrorKind::InvalidInput)?.min(self.bytes);
        Ok(self.at)
    }
}
