//! The journal: how a change of many blocks happens as a whole or not at all.
//!
//! Each change is one record in the log: the blocks as they are to be, and the
//! checksums of the contents that were written for it. A record counts if all
//! of that has arrived, so nobody waits for the disk between one change and
//! the next, and in which order the disk carries out what it is told does not
//! matter. It matters at three places only, and there is a flush at each:
//!
//! * before the blocks are written to their places, which is when the log is
//!   needed to repair what a power cut makes of that,
//! * before the log is called empty, for which it must not be needed any more,
//! * and before the first record of the next epoch, so that no two records
//!   ever have the same epoch and sequence.
//!
//! A flush that fails may lose what was written before it for good, records
//! too. Then the log cannot repair anything, and it is mended before a block is
//! written to its place ([`Duff::mend_log`]).

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::layout::{BLOCK_BYTES, Block, Header, Layout, NEEDS_CHECK, VolumeId, copy_of, empty_block};
use super::store::{Change, Piece, REQUEST_BYTES, Store, room_for_request};
use super::{Duff, Rule, broken};
use crate::FsError;
use crate::block::{BlockDevice, BlockError};
use crate::bytes::{put_u32, put_u64, u32_at, u64_at};
use crate::crc::crc32;
use crate::memory::{self, zeros};

const MARK: &[u8] = b"DJRC";
const HEAD_BYTES: u64 = 64;
/// The most pieces in a record. Contents in more pieces than this are brought
/// to the medium before the record is written. The tests with power cuts look
/// at every one of them, so there it is less.
const MOST_PIECES: usize = if cfg!(test) { 6 } else { 1024 };
/// So many bytes of contents may be written before the log is emptied. All of
/// them are read again when the volume is opened after a power cut. Where one
/// change has more, they are brought to the medium before its record is written.
pub const MOST_CONTENTS: u64 = 16 * 1024 * 1024;

/// What can be done with the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Another record can follow.
    Open,
    /// There is nothing in it that counts, but the epoch is one from before the
    /// volume was opened. A new one has to begin before the first record.
    Old,
    /// It has records whose blocks are not at home yet, and none may follow:
    /// one of them may be missing on the medium, or the place of the next one
    /// may already have one.
    Closed,
    /// Everything is at home. Whether the disk has the header of the next epoch
    /// is not certain. Until it is, nothing else may be written: if the disk
    /// has it the log is empty, and could not repair anything.
    Emptied,
}

/// What is known about the journal.
pub struct Journal {
    state: State,
    /// The epoch that counts, and the sequence of the next record.
    epoch: u64,
    sequence: u32,
    /// How many blocks of the log have records.
    used: u32,
    pub flags: u32,
    /// When the volume was checked last, zero if never.
    pub last_check: i64,
    /// How many headers are to be written although nothing was changed: because
    /// the flags are not on the disk yet, or a header is missing.
    headers_wait: u32,
    /// Bytes of contents that the records have the checksums of.
    contents: u64,
    /// The files these contents belong to.
    files: BTreeSet<u32>,
    /// The files that were given an end in the middle of a block. What the block has behind
    /// it still counts if the power goes, for a record that has a checksum of it or because
    /// the one that cut it off is missing.
    cut: BTreeSet<u32>,
    /// Whether there are records from before the volume was opened. Whose
    /// contents they have checksums of is not known.
    foreign: bool,
    doubt: Doubt,
}

/// Which records are not on the medium for certain.
#[derive(Default)]
struct Doubt {
    /// The sequence of the first of them, and how many blocks of the log are in
    /// front of it. If there is none they are those of the next record.
    first: u32,
    at: u32,
    /// The same number of blocks for the second.
    second_at: Option<u32>,
    /// The blocks these records have images of.
    homes: BTreeSet<u32>,
    /// Whether a flush has failed since they were written. What it did not
    /// bring to the medium is lost, and no later flush brings it there.
    lost: bool,
}

