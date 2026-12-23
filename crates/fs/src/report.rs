//! A file for the report of a panic: written without the file system, by a
//! kernel that has stopped, and read by the next start.
//!
//! After a panic nothing of the system can be relied on any more. The file
//! system may be in the middle of a change, its lock may be held for ever, and
//! there may be no memory to be had. So the file is made beforehand, in one piece
//! ([`make`]), and the kernel notes where it lies ([`Place`]). A panic writes to
//! those sectors directly ([`Writer`]). No folder, no table and no length of the
//! volume changes by it.
//!
//! # The mark
//!
//! A kernel whose memory is damaged could take any sector for one of the file,
//! and somebody may have removed the file since and given its room to another
//! one. So every sector of the file says itself that it is one: it begins with a
//! mark, a key that was drawn when the file was made, and its own number. The
//! writer reads all of them before it writes the first, and does nothing if a
//! single one is not what it was noted to be. The same reading shows that the disk
//! and its driver still work.
//!
//! Every sector has a checksum as well, and the first one is written last, after
//! the disk has emptied its cache. So a report is there as a whole or not at
//! all; if a sector of it is lost later on, or cannot be read any more, the text up
//! to it is still good.
//!
//! # The next start
//!
//! [`look`] finds the report, [`keep`] makes a file of it that people can read,
//! and [`make`] gets the place ready again. The power may go at any moment of
//! that, and the start after it goes on.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::crc::Crc32;
use crate::{FileSystem, FsError, WriteMode};

/// Sectors of the file.
pub const SECTORS: usize = 128;
/// Its size.
pub const BYTES: usize = SECTORS * SECTOR_SIZE;
/// Bytes of text in a sector.
const TEXT_BYTES: usize = SECTOR_SIZE - Head::BYTES;
/// The longest text a report can have.
pub const MAX_TEXT: usize = SECTORS * TEXT_BYTES;

/// Sectors that are read or written at once: as many as the largest sector of a
/// disk has, so that a disk never has to write a part of one.
const PIECE_SECTORS: usize = 8;
const PIECE_BYTES: usize = PIECE_SECTORS * SECTOR_SIZE;
const PIECES: usize = SECTORS / PIECE_SECTORS;

/// Tells the file from every other one on the disk. A number nobody else has.
pub type Key = [u8; 16];

/// The beginning of a sector: the mark (8 bytes), the key (16), the number of the
/// sector in the file (2), how many bytes of text it has (2), and the checksum of
/// all the rest of it (4). Numbers have their lowest byte first. The first sector
/// says how long the whole text is instead: it is written when that is known.
struct Head;

impl Head {
    const MARK: [u8; 8] = *b"DuffRep1";
    const BYTES: usize = 32;

    /// The checksum of a sector, without the place where it stands.
    fn sum(sector: &[u8; SECTOR_SIZE]) -> u32 {
        let mut sum = Crc32::new();
        sum.add(&sector[..28]);
        sum.add(&sector[Self::BYTES..]);
        sum.value()
    }

    /// What the sector with the number `number` says about its text, if the whole
    /// text has `length` bytes.
    fn text(number: usize, length: usize) -> usize {
        if number == 0 { length } else { text_in(number, length) }
    }

    /// Makes `sector`, which has its text already, the one with the number
    /// `number` of a report with a text of `length` bytes.
    fn put(sector: &mut [u8; SECTOR_SIZE], key: &Key, number: usize, length: usize) {
        let text = Self::text(number, length);
        sector[..8].copy_from_slice(&Self::MARK);
        sector[8..24].copy_from_slice(key);
        sector[24..26].copy_from_slice(&(number as u16).to_le_bytes());
        sector[26..28].copy_from_slice(&(text as u16).to_le_bytes());
        let sum = Self::sum(sector);
        sector[28..32].copy_from_slice(&sum.to_le_bytes());
    }

    /// The key of the file, and what the sector says about its text, if it is the
    /// one with the number `number` of a file for reports.
    fn read(sector: &[u8; SECTOR_SIZE], number: usize) -> Option<(Key, usize)> {
        let half = |at: usize| u16::from_le_bytes([sector[at], sector[at + 1]]) as usize;
        let sum = u32::from_le_bytes([sector[28], sector[29], sector[30], sector[31]]);
        if sector[..8] != Self::MARK || half(24) != number || half(26) > MAX_TEXT || sum != Self::sum(sector) {
            return None;
        }
        let mut key = Key::default();
        key.copy_from_slice(&sector[8..24]);
        Some((key, half(26)))
    }