/// What opening the journal has found.
pub struct Opened {
    pub journal: Journal,
    /// How many changes were completed from the log.
    pub replayed: u32,
    /// Why it is not certain what counts, if that is so. Then nothing at all
    /// may be written: what is on the disk is all there is to find it out from.
    pub unsure: Option<FsError>,
}

/// The lengths a record head says, if they agree with each other and with the
/// log.
struct Lengths {
    head_blocks: u32,
    images: u32,
    pieces: u32,
}

impl Lengths {
    fn new(images: usize, pieces: usize) -> Self {
        let bytes = HEAD_BYTES as usize + images * 8 + pieces * 16;
        Self {
            head_blocks: bytes.div_ceil(BLOCK_BYTES) as u32,
            images: images as u32,
            pieces: pieces as u32,
        }
    }

    /// Looks at the first block of what may be a record. `room` is how many
    /// blocks of the log are left.
    fn read(block: &Block, epoch: u64, sequence: u32, room: u32) -> Option<Self> {
        if !block[4..].starts_with(MARK) || u64_at(block, 8) != epoch || u32_at(block, 16) != sequence {
            return None;
        }
        let (images, pieces) = (u32_at(block, 24), u32_at(block, 28));
        let bytes = HEAD_BYTES + images as u64 * 8 + pieces as u64 * 16;
        let head_blocks = bytes.div_ceil(BLOCK_BYTES as u64);
        let fits = bytes == u32_at(block, 20) as u64 && head_blocks + images as u64 <= room as u64;
        fits.then_some(Self { head_blocks: head_blocks as u32, images, pieces })
    }

    /// Blocks of the whole record.
    fn blocks(&self) -> u32 {
        self.head_blocks + self.images
    }
}

/// How many images one record can have on this volume.
#[cfg(not(test))]
pub fn most_images_in_log(layout: &Layout) -> usize {
    let fits = |images: &usize| Lengths::new(*images, 0).blocks() <= layout.log_blocks;
    (0..layout.log_blocks as usize).rev().find(fits).unwrap_or(0)
}

/// The head of a record.
fn encode_head(journal: &Journal, change: &Change, id: VolumeId, place: u32) -> Result<Vec<u8>, FsError> {
    let lengths = Lengths::new(change.images.len(), change.pieces.len());
    let mut head = zeros(lengths.head_blocks as usize * BLOCK_BYTES)?;
    head[4..4 + MARK.len()].copy_from_slice(MARK);
    put_u64(&mut head, 8, journal.epoch);
    put_u32(&mut head, 16, journal.sequence);
    let mut at = HEAD_BYTES as usize;
    for (home, image) in &change.images {
        put_u32(&mut head, at, *home);
        put_u32(&mut head, at + 4, crc32(&image[..]));
        at += 8;
    }
    for piece in &change.pieces {
        put_u64(&mut head, at, piece.place);
        put_u32(&mut head, at + 8, piece.bytes);
        put_u32(&mut head, at + 12, piece.sum);
        at += 16;
    }
    put_u32(&mut head, 20, at as u32);
    put_u32(&mut head, 24, lengths.images);
    put_u32(&mut head, 28, lengths.pieces);
    id.seal(place, &mut head);
    Ok(head)
}

/// How a place in the log looks where a record would have to be.
enum Found {
    /// All of a record is there.
    Record { images: Vec<(u32, Box<Block>)>, blocks: u32 },
    /// The head of one, but not all it speaks of.
    Part,
    Nothing,
}

/// The head of a record that is in the log.
struct Head {
    /// The homes of the images, and the sum of each image.
    homes: Vec<(u32, u32)>,
    pieces: Vec<Piece>,
    lengths: Lengths,
    /// The block the first image is in.
    images: u32,
}

/// Whether a record can be about these blocks and these bytes at all.
fn is_possible(layout: &Layout, homes: &[(u32, u32)], pieces: &[Piece]) -> bool {
    let data = layout.data_blocks();
    let first = data.start as u64 * BLOCK_BYTES as u64;
    let end = data.end as u64 * BLOCK_BYTES as u64;
    // No two pieces are about the same bytes.
    let bytes: u64 = pieces.iter().map(|piece| piece.bytes as u64).sum();
    bytes <= end - first
        && homes.iter().all(|(home, _)| (layout.block_map..data.end).contains(home))
        && pieces.iter().all(|piece| {
            piece.place >= first && piece.place.checked_add(piece.bytes as u64).is_some_and(|last| last <= end)
        })
}

/// Looks for the head of the record with this epoch and sequence behind `used`
/// blocks of the log.
fn head_at<D: BlockDevice>(
    store: &mut Store<D>,
    epoch: u64,
    sequence: u32,
    used: u32,
) -> Result<Option<Head>, FsError> {
    let layout = store.layout;
    let room = layout.log_blocks - used;
    if room == 0 {
        return Ok(None);
    }
    let place = layout.log + used;
    let mut first = empty_block()?;
    store.read_blocks(place, &mut first[..])?;
    let Some(lengths) = Lengths::read(&first, epoch, sequence, room) else {
        return Ok(None);
    };
    let mut head = zeros(lengths.head_blocks as usize * BLOCK_BYTES)?;
    head[..BLOCK_BYTES].copy_from_slice(&first[..]);
    if lengths.head_blocks > 1 {
        store.read_blocks(place + 1, &mut head[BLOCK_BYTES..])?;
    }
    if !store.id.is_whole(place, &head) {
        return Ok(None);
    }
    let pieces_at = HEAD_BYTES as usize + lengths.images as usize * 8;
    let homes = head[HEAD_BYTES as usize..pieces_at].as_chunks::<8>().0;
    let homes = memory::list(homes.iter().map(|entry| (u32_at(entry, 0), u32_at(entry, 4))))?;
    let pieces = head[pieces_at..].as_chunks::<16>().0.iter().take(lengths.pieces as usize);
    let pieces = memory::list(pieces.map(|entry| Piece {
        place: u64_at(entry, 0),
        bytes: u32_at(entry, 8),
        sum: u32_at(entry, 12),
    }))?;
    let images = place + lengths.head_blocks;
    Ok(is_possible(&layout, &homes, &pieces).then_some(Head { homes, pieces, lengths, images }))
}

/// Looks for the record with this epoch and sequence behind `used` blocks of
/// the log.
fn record_at<D: BlockDevice>(store: &mut Store<D>, epoch: u64, sequence: u32, used: u32) -> Result<Found, FsError> {
    let Some(head) = head_at(store, epoch, sequence, used)? else {
        return Ok(Found::Nothing);
    };
    // One record can be as long as the log.
    memory::check_room(head.homes.len() * (BLOCK_BYTES + size_of::<(u32, Box<Block>)>()))?;
    let mut images = Vec::new();
    let mut buffer = zeros(REQUEST_BYTES.min(head.homes.len() * BLOCK_BYTES))?;
    let mut number = head.images;
    for homes in head.homes.chunks(REQUEST_BYTES / BLOCK_BYTES) {
        let buffer = &mut buffer[..homes.len() * BLOCK_BYTES];
        store.read_blocks(number, buffer)?;
        number += homes.len() as u32;
        for ((home, sum), image) in homes.iter().zip(buffer.as_chunks::<BLOCK_BYTES>().0) {
            if crc32(image) != *sum && !broken(Rule::SumsOfImages) {
                return Ok(Found::Part);
            }
            memory::push(&mut images, (*home, copy_of(image)?))?;
        }
    }
    for piece in &head.pieces {
        if store.sum_of(piece.place, piece.bytes)? != piece.sum {
            return Ok(Found::Part);
        }
    }
    Ok(Found::Record { images, blocks: head.lengths.blocks() })
}