    /// Whether the sector is the one with the number `number` of the file with this
    /// key, in which there is a report with a text of `length` bytes.
    fn fits(sector: &[u8; SECTOR_SIZE], key: &Key, number: usize, length: usize) -> bool {
        Self::read(sector, number) == Some((*key, Self::text(number, length)))
    }
}

/// Where the file is, for somebody who writes to it without the file system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Its first sector, counted from the beginning of the device the volume is
    /// on, as in [`FileSystem::runs`].
    pub first: u64,
    pub key: Key,
}

/// What a panic has left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub text: String,
    /// `false` if the text ends before it is over, because a sector is damaged.
    pub whole: bool,
}

/// What [`look`] has found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// The file is ready for a report, and there is none in it.
    Ready(Place),
    Report(Report),
    /// There is no file, or one that is good for nothing. [`make`] is due.
    Nothing,
}

/// Looks what there is at `path`. Changes nothing.
///
/// A sector that the disk cannot read is like one that is damaged: what is in front
/// of it is still good, and [`make`] writes over it, after which most disks can read
/// it again.
pub fn look<F: FileSystem + ?Sized>(volume: &mut F, path: &str) -> Result<Found, FsError> {
    match volume.metadata(path) {
        Ok(found) if !found.is_dir && found.size == BYTES as u64 => {}
        Ok(_) | Err(FsError::NotFound) => return Ok(Found::Nothing),
        Err(error) => return Err(error),
    }
    let mut bytes = zeros(BYTES)?;
    match volume.read_at(path, 0, &mut bytes) {
        Ok(BYTES) => {}
        Ok(_) => return Ok(Found::Nothing),
        Err(FsError::Disk(BlockError::DeviceError)) => read_one_by_one(volume, path, &mut bytes)?,
        Err(error) => return Err(error),
    }
    let sectors = bytes.as_chunks::<SECTOR_SIZE>().0;
    let Some((key, length)) = Head::read(&sectors[0], 0) else {
        return Ok(Found::Nothing);
    };
    if length > 0 {
        return Ok(Found::Report(read(sectors, &key, length)));
    }
    if sectors.iter().enumerate().any(|(number, sector)| !Head::fits(sector, &key, number, 0)) {
        return Ok(Found::Nothing);
    }
    Ok(match place(volume, path)? {
        Some(first) => Found::Ready(Place { first, key }),
        None => Found::Nothing,
    })
}