/// The highest epoch of all records whose head is in the log, and whether all of
/// the log could be read. A record is only written when the header of its epoch
/// has arrived, so that epoch has begun even if its header is lost.
fn epoch_of_log<D: BlockDevice>(store: &mut Store<D>) -> Result<(u64, bool), FsError> {
    let (mut highest, mut is_all) = (0, true);
    let mut block = empty_block()?;
    for used in 0..store.layout.log_blocks {
        if store.read_blocks(store.layout.log + used, &mut block[..]).is_err() {
            is_all = false;
            continue;
        }
        if !block[4..].starts_with(MARK) {
            continue;
        }
        let (epoch, sequence) = (u64_at(&block[..], 8), u32_at(&block[..], 16));
        if epoch > highest {
            match head_at(store, epoch, sequence, used) {
                Ok(Some(_)) => highest = epoch,
                Ok(None) => {}
                Err(FsError::Disk(_)) => is_all = false,
                Err(error) => return Err(error),
            }
        }
    }
    Ok((highest, is_all))
}

/// Finds out which epoch counts and what is in the log. The blocks of all
/// records that count are in memory afterwards, as blocks that are away.
/// Nothing is written.
///
/// Both headers can be lost without anything else being lost with them. What
/// is in the log has the epoch, and at the first block of it there is never a
/// record of an epoch that is over ([`Duff::empty_log`]).
pub fn open<D: BlockDevice>(store: &mut Store<D>) -> Result<Opened, FsError> {
    let mut trouble = None;
    let mut headers = [None; 2];
    for (header, number) in headers.iter_mut().zip([1, 2]) {
        let mut block = empty_block()?;
        match store.read_blocks(number, &mut block[..]) {
            Ok(()) => *header = Header::parse(&block, number, store.id),
            Err(error) => trouble = Some(error),
        }
    }
    let is_missing = headers.map(|header| header.is_none());
    let mut header = match (headers.into_iter().flatten().max_by_key(|header| header.epoch), trouble) {
        (Some(header), _) => header,
        (None, Some(error)) => return Err(FsError::Disk(error)),
        // Whether the volume needs a check was only said there.
        (None, None) => Header { epoch: 0, flags: NEEDS_CHECK, last_check: 0 },
    };
    let mut is_certain = true;
    if is_missing.contains(&true) {
        // The header that is missing may be the one that counted.
        let (epoch, is_all) = epoch_of_log(store)?;
        (header.epoch, is_certain) = (header.epoch.max(epoch), is_all);
    }
    // The next header goes to one of the two places and the one after it to the
    // other.
    let next = Header::place(header.epoch.wrapping_add(1));
    // Where the disk cannot read a part of the log there may be records of the
    // epoch whose header is missing, and some day it can read them again. That
    // epoch is at most the one after this. The second header leaves it behind.
    let headers_wait = match is_missing {
        [false, false] => 0,
        [true, false] if next == 1 && is_certain => 1,
        [false, true] if next == 2 && is_certain => 1,
        _ => 2,
    };

    let mut journal = Journal {
        state: State::Old,
        epoch: header.epoch,
        sequence: 0,
        used: 0,
        flags: header.flags,
        last_check: header.last_check,
        headers_wait,
        contents: 0,
        files: BTreeSet::new(),
        cut: BTreeSet::new(),
        foreign: false,
        doubt: Doubt::default(),
    };
    loop {
        match record_at(store, journal.epoch, journal.sequence, journal.used) {
            Ok(Found::Record { images, blocks }) => {
                images.into_iter().for_each(|(home, image)| store.keep(home, image, true));
                journal.used += blocks;
                journal.sequence += 1;
                journal.state = State::Closed;
                journal.foreign = true;
            }
            // One that is there in part was being written when the power went.
            Ok(Found::Part | Found::Nothing) => break,
            Err(FsError::Disk(error)) => {
                trouble = Some(error);
                break;
            }
            // That says nothing about what is there.
            Err(error) => return Err(error),
        }
    }
    if journal.sequence == 0 && trouble.is_none() {
        // The power may have gone just when the log was emptied, so that a record
        // of the epoch before is still there. Or one was being written.
        let mut first = empty_block()?;
        let is_left = store.read_blocks(store.layout.log, &mut first[..]).is_ok() && first[4..].starts_with(MARK);
        journal.headers_wait = journal.headers_wait.max(u32::from(is_left));
    }
    // They were read from the disk, and there is nothing better than that.
    (journal.doubt.first, journal.doubt.at) = (journal.sequence, journal.used);
    let unsure = trouble.map(|_| FsError::Corrupt("a part of the journal cannot be read"));
    Ok(Opened { replayed: journal.sequence, journal, unsure })
}