/// Reads every sector of the file by itself. One that the disk cannot read is nothing
/// but zeros, which are the beginning of none.
fn read_one_by_one<F: FileSystem + ?Sized>(volume: &mut F, path: &str, bytes: &mut [u8]) -> Result<(), FsError> {
    for (number, sector) in bytes.as_chunks_mut::<SECTOR_SIZE>().0.iter_mut().enumerate() {
        match volume.read_at(path, (number * SECTOR_SIZE) as u64, sector) {
            Ok(_) => {}
            Err(FsError::Disk(BlockError::DeviceError)) => sector.fill(0),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Puts the text of a report together, up to the first sector that is not what it
/// was.
fn read(sectors: &[[u8; SECTOR_SIZE]], key: &Key, length: usize) -> Report {
    let mut text = Vec::new();
    for (number, sector) in sectors.iter().enumerate().take(length.div_ceil(TEXT_BYTES)) {
        if !Head::fits(sector, key, number, length) {
            break;
        }
        text.extend_from_slice(&sector[Head::BYTES..Head::BYTES + text_in(number, length)]);
    }
    Report {
        whole: text.len() == length,
        // Only the last character can be wrong: it may have been cut in two.
        text: String::from_utf8_lossy(&text).into_owned(),
    }
}

/// The first sector of the file at `path`, if it lies on the disk in one piece.
fn place<F: FileSystem + ?Sized>(volume: &mut F, path: &str) -> Result<Option<u64>, FsError> {
    Ok(match volume.runs(path)?[..] {
        [(first, sectors)] if sectors as usize == SECTORS => Some(first),
        _ => None,
    })
}

/// Gets the file at `path` ready for a report, with the key `key`, and makes it if
/// it is not there or not in one piece. What is in it is lost.
///
/// All of it is on the medium afterwards. If the power goes in the middle, the
/// next [`look`] finds that there is nothing, or the report that is not done
/// away with yet.
pub fn make<F: FileSystem + ?Sized>(volume: &mut F, path: &str, key: Key) -> Result<Place, FsError> {
    let is_there = match volume.metadata(path) {
        Ok(found) => !found.is_dir && found.size == BYTES as u64 && place(volume, path)?.is_some(),
        Err(FsError::NotFound) => false,
        Err(error) => return Err(error),
    };
    if !is_there {
        match volume.remove(path) {
            Ok(()) | Err(FsError::NotFound) => {}
            Err(error) => return Err(error),
        }
        volume.create_contiguous(path, BYTES as u32)?;
    }
    let mut bytes = zeros(BYTES)?;
    for (number, sector) in bytes.as_chunks_mut().0.iter_mut().enumerate() {
        Head::put(sector, &key, number, 0);
    }
    // The first sector is the one that says whether there is a report. While
    // the others change it must not say so any more, or the next start would
    // find the beginning of one.
    let (first, others) = bytes.split_at(SECTOR_SIZE);
    match volume.overwrite(path, 0, first) {
        // To write a part of a large sector the disk has to read the rest of it. If it
        // cannot, it is told to write all of it, which needs nothing from before.
        Err(FsError::Disk(BlockError::DeviceError)) => volume.overwrite(path, 0, &bytes[..PIECE_BYTES])?,
        done => done?,
    }
    volume.sync()?;
    volume.overwrite(path, SECTOR_SIZE as u64, others)?;
    volume.sync()?;
    let first = place(volume, path)?.ok_or(FsError::NoSpace)?;
    Ok(Place { first, key })
}

/// The names a report gets that is kept: the one it is written under, the one of
/// the last report, and the one of the report before that.
#[derive(Debug, Clone, Copy)]
pub struct Names<'a> {
    pub unfinished: &'a str,
    pub last: &'a str,
    pub before: &'a str,
}

/// Makes `text` the contents of the file for the last report, and gives the one that
/// was there its next name. All of it is on the medium afterwards.
///
/// If the power goes before [`make`] has done away with the report, this is done
/// once more. Then `text` may be there already, and nothing happens: the report
/// before it is not to be pushed out by a copy.
pub fn keep<F: FileSystem + ?Sized>(volume: &mut F, text: &str, names: &Names<'_>) -> Result<(), FsError> {
    if holds(volume, names.last, text.as_bytes())? {
        return Ok(());
    }
    volume.write(names.unfinished, text.as_bytes(), WriteMode::Replace)?;
    // Before a name that counts leads to it.
    volume.sync()?;
    match volume.replace(names.last, names.before) {
        Ok(()) | Err(FsError::NotFound) => {}
        Err(error) => return Err(error),
    }
    volume.replace(names.unfinished, names.last)?;
    volume.sync()
}

/// Whether there is a file at `path` with just these contents.
fn holds<F: FileSystem + ?Sized>(volume: &mut F, path: &str, contents: &[u8]) -> Result<bool, FsError> {
    match volume.metadata(path) {
        Ok(found) if !found.is_dir && found.size == contents.len() as u64 => {}
        Ok(_) | Err(FsError::NotFound) => return Ok(false),
        Err(error) => return Err(error),
    }
    let mut bytes = zeros(contents.len())?;
    Ok(volume.read_at(path, 0, &mut bytes)? == contents.len() && bytes == contents)
}

/// Memory for `count` bytes, where there is enough.
fn zeros(count: usize) -> Result<Vec<u8>, FsError> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(count).map_err(|_| FsError::NoMemory)?;
    bytes.resize(count, 0);
    Ok(bytes)
}

/// Why a report could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotWritten {
    /// The sectors are not those of the file, or there is a report in them
    /// already. Nothing was written.
    NotThePlace,
    /// The disk did not do what it was told.
    Disk(BlockError),
    /// It said that it did, but the sectors have something else in them.
    Different,
}

impl From<BlockError> for NotWritten {
    fn from(error: BlockError) -> Self {
        NotWritten::Disk(error)
    }
}