impl Journal {
    /// Something on the volume is damaged. The next two headers say so: a disk
    /// with one damaged block may well get another one, and nothing else on the
    /// volume knows of it.
    pub fn mark_damaged(&mut self) {
        if self.flags & NEEDS_CHECK == 0 {
            self.headers_wait = 2;
        }
        self.flags |= NEEDS_CHECK;
    }

    /// Whether there is anything to do before the volume can be left alone.
    pub fn has_work(&self) -> bool {
        self.sequence > 0 || self.headers_wait > 0 || matches!(self.state, State::Closed | State::Emptied)
    }

    /// Whether the log still has what it had when the volume was opened: the
    /// disk did not take it.
    pub fn is_stuck(&self) -> bool {
        self.foreign
    }

    /// How far the changes go that are known of: the epoch, and how many of it.
    pub fn reach(&self) -> (u64, u32) {
        (self.epoch, self.sequence)
    }

    /// A number that is another one for each change, or nearly so.
    pub fn moment(&self) -> u32 {
        (self.epoch as u32) << 12 | self.sequence & 0xFFF
    }

    /// Whether the log may have checksums of contents of this file, so that
    /// they must not be changed where they are.
    pub fn may_know(&self, file: u32) -> bool {
        self.foreign || self.files.contains(&file)
    }

    /// This file ends in the middle of a block now, and there was more in it.
    pub fn has_cut(&mut self, file: u32) {
        self.cut.insert(file);
    }

    /// Whether what is behind the end of this file, in its last block, must not be changed
    /// before the log is empty.
    pub fn needs_rest_of(&self, file: u32) -> bool {
        self.cut.contains(&file)
    }

    /// A record was written behind the last one, with images of these blocks.
    fn has_grown(&mut self, homes: impl Iterator<Item = u32>, blocks: u32) {
        if self.sequence == self.doubt.first + 1 {
            self.doubt.second_at = Some(self.used);
        }
        self.doubt.homes.extend(homes);
        self.used += blocks;
        self.sequence += 1;
    }

    /// Every record is on the medium.
    fn is_certain(&mut self) {
        self.doubt = Doubt { first: self.sequence, at: self.used, ..Doubt::default() };
    }

    /// Whether so much has happened that the log is to be emptied.
    fn is_due(&self, layout: &Layout) -> bool {
        self.used as u64 * 4 >= layout.log_blocks as u64 * 3 || self.contents >= MOST_CONTENTS
    }
}

impl<D: BlockDevice> Duff<D> {
    /// How many blocks one change may alter.
    pub(super) fn most_images(&self) -> usize {
        self.store.layout.log_blocks as usize / 4
    }

    /// Makes sure that a change can be made. Every operation calls it when it
    /// is certain that there is something to change.
    pub(super) fn begin(&mut self) -> Result<(), FsError> {
        if let Some(refusal) = self.read_only {
            return Err(refusal);
        }
        match self.journal.state {
            State::Open => Ok(()),
            State::Old if broken(Rule::NewEpoch) => {
                self.journal.state = State::Open;
                Ok(())
            }
            _ => self.empty_log(),
        }
    }

    /// Makes a change happen. If it fails nothing has, as far as the running
    /// system goes; should the power go before anything else is changed, the
    /// disk may turn out to have it all the same.
    pub(super) fn commit(&mut self, change: Change, file: Option<u32>) -> Result<(), FsError> {
        if change.images.len() > self.most_images() {
            // Too scattered for one change: there is room, but not for this.
            return Err(FsError::NoSpace);
        }
        self.commit_any(change, file)
    }

    /// The same for a change of a repair, which may take the whole log.
    pub(super) fn commit_any(&mut self, mut change: Change, file: Option<u32>) -> Result<(), FsError> {
        self.store.seal(&mut change);
        if change.pieces.len() > MOST_PIECES || change.contents > MOST_CONTENTS {
            self.flush()?;
            change.pieces.clear();
        }
        if broken(Rule::SumsOfContents) {
            change.pieces.clear();
        }
        let blocks = Lengths::new(change.images.len(), change.pieces.len()).blocks();
        if blocks > self.store.layout.log_blocks {
            return Err(FsError::NoSpace);
        }
        if self.journal.state != State::Open || self.journal.used + blocks > self.store.layout.log_blocks {
            self.empty_log()?;
        }
        match self.write_record(&change) {
            Err(FsError::Disk(_)) => {
                // Perhaps it is only this place. The log begins again at its first
                // block when it was emptied.
                self.empty_log()?;
                self.write_record(&change)?;
            }
            result => result?,
        }

        // From here on it has happened.
        self.last_file = None;
        self.journal.has_grown(change.images.keys().copied(), blocks);
        if !change.pieces.is_empty() {
            self.journal.contents += change.contents;
            self.journal.files.extend(file);
        }
        self.space.apply(&mut change);
        change.images.into_iter().for_each(|(home, image)| self.store.keep(home, image, true));
        if self.journal.is_due(&self.store.layout) {
            // Should it fail, the next change tries again, or the next sync.
            let _ = self.empty_log();
        }
        Ok(())
    }

    /// Writes a record behind the last one. Without the memory for it nothing has
    /// happened.
    fn write_record(&mut self, change: &Change) -> Result<(), FsError> {
        let place = self.store.layout.log + self.journal.used;
        let mut request = encode_head(&self.journal, change, self.store.id, place)?;
        let most = room_for_request(&mut request)?;
        let mut number = place;
        // If this fails nobody knows what is there now, and nothing may follow.
        self.journal.state = State::Closed;
        for image in change.images.values() {
            if request.len() >= most {
                self.store.write_blocks(number, &request)?;
                number += (request.len() / BLOCK_BYTES) as u32;
                request.clear();
            }
            request.extend_from_slice(&image[..]);
        }
        self.store.write_blocks(number, &request)?;
        self.journal.state = State::Open;
        Ok(())
    }

    /// Brings everything that was written so far to the medium. If it fails, a
    /// part of it may be lost for good, though the next flush succeeds: no
    /// record may follow one that may be missing.
    pub(super) fn flush(&mut self) -> Result<(), BlockError> {
        let result = self.store.flush();
        let journal = &mut self.journal;
        if result.is_err() {
            journal.doubt.lost |= journal.sequence > journal.doubt.first;
            if journal.state == State::Open {
                journal.state = State::Closed;
            }
        } else if !journal.doubt.lost {
            journal.is_certain();
        }
        result
    }

    /// Makes one record of those that a failed flush may have lost, in the
    /// place of the first of them. Without it a power cut while the blocks are
    /// written to their places would leave a part of them there, and nothing to
    /// repair that with.
    ///
    /// The records in front of these stay as they are, for they may have been
    /// synced. The new one has the blocks as they are now and no checksums of
    /// contents: those the disk may have lost as well, and a record that does
    /// not count for that would be of no use.
    fn mend_log(&mut self) -> Result<(), FsError> {
        // The old second record may still be there, and it would follow the new
        // one if that ends where the old first one did.
        if let Some(second_at) = self.journal.doubt.second_at.filter(|_| !broken(Rule::Clearing)) {
            self.store.write_blocks(self.store.layout.log + second_at, &empty_block()?[..])?;
            self.store.flush()?;
        }
        (self.journal.sequence, self.journal.used) = (self.journal.doubt.first, self.journal.doubt.at);
        let change = Change { images: self.store.take_away(&self.journal.doubt.homes), ..Change::default() };
        let blocks = Lengths::new(change.images.len(), 0).blocks();
        let written = self.write_record(&change);
        // Whatever comes of it, no other record follows this one.
        self.journal.state = State::Closed;
        change.images.into_iter().for_each(|(home, image)| self.store.keep(home, image, true));
        written?;
        self.store.flush()?;
        self.journal.used += blocks;
        self.journal.sequence += 1;
        self.journal.is_certain();
        Ok(())
    }