impl fmt::Display for NotWritten {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotWritten::NotThePlace => f.write_str("something else is in its place on the disk"),
            NotWritten::Disk(error) => write!(f, "disk error ({error})"),
            NotWritten::Different => f.write_str("the disk did not keep what was written"),
        }
    }
}

/// Memory for a [`Writer`]. It belongs into a static: there is no heap to take it
/// from after a panic, and little room on the stack.
pub struct Room {
    /// The first piece of the file, which is written last.
    first: [u8; PIECE_BYTES],
    /// The one that text is added to, if that is another one.
    other: [u8; PIECE_BYTES],
}

impl Room {
    pub const fn new() -> Self {
        Self {
            first: [0; PIECE_BYTES],
            other: [0; PIECE_BYTES],
        }
    }
}

impl Default for Room {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes a report to the sectors of the file, without the file system and
/// without memory from the heap.
///
/// The first failure is the last request: a disk that does not answer any more takes
/// its time for each, and there would be one for every piece that is left.
pub struct Writer<'a, D: BlockDevice> {
    device: D,
    place: Place,
    room: &'a mut Room,
    /// Bytes of text so far.
    length: usize,
    /// Why there will be no report.
    failed: Option<NotWritten>,
}

impl<'a, D: BlockDevice> Writer<'a, D> {
    /// Looks whether the sectors at `place`, counted from the beginning of
    /// `device`, are those of a file that is ready for a report.
    pub fn begin(device: D, place: Place, room: &'a mut Room) -> Result<Self, NotWritten> {
        let end = place.first.checked_add(SECTORS as u64);
        if end.is_none_or(|end| end > device.sector_count()) {
            return Err(NotWritten::NotThePlace);
        }
        let mut writer = Self {
            device,
            place,
            room,
            length: 0,
            failed: None,
        };
        for piece in 0..PIECES {
            if !writer.has(piece, 0)? {
                return Err(NotWritten::NotThePlace);
            }
        }
        *writer.room = Room::new();
        Ok(writer)
    }

    /// Reads a piece and looks whether its sectors are those of the file, with as
    /// much text in each as it has to have if the whole report is `length` bytes
    /// long.
    fn has(&mut self, piece: usize, length: usize) -> Result<bool, BlockError> {
        let buffer = &mut self.room.other;
        self.device.read(self.place.first + (piece * PIECE_SECTORS) as u64, buffer)?;
        Ok(buffer.as_chunks().0.iter().zip(piece * PIECE_SECTORS..).all(|(sector, number)| {
            Head::fits(sector, &self.place.key, number, length)
        }))
    }

    /// How many bytes of text there is still room for.
    pub fn left(&self) -> usize {
        MAX_TEXT - self.length
    }

    /// Adds as much of `text` as there is room for. Nothing more once that has failed.
    pub fn add(&mut self, text: &str) -> Result<(), NotWritten> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        let added = self.put(text).map_err(NotWritten::Disk);
        self.failed = added.err();
        added
    }

    fn put(&mut self, text: &str) -> Result<(), BlockError> {
        let mut text = text.as_bytes();
        text = &text[..text.len().min(self.left())];
        while !text.is_empty() {
            let (number, at) = (self.length / TEXT_BYTES, self.length % TEXT_BYTES);
            let (now, later) = text.split_at(text.len().min(TEXT_BYTES - at));
            let (piece, sector) = (number / PIECE_SECTORS, number % PIECE_SECTORS);
            let buffer = if piece == 0 { &mut self.room.first } else { &mut self.room.other };
            let at = sector * SECTOR_SIZE + Head::BYTES + at;
            buffer[at..at + now.len()].copy_from_slice(now);
            self.length += now.len();
            text = later;
            // The first piece waits until the end.
            if piece > 0 && self.length.is_multiple_of(PIECE_SECTORS * TEXT_BYTES) {
                self.write(piece)?;
                self.room.other = [0; PIECE_BYTES];
            }
        }
        Ok(())
    }

    /// Gives the sectors of a piece that has its text their beginnings, and writes it.
    fn write(&mut self, piece: usize) -> Result<(), BlockError> {
        let buffer = if piece == 0 { &mut self.room.first } else { &mut self.room.other };
        let first = piece * PIECE_SECTORS;
        for (sector, number) in buffer.as_chunks_mut().0.iter_mut().zip(first..) {
            Head::put(sector, &self.place.key, number, self.length);
        }
        self.device.write(self.place.first + first as u64, buffer)
    }

    /// Writes what is left, and last of all the first piece, with which the report
    /// is there. Then reads all of it once more. If something could not be added, that
    /// is the answer, and there is no report.
    pub fn finish(mut self) -> Result<(), NotWritten> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        let last = self.length.saturating_sub(1) / (PIECE_SECTORS * TEXT_BYTES);
        if last > 0 && !self.length.is_multiple_of(PIECE_SECTORS * TEXT_BYTES) {
            self.write(last)?;
        }
        self.device.flush()?;
        self.write(0)?;
        self.device.flush()?;
        for piece in 0..=last {
            if !self.has(piece, self.length)? {
                return Err(NotWritten::Different);
            }
        }
        Ok(())
    }
}