    /// Writes zeros to the blocks of the log that cannot be read, which has to be
    /// empty. Many disks put another sector in the place of a bad one when it
    /// is written. Without this it would be come across again after some power
    /// cut or other, and what is behind it with it.
    pub(super) fn heal_log(&mut self) -> Result<(), FsError> {
        let layout = self.store.layout;
        let (mut block, zeros) = (empty_block()?, empty_block()?);
        for number in layout.log..layout.log + layout.log_blocks {
            if self.store.read_blocks(number, &mut block[..]).is_err() {
                self.store.write_blocks(number, &zeros[..])?;
            }
        }
        if self.store.is_unsynced() {
            self.flush()?;
        }
        Ok(())
    }

    /// Whether a sync has to do more than to flush. The log may have a gap. Or
    /// it has a record whose writing has failed, as far as the disk said: until
    /// the next epoch has begun it counts all the same if it did arrive, and a
    /// change would happen after a power cut that was refused before the sync.
    pub(super) fn log_is_in_doubt(&self) -> bool {
        matches!(self.journal.state, State::Closed | State::Emptied)
    }

    /// Writes every block that only the journal has to its place, and begins
    /// the next epoch: the log is empty afterwards, and blocks that had to wait
    /// can be given out again.
    ///
    /// Together with the header of the new epoch the first block of the log is
    /// cleared. Everything is at home by then, so either of them says that the
    /// log is empty. Without the second one the old records would count again if
    /// that header was damaged later, and undo what was changed since.
    pub(super) fn empty_log(&mut self) -> Result<(), FsError> {
        if let Some(refusal) = self.read_only.filter(|_| self.frozen) {
            return Err(refusal);
        }
        let epoch = self.journal.epoch.checked_add(1).ok_or(FsError::Corrupt("journal header"))?;
        let mut block = empty_block()?;
        if matches!(self.journal.state, State::Open | State::Closed) {
            // What was found in the log when the volume was opened may only be
            // in the cache of the disk, if it had power all the time.
            if self.store.is_unsynced() || self.journal.foreign {
                self.flush()?;
            }
            if self.journal.doubt.lost && !broken(Rule::Mending) {
                self.mend_log()?;
            }
            self.store.bring_home()?;
            self.store.flush()?;
            self.store.all_at_home();
            self.journal.state = State::Emptied;
        }
        let header = Header {
            epoch,
            flags: self.journal.flags,
            last_check: self.journal.last_check,
        };
        if self.journal.state == State::Old {
            self.journal.state = State::Emptied;
        }
        header.encode(self.store.id, &mut block);
        self.store.write_blocks(Header::place(header.epoch), &block[..])?;
        if !broken(Rule::FirstBlock) {
            block.fill(0);
            self.store.write_blocks(self.store.layout.log, &block[..])?;
        }
        self.store.flush()?;
        self.journal = Journal {
            state: State::Open,
            epoch: header.epoch,
            sequence: 0,
            used: 0,
            flags: header.flags,
            last_check: header.last_check,
            headers_wait: self.journal.headers_wait.saturating_sub(1),
            contents: 0,
            files: BTreeSet::new(),
            cut: BTreeSet::new(),
            foreign: false,
            doubt: Doubt::default(),
        };
        self.space.end_waiting();
        Ok(())
    }
}