/// How many bytes of a text of `length` bytes are in the sector with the number
/// `number`.
fn text_in(number: usize, length: usize) -> usize {
    length.saturating_sub(number * TEXT_BYTES).min(TEXT_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::MemoryDisk;

    const KEY: Key = *b"0123456789abcdef";
    const PLACE: Place = Place { first: 24, key: KEY };

    /// A disk on which the sectors of a file are, ready for a report, with
    /// something else before and after them.
    fn ready() -> MemoryDisk {
        let mut image = vec![0xA5; (SECTORS + 100) * SECTOR_SIZE];
        for (number, sector) in image.as_chunks_mut().0[24..][..SECTORS].iter_mut().enumerate() {
            sector.fill(0);
            Head::put(sector, &KEY, number, 0);
        }
        MemoryDisk::from_vec(image)
    }

    fn write(disk: &mut MemoryDisk, place: Place, text: &str) -> Result<(), NotWritten> {
        let mut room = Room::new();
        // Left over from something else.
        room.first.fill(0xFF);
        room.other.fill(0xFF);
        let mut writer = Writer::begin(disk, place, &mut room)?;
        for piece in text.as_bytes().chunks(97) {
            writer.add(core::str::from_utf8(piece).unwrap())?;
        }
        writer.finish()
    }

    fn sectors(image: &[u8]) -> &[[u8; SECTOR_SIZE]] {
        &image.as_chunks().0[24..][..SECTORS]
    }

    /// What there is on the disk.
    fn report(image: &[u8]) -> Report {
        let (key, length) = Head::read(&sectors(image)[0], 0).unwrap();
        assert_eq!(key, KEY);
        read(sectors(image), &key, length)
    }

    fn letters(count: usize) -> String {
        (0..count).map(|n| char::from(b'a' + (n * 7 % 26) as u8)).collect()
    }

    #[test]
    fn a_report_of_any_length_comes_back() {
        let piece = PIECE_SECTORS * TEXT_BYTES;
        for length in [0, 1, 2, TEXT_BYTES - 1, TEXT_BYTES, TEXT_BYTES + 1, piece - 1, piece, piece + 1, 2 * piece, 5 * piece + 77]
            .into_iter()
            .chain([MAX_TEXT - 1, MAX_TEXT, MAX_TEXT + 500])
        {
            let mut disk = ready();
            let text = letters(length);
            assert_eq!(write(&mut disk, PLACE, &text), Ok(()), "{length} bytes");
            let image = disk.into_vec();
            let found = report(&image);
            assert!(found.whole);
            assert_eq!(found.text, text[..length.min(MAX_TEXT)], "{length} bytes");
            // Nothing beside the file has changed.
            let before = ready().into_vec();
            let file = 24 * SECTOR_SIZE..(24 + SECTORS) * SECTOR_SIZE;
            assert_eq!(image[..file.start], before[..file.start]);
            assert_eq!(image[file.end..], before[file.end..]);
        }
    }

    #[test]
    fn nothing_is_written_to_a_place_that_is_not_the_one() {
        let other_key = Place { key: [7; 16], ..PLACE };
        let elsewhere = |first| Place { first, ..PLACE };
        for place in [
            other_key,
            elsewhere(23),
            elsewhere(25),
            elsewhere(0),
            elsewhere(100),
            elsewhere(101),
            elsewhere(u64::MAX),
            elsewhere(u64::MAX - SECTORS as u64),
        ] {
            let mut disk = ready();
            assert_eq!(write(&mut disk, place, "text"), Err(NotWritten::NotThePlace), "{place:?}");
            assert_eq!(disk.into_vec(), ready().into_vec());
        }
        // One sector belongs to somebody else by now, or was changed by a bit.
        for sector in 0..SECTORS {
            for (at, bytes) in [(0, &[0xEE; 512][..]), (300, &[1]), (26, &[1])] {
                let mut image = ready().into_vec();
                image[(24 + sector) * SECTOR_SIZE + at..][..bytes.len()].copy_from_slice(bytes);
                let mut disk = MemoryDisk::from_vec(image.clone());
                assert_eq!(write(&mut disk, PLACE, "text"), Err(NotWritten::NotThePlace), "sector {sector}");
                assert!(disk.into_vec() == image);
            }
        }
        // There is a report already.
        let mut disk = ready();
        write(&mut disk, PLACE, "the first").unwrap();
        assert_eq!(write(&mut disk, PLACE, "the second"), Err(NotWritten::NotThePlace));
        assert_eq!(report(&disk.into_vec()).text, "the first");
    }

    #[test]
    fn a_disk_that_fails_is_told_of() {
        let mut disk = ready();
        disk.fail_with = Some(BlockError::Timeout);
        assert_eq!(write(&mut disk, PLACE, "text"), Err(NotWritten::Disk(BlockError::Timeout)));

        /// Says that it has written, and has not.
        struct Liar(MemoryDisk);
        impl BlockDevice for Liar {
            fn sector_count(&self) -> u64 {
                self.0.sector_count()
            }
            fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
                self.0.read(lba, buffer)
            }
            fn write(&mut self, _lba: u64, _data: &[u8]) -> Result<(), BlockError> {
                Ok(())
            }
            fn flush(&mut self) -> Result<(), BlockError> {
                Ok(())
            }
        }
        let mut room = Room::new();
        let mut writer = Writer::begin(Liar(ready()), PLACE, &mut room).unwrap();
        writer.add("text").unwrap();
        assert_eq!(writer.finish(), Err(NotWritten::Different));
    }

    #[test]
    fn a_disk_that_has_failed_is_asked_for_nothing_more() {
        /// Does not write any more, and counts how often it was told to do something.
        struct Silent<'a>(MemoryDisk, &'a core::cell::Cell<u32>);
        impl BlockDevice for Silent<'_> {
            fn sector_count(&self) -> u64 {
                self.0.sector_count()
            }
            fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
                self.0.read(lba, buffer)
            }
            fn write(&mut self, _lba: u64, _data: &[u8]) -> Result<(), BlockError> {
                self.1.set(self.1.get() + 1);
                Err(BlockError::Timeout)
            }
            fn flush(&mut self) -> Result<(), BlockError> {
                self.1.set(self.1.get() + 1);
                Err(BlockError::Timeout)
            }
        }
        let asked = core::cell::Cell::new(0);
        let mut room = Room::new();
        let mut writer = Writer::begin(Silent(ready(), &asked), PLACE, &mut room).unwrap();
        // The first piece waits until the end, so this does not reach the disk.
        writer.add(&letters(PIECE_SECTORS * TEXT_BYTES)).unwrap();
        assert_eq!(asked.get(), 0);
        let failure = Err(NotWritten::Disk(BlockError::Timeout));
        for _ in 0..200 {
            let _ = writer.add(&letters(100));
        }
        assert_eq!(writer.add("more"), failure);
        assert_eq!(writer.finish(), failure);
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn a_damaged_sector_ends_the_text() {
        let mut disk = ready();
        let text = letters(5 * TEXT_BYTES + 10);
        write(&mut disk, PLACE, &text).unwrap();
        let image = disk.into_vec();
        for damaged in 1..=5 {
            let mut image = image.clone();
            image[(24 + damaged) * SECTOR_SIZE + 100] ^= 4;
            let found = report(&image);
            assert_eq!((found.whole, found.text.as_str()), (false, &text[..damaged * TEXT_BYTES]));
        }
        // Behind the end nothing is looked at.
        let mut image = image;
        image[(24 + 6) * SECTOR_SIZE] ^= 1;
        assert_eq!(report(&image), Report { text, whole: true });
    }
}
