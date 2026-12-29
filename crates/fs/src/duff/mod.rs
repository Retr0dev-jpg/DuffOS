//! DuffFS, the file system of DuffOS: with a journal, with checksums over
//! everything that says where something is, and with owners and rights.
//!
//! The format is in `docs/DUFFFS.md`, which is meant to be enough for writing
//! another driver. What matters for using this one:
//!
//! * **Every operation is one change.** It happens or it does not: when it
//!   returns with an error the volume is as it was, and after a power cut the
//!   volume is as it was after one of the operations. All of them up to the
//!   last [`FileSystem::sync`] are there. One exception is
//!   [`FileSystem::overwrite`], which changes sectors where they are.
//! * **No operation waits for the disk.** The disk may carry out what it is
//!   told in any order; [`FileSystem::sync`] is one flush.
//! * **What is changed goes into the log first** ([`journal`]) and to its place
//!   when the log is emptied: when it is three quarters full, after 16 MiB of
//!   contents, and by [`FileSystem::settle`].
//! * **Damage is noticed, not repaired in passing.** A block whose sum is wrong
//!   ends the operation with [`FsError::Corrupt`]. The volume notes on the disk
//!   that it needs a check, and nothing can be changed on it until
//!   [`Duff::check`] has repaired it: on a volume whose maps cannot be trusted a
//!   change can destroy a file that has nothing to do with it.
//! * **The volume decides how much memory something takes,** and there may be less.
//!   Then the operation ends with [`FsError::NoMemory`], and nothing has happened:
//!   what a change is made of is put together before the first of it is written.
//!   What is kept of the volume goes then as well, so that another attempt has room.
//!
//! The parts: [`layout`] where everything is, [`store`] the blocks in memory
//! and those of a change, [`journal`], [`maps`] what is free, [`node`] files
//! and their extents, [`folder`], [`check`] what is done about damage, and
//! [`format`](mod@format) for a new volume.

mod check;
mod folder;
mod format;
mod journal;
mod layout;
mod maps;
mod node;
mod report;
mod store;
#[cfg(test)]
mod tests;

pub use check::{DuffReport, Paths};
pub use report::{leave_report, report_text};
pub use format::{Format, FormatError, can_format, format, sectors_for};
pub use node::MAX_NAME_BYTES;

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use folder::{Child, Place};
use journal::{Journal, MOST_CONTENTS};
use layout::{
    ATTIC, BLOCK_BYTES, BLOCK_SECTORS, Block, FIRST_FREE_NODE, IN_REPAIR, LOG_BLOCKS, NEEDS_CHECK, ROOT, SUPERBLOCK,
    Superblock, VolumeId, empty_block,
};
pub use maps::{BLOCKS_ASIDE, NODES_ASIDE};
use maps::Space;
use node::{ALL_RIGHTS, Contents, Kind, Node};
use store::{Change, Piece, REQUEST_BYTES, Store};

use crate::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::crc::{Crc32, crc32};
use crate::fat32::{Clock, WriteReport};
use crate::findings::Findings;
use crate::memory::{self, zeros};
use crate::name::validate;
use crate::path;
use crate::probe::{self, Content};
use crate::access::{GoingDown, Who};
use crate::{
    Access, FileCount, FileSystem, FsError, Health, Listing, Metadata, Reach, Rights, Timestamp, VolumeInfo, VolumeKind,
    WriteMode,
};

/// The most bytes one piece of a record is about.
const PIECE_BYTES: u64 = 1 << 30;

/// The rules of the journal that a test can switch off, to show that the
/// tests notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// A record has the sums of the contents that were written for it.
    SumsOfContents,
    /// A record only counts if the sums of its blocks are right.
    SumsOfImages,
    /// Blocks that were set free wait until the log was emptied.
    Waiting,
    /// A session begins with a new epoch.
    NewEpoch,
    /// Contents that the log has sums of are not changed in place.
    InPlace,
    /// Records that a failed flush may have lost are written once more before
    /// their blocks go to their places.
    Mending,
    /// What is left of the old records cannot follow the one that mends the log.
    Clearing,
    /// The first block of the log is cleared when an epoch begins.
    FirstBlock,
}

/// Whether a test has switched this rule off.
#[cfg(not(test))]
const fn broken(_: Rule) -> bool {
    false
}

#[cfg(test)]
fn broken(rule: Rule) -> bool {
    tests::BROKEN.get() == Some(rule)
}

/// A block of the volume by its number, and what has to be in it.
type NumberedBlock = (u32, Box<Block>);

/// A mounted DuffFS volume.
pub struct Duff<D: BlockDevice> {
    store: Store<D>,
    journal: Journal,
    space: Space,
    clock: Clock,
    label: String,
    /// What every change is refused with, if the volume can only be read.
    read_only: Option<FsError>,
    /// Whether nothing at all may be written, not even what the journal has.
    frozen: bool,
    replayed: u32,
    /// The superblock that is damaged, and what has to be there.
    superblock_waits: Option<NumberedBlock>,
    superblock_restored: bool,
    /// Whether there may be something in the attic.
    attic_waits: bool,
    /// Where the contents of the file are that was used last.
    last_file: Option<(u32, Contents)>,
    /// Whose new things are, if not those of the owner of their folder.
    maker: Option<u32>,
    /// The blocks of folders that the disk could not read when they were last asked for.
    unread: BTreeSet<u32>,
    /// Whether the next repair may leave out files if there is no room without that.
    may_leave_out: bool,
}

impl<D: BlockDevice> Duff<D> {
    /// Mounts the DuffFS volume on `device`.
    ///
    /// The changes that a power cut has left in the journal are completed, and
    /// if one of the two superblocks is damaged it is written anew from the
    /// other one. If the disk cannot be written to, the volume can be read all
    /// the same. So can a volume with damage, as far as it goes, but for one
    /// without a superblock.
    ///
    /// Without the memory for it nothing was written: another attempt finds what this
    /// one has found.
    pub fn mount(mut device: D, clock: Clock) -> Result<Self, FsError> {
        let (superblock, damaged) = read_superblock(&mut device)?;
        let mut store = Store::new(device, VolumeId(superblock.id), superblock.layout);
        let opened = journal::open(&mut store)?;
        let mut volume = Self {
            store,
            journal: opened.journal,
            space: Space::default(),
            clock,
            label: superblock.label.clone(),
            read_only: None,
            frozen: false,
            replayed: opened.replayed,
            superblock_waits: damaged,
            superblock_restored: false,
            attic_waits: true,
            last_file: None,
            maker: None,
            unread: BTreeSet::new(),
            may_leave_out: false,
        };
        if superblock.only_to_read {
            volume.freeze(FsError::Unsupported("made by a newer version of DuffOS, it can only be read"));
        } else if let Some(why) = opened.unsure {
            volume.freeze(why);
        }
        if volume.needs_check() {
            volume.read_only.get_or_insert(FsError::Corrupt("the volume needs a check"));
        }

        let sound = volume.look_around();
        match sound {
            // A disk that cannot read what is there needs a copy and no writes.
            Err(FsError::Disk(_)) => volume.freeze(FsError::Corrupt("a part of the volume cannot be read")),
            // Then nobody knows what is free, or what is damaged.
            Err(FsError::NoMemory) => return Err(FsError::NoMemory),
            _ => drop(volume.noted(sound)),
        }
        if !volume.frozen {
            let _ = volume.restore_superblock();
            // Where this fails the blocks stay in memory, and every change
            // begins with another attempt.
            while volume.journal.has_work() && volume.empty_log().is_ok() {}
            if volume.read_only.is_none() {
                let emptied = volume.empty_attic();
                let _ = volume.noted(emptied);
            }
        }
        Ok(volume)
    }

    /// Writes a damaged superblock anew.
    fn restore_superblock(&mut self) -> Result<(), FsError> {
        if let Some((number, block)) = &self.superblock_waits {
            self.store.write_blocks(*number, &block[..])?;
            self.superblock_waits = None;
            self.superblock_restored = true;
        }
        Ok(())
    }

    /// Reads what has to be right for anything to work.
    fn look_around(&mut self) -> Result<(), FsError> {
        let none = Change::default();
        let maps = self.count_free();
        if maps == Err(FsError::NoMemory) {
            // Whatever else is wrong, nobody has counted what is free.
            return maps;
        }
        self.node(&none, ROOT)?;
        self.node(&none, ATTIC)?;
        maps
    }

    /// How many changes were completed from the journal when the volume was
    /// mounted: more than none if it was not unmounted before.
    pub fn replayed(&self) -> u32 {
        self.replayed
    }

    /// Whether damage was found, now or at an earlier time, and not repaired.
    pub fn needs_check(&self) -> bool {
        self.journal.flags & (NEEDS_CHECK | IN_REPAIR) != 0
    }

    /// Why nothing can be changed on the volume before it was repaired
    /// ([`Self::check`]), if that is so.
    pub fn wants_repair(&self) -> Option<&'static str> {
        match self.read_only {
            Some(FsError::Corrupt(why)) => Some(why),
            _ => None,
        }
    }

    /// Whether a newer version of DuffOS has made the volume, which this one can
    /// read but neither change nor repair.
    pub fn is_newer(&self) -> bool {
        matches!(self.read_only, Some(FsError::Unsupported(_)))
    }

    /// Whether a repair was begun and not finished, because the power went or the
    /// disk took no more writes. Whoever asked for it wants the rest of it too.
    pub fn is_in_repair(&self) -> bool {
        self.journal.flags & IN_REPAIR != 0
    }

    /// Whether one of the two superblocks was damaged and was written anew from
    /// the other one.
    pub fn superblock_restored(&self) -> bool {
        self.superblock_restored
    }

    /// Gives the device back without unmounting.
    pub fn into_device(self) -> D {
        self.store.into_device()
    }

    /// Nothing is written to the volume any more.
    fn freeze(&mut self, why: FsError) {
        self.read_only.get_or_insert(why);
        self.frozen = true;
    }

    /// Passes a result on. If it says that something is damaged, the volume can
    /// only be read from now on, and says on the disk that it needs a check.
    fn noted<T>(&mut self, result: Result<T, FsError>) -> Result<T, FsError> {
        if let Err(why) = &result {
            self.note(*why);
        }
        result
    }

    /// The same for something that was wrong while the rest could be done.
    fn note(&mut self, why: FsError) {
        match why {
            FsError::Corrupt(_) => {
                self.read_only.get_or_insert(why);
                if !self.needs_check() && !self.frozen {
                    self.journal.mark_damaged();
                    // If the disk refuses, `settle` tries again.
                    while self.journal.has_work() && self.empty_log().is_ok() {}
                }
            }
            FsError::NoMemory => self.give_memory_back(),
            _ => {}
        }
    }

    /// There was no memory for something. What is only in memory to save time goes,
    /// and what waits there for its place on the disk is brought to it: that can be
    /// nearly as much as the log is long.
    fn give_memory_back(&mut self) {
        self.last_file = None;
        if self.store.is_any_away() {
            // Should it fail, those blocks stay, and are still to be written.
            let _ = self.empty_log();
        }
        self.store.make_room(0);
    }

    // --- Paths --------------------------------------------------------------

    /// Follows a normalized absolute path. Also says where the last component
    /// is entered, for all but the root.
    fn resolve(&mut self, normalized: &str) -> Result<(Node, Option<Place>), FsError> {
        let none = Change::default();
        let mut node = self.node(&none, ROOT)?;
        let mut place = None;
        for component in path::components(normalized) {
            if !node.is_folder() {
                return Err(FsError::NotAFolder);
            }
            let (found, next) = self.find(&none, &node, component)?.ok_or(FsError::NotFound)?;
            (node, place) = (next, Some(found));
        }
        Ok((node, place))
    }

    fn resolve_file(&mut self, path: &str) -> Result<Node, FsError> {
        let (node, _) = self.resolve(&path::normalize(path::ROOT, path))?;
        if node.is_folder() { Err(FsError::IsAFolder) } else { Ok(node) }
    }

    fn resolve_folder(&mut self, normalized: &str) -> Result<Node, FsError> {
        let (node, _) = self.resolve(normalized)?;
        if node.is_folder() { Ok(node) } else { Err(FsError::NotAFolder) }
    }

    /// The folder that the last component of a path is in, and what that
    /// component leads to.
    fn locate<'p>(&mut self, normalized: &'p str) -> Result<(Node, &'p str, Option<Child>), FsError> {
        let name = path::file_name(normalized).ok_or(FsError::RootFolder)?;
        let folder = self.resolve_folder(path::parent(normalized))?;
        let found = self.find(&Change::default(), &folder, name)?;
        Ok((folder, name, found))
    }

    // --- Contents -----------------------------------------------------------

    /// Where the contents of a file are. They are remembered, for a file is
    /// read and written in many pieces.
    fn take_contents(&mut self, node: &Node) -> Result<Contents, FsError> {
        match self.last_file.take() {
            Some((number, contents)) if number == node.number => Ok(contents),
            _ => self.contents(&Change::default(), node),
        }
    }

    /// Adds `data` at the end of the contents of a file that is being changed.
    fn add_data(
        &mut self,
        change: &mut Change,
        node: &mut Node,
        contents: &mut Contents,
        data: &[u8],
    ) -> Result<(), FsError> {
        let old = node.size;
        let from = self.lengthen(change, node, contents, old + data.len() as u64)?;
        self.write_contents(change, contents, old, data)?;
        self.store_contents(change, node, contents, from)
    }

    /// Gives a file the blocks it takes to be `size` bytes long, which is more than it is.
    /// Returns the first of the runs that are not what they were. What is in the new
    /// blocks is for the caller to write.
    fn lengthen(
        &mut self,
        change: &mut Change,
        node: &mut Node,
        contents: &mut Contents,
        size: u64,
    ) -> Result<usize, FsError> {
        let goes_on_in_a_block = !node.size.is_multiple_of(BLOCK_BYTES as u64);
        if goes_on_in_a_block && self.journal.needs_rest_of(node.number) && !broken(Rule::InPlace) {
            self.empty_log()?;
        }
        node.size = size;
        // More than there are at all would have more than can be numbered.
        let all = u32::try_from(size.div_ceil(BLOCK_BYTES as u64)).ok();
        let all = all.filter(|all| *all <= self.store.layout.blocks).ok_or(FsError::NoSpace)?;
        let needed = all - contents.blocks();
        let mut from = contents.runs.len();
        for (start, blocks) in self.allocate(change, contents.goal(), needed)? {
            from = from.min(contents.push(start, blocks)?);
        }
        Ok(from)
    }

    /// Writes contents of a file from `offset` on to the blocks they have, where nothing
    /// counts yet.
    fn write_contents(
        &mut self,
        change: &mut Change,
        contents: &Contents,
        offset: u64,
        data: &[u8],
    ) -> Result<(), FsError> {
        let mut left = data;
        for (place, bytes) in contents.places(offset, data.len() as u64) {
            let (part, rest) = left.split_at(bytes as usize);
            for (index, part) in part.chunks(PIECE_BYTES as usize).enumerate() {
                let place = place + index as u64 * PIECE_BYTES;
                self.write_new(place, part)?;
                memory::push(&mut change.pieces, Piece { place, bytes: part.len() as u32, sum: crc32(part) })?;
            }
            left = rest;
        }
        change.contents += data.len() as u64;
        Ok(())
    }

    /// The same with `bytes` zeros. There can be as many of them as the volume has room for,
    /// and nobody wants to read them all once more after a power cut: beyond
    /// [`MOST_CONTENTS`] they have no sum, and [`Self::commit`] brings them to the medium
    /// first.
    fn write_zeros(
        &mut self,
        change: &mut Change,
        contents: &Contents,
        offset: u64,
        bytes: u64,
    ) -> Result<(), FsError> {
        let zeros = zeros(bytes.min(REQUEST_BYTES as u64) as usize)?;
        let has_sums = bytes <= MOST_CONTENTS;
        for (place, bytes) in contents.places(offset, bytes) {
            let mut sum = Crc32::new();
            let (mut at, end) = (place, place + bytes);
            while at < end {
                // From the second request on they begin with a block.
                let length = (REQUEST_BYTES as u64 - at % BLOCK_BYTES as u64).min(end - at);
                self.write_new(at, &zeros[..length as usize])?;
                if has_sums {
                    sum.add(&zeros[..length as usize]);
                }
                at += length;
            }
            if has_sums {
                memory::push(&mut change.pieces, Piece { place, bytes: bytes as u32, sum: sum.value() })?;
            }
        }
        change.contents += bytes;
        Ok(())
    }

    /// Writes `data` over what is in a file at `offset`, up to the end of its last block at
    /// the most. Other blocks take the place of those with these bytes, with what else is
    /// in them, and the old ones are given back.
    fn write_inside(
        &mut self,
        change: &mut Change,
        node: &mut Node,
        contents: &mut Contents,
        offset: u64,
        data: &[u8],
    ) -> Result<(), FsError> {
        const BLOCK: u64 = BLOCK_BYTES as u64;
        let old_size = node.size;
        let end = offset + data.len() as u64;
        node.size = old_size.max(end);
        let first = (offset / BLOCK) as u32;
        let count = end.div_ceil(BLOCK) as u32 - first;
        // Behind the block in front of them, if it is free there.
        let goal = offset.checked_sub(BLOCK).and_then(|in_front| contents.places(in_front, 1).next());
        let new = self.allocate(change, goal.map(|(place, _)| (place / BLOCK) as u32 + 1), count)?;
        let (runs, changed) = contents.exchange(first, &new)?;
        let old = Contents { runs, extent_blocks: Vec::new() };

        let mut at = first as u64 * BLOCK;
        // What counts in these blocks.
        let stop = (end.next_multiple_of(BLOCK)).min(node.size);
        while at < stop {
            let whole = if at >= offset { end.saturating_sub(at) / BLOCK * BLOCK } else { 0 };
            if whole > 0 && stop - at > REQUEST_BYTES as u64 {
                let from = (at - offset) as usize;
                self.write_contents(change, contents, at, &data[from..from + whole as usize])?;
                at += whole;
                continue;
            }
            // Put together in memory: all that is left, or up to where whole blocks of
            // `data` begin.
            let length = if stop - at > REQUEST_BYTES as u64 { BLOCK } else { stop - at };
            let mut around = zeros(length as usize)?;
            let there = |from: u64, to: u64| {
                let (from, to) = (from.max(at), to.min(at + length));
                (from < to).then_some((from, to))
            };
            for (from, to) in [there(0, offset), there(end, old_size)].into_iter().flatten() {
                self.read_contents(&old, from, &mut around[(from - at) as usize..(to - at) as usize])?;
            }
            if let Some((from, to)) = there(offset, end) {
                around[(from - at) as usize..(to - at) as usize]
                    .copy_from_slice(&data[(from - offset) as usize..(to - offset) as usize]);
            }
            self.write_contents(change, contents, at, &around)?;
            at += length;
        }
        self.release_part(change, node, old)?;
        self.store_runs(change, node, contents, changed)
    }

    /// Reads contents that are all there.
    fn read_contents(&mut self, contents: &Contents, offset: u64, buffer: &mut [u8]) -> Result<(), FsError> {
        let mut left = buffer;
        for (place, bytes) in contents.places(offset, left.len() as u64) {
            let (part, rest) = left.split_at_mut(bytes as usize);
            self.store.read_bytes(place, part)?;
            left = rest;
        }
        Ok(())
    }

    /// Writes contents to where nothing counts yet: to free blocks, or behind
    /// the end of a file. Whole blocks are written, with zeros at the end; what
    /// counts already in front of `data`, in the same sector of the disk, is
    /// written again as it is.
    fn write_new(&mut self, mut place: u64, mut data: &[u8]) -> Result<(), FsError> {
        while !data.is_empty() {
            let in_front = (place % self.store.unit() as u64) as usize;
            let in_block = (place % BLOCK_BYTES as u64) as usize;
            let whole = data.len() / BLOCK_BYTES * BLOCK_BYTES;
            let written = if in_block == 0 && whole > 0 && (whole == data.len() || data.len() > REQUEST_BYTES) {
                self.store.write_sectors(place / SECTOR_SIZE as u64, &data[..whole])?;
                whole
            } else {
                let written = data.len().min(REQUEST_BYTES - in_block);
                // From the beginning of the sector to the end of the block.
                let length = (in_block + written).next_multiple_of(BLOCK_BYTES) - in_block + in_front;
                let mut around = zeros(length)?;
                if in_front > 0 {
                    self.store.read_bytes(place - in_front as u64, &mut around[..in_front])?;
                }
                around[in_front..in_front + written].copy_from_slice(&data[..written]);
                self.store.write_sectors((place - in_front as u64) / SECTOR_SIZE as u64, &around)?;
                written
            };
            place += written as u64;
            data = &data[written..];
        }
        Ok(())
    }

    // --- Changes ------------------------------------------------------------

    fn now(&self) -> i64 {
        layout::seconds((self.clock)())
    }

    /// A node that was not in use, for something new in `folder`. It gets the
    /// mode of the folder, and the owner too if nobody has said another one.
    fn new_node(&mut self, change: &mut Change, kind: Kind, folder: &Node, name: &str) -> Result<Node, FsError> {
        let number = self.take_node(change)?;
        let access = Access { owner: self.maker.unwrap_or(folder.access.owner), ..folder.access };
        let mut node = Node::new(number, kind, folder.number, name, access, self.now());
        node.generation = self.journal.moment();
        Ok(node)
    }

    /// Whatever is left in the attic is not worth an error of the operation
    /// that put it there: the file is gone, and its blocks follow later.
    fn finish_removal(&mut self) {
        if self.attic_waits {
            let emptied = self.empty_attic();
            let _ = self.noted(emptied);
        }
    }

    fn do_write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        if normalized == path::ROOT {
            return Err(FsError::IsAFolder);
        }
        let (folder, name, found) = self.locate(&normalized)?;
        match &found {
            Some((_, node)) if node.is_folder() => return Err(FsError::IsAFolder),
            Some(_) => {}
            None => check_name(name)?,
        }
        self.begin()?;

        let mut change = Change::default();
        let (mut node, mut contents) = match found {
            None => {
                let node = self.new_node(&mut change, Kind::File, &folder, name)?;
                self.enter(&mut change, folder.number, &node)?;
                (node, Contents::default())
            }
            Some((_, node)) if mode == WriteMode::Append => {
                let contents = self.take_contents(&node)?;
                (node, contents)
            }
            Some((place, mut old)) => {
                if self.clear(&mut change, &mut old)? {
                    (old, Contents::default())
                } else {
                    // The old contents go by way of the attic, and take their
                    // node along. Another one gets the name.
                    let mut node = self.new_node(&mut change, Kind::File, &folder, &old.name)?;
                    (node.access, node.made) = (old.access, old.made);
                    self.change_entry(&mut change, place, &node)?;
                    self.release(&mut change, &old)?;
                    (node, Contents::default())
                }
            }
        };
        node.changed = self.now();
        self.add_data(&mut change, &mut node, &mut contents, data)?;
        self.commit(change, Some(node.number))?;
        self.last_file = Some((node.number, contents));
        self.finish_removal();
        Ok(())
    }

    fn do_create_dir(&mut self, path: &str) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        if normalized == path::ROOT {
            return Err(FsError::AlreadyExists);
        }
        let (folder, name, found) = self.locate(&normalized)?;
        if found.is_some() {
            return Err(FsError::AlreadyExists);
        }
        check_name(name)?;
        self.begin()?;

        let mut change = Change::default();
        let node = self.new_node(&mut change, Kind::Folder, &folder, name)?;
        self.store_node(&mut change, &node)?;
        self.enter(&mut change, folder.number, &node)?;
        self.commit(change, None)
    }

    fn do_remove(&mut self, path: &str) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        let (_, _, found) = self.locate(&normalized)?;
        let (place, node) = found.ok_or(FsError::NotFound)?;
        if node.is_folder() && self.first_in(node.number)?.is_some() {
            return Err(FsError::FolderNotEmpty);
        }
        self.begin()?;

        let mut change = Change { takes_all: true, ..Change::default() };
        self.leave(&mut change, place)?;
        self.release(&mut change, &node)?;
        self.commit(change, None)?;
        self.finish_removal();
        Ok(())
    }

    /// `replacing` says whether a file that is at `to` may go for it.
    fn do_rename(&mut self, from: &str, to: &str, replacing: bool) -> Result<(), FsError> {
        let from = path::normalize(path::ROOT, from);
        let to = path::normalize(path::ROOT, to);
        if from == path::ROOT || to == path::ROOT {
            return Err(FsError::RootFolder);
        }
        let (source, _, found) = self.locate(&from)?;
        let (place, mut node) = found.ok_or(FsError::NotFound)?;
        let (target, name, taken) = self.locate(&to)?;
        check_name(name)?;
        let old = match taken {
            // Its own name in another spelling is not taken.
            Some((_, found)) if found.number == node.number => {
                if found.name == name {
                    return Ok(());
                }
                None
            }
            Some((_, found)) if !replacing || found.is_folder() || node.is_folder() => {
                return Err(FsError::AlreadyExists);
            }
            taken => taken,
        };
        if node.is_folder() && self.is_inside(&target, node.number, &to)? {
            return Err(FsError::IntoItself);
        }
        self.begin()?;

        let mut change = Change::default();
        node.parent = target.number;
        match old {
            Some((old_place, old)) => {
                // The name stays as it is, and so does all that belongs to it
                // rather than to the contents.
                node.name.clone_from(&old.name);
                (node.access, node.made) = (old.access, old.made);
                self.leave(&mut change, place)?;
                self.change_entry(&mut change, old_place, &node)?;
                self.store_node(&mut change, &node)?;
                self.release(&mut change, &old)?;
            }
            None => {
                node.name = name.into();
                self.store_node(&mut change, &node)?;
                if source.number == target.number {
                    self.change_entry(&mut change, place, &node)?;
                } else {
                    self.leave(&mut change, place)?;
                    self.enter(&mut change, target.number, &node)?;
                }
            }
        }
        self.commit(change, None)?;
        self.finish_removal();
        Ok(())
    }

    /// Whether the folder that `path` is in is the one with the number `outer`
    /// or somewhere in it.
    fn is_inside(&mut self, folder: &Node, outer: u32, path: &str) -> Result<bool, FsError> {
        let none = Change::default();
        let mut node = folder.clone();
        // One step up for each component leads to the root.
        for _ in path::components(path) {
            if node.number == outer {
                return Ok(true);
            }
            node = self.node(&none, node.parent)?;
        }
        Ok(false)
    }

    fn do_create_contiguous(&mut self, path: &str, bytes: u32) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        if normalized == path::ROOT {
            return Err(FsError::AlreadyExists);
        }
        let (folder, name, found) = self.locate(&normalized)?;
        if found.is_some() {
            return Err(FsError::AlreadyExists);
        }
        check_name(name)?;
        self.begin()?;

        let mut change = Change::default();
        let mut node = self.new_node(&mut change, Kind::File, &folder, name)?;
        self.enter(&mut change, folder.number, &node)?;
        let mut contents = Contents::default();
        node.size = bytes as u64;
        if bytes > 0 {
            let blocks = bytes.div_ceil(BLOCK_BYTES as u32);
            let (start, _) = self.allocate_in_one_piece(&mut change, blocks)?;
            contents.push(start, blocks)?;
            let zeros = zeros(REQUEST_BYTES)?;
            let mut sum = Crc32::new();
            for first in (0..blocks).step_by(REQUEST_BYTES / BLOCK_BYTES) {
                let length = (bytes - first * BLOCK_BYTES as u32).min(REQUEST_BYTES as u32) as usize;
                self.store.write_blocks(start + first, &zeros[..length.next_multiple_of(BLOCK_BYTES)])?;
                sum.add(&zeros[..length]);
            }
            memory::push(&mut change.pieces, Piece { place: start as u64 * BLOCK_BYTES as u64, bytes, sum: sum.value() })?;
            change.contents = bytes as u64;
        }
        self.store_contents(&mut change, &mut node, &mut contents, 0)?;
        self.commit(change, Some(node.number))
    }

    fn do_overwrite(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<(), FsError> {
        let node = self.resolve_file(path)?;
        if offset.checked_add(data.len() as u64).is_none_or(|end| end > node.size) {
            return Err(FsError::BeyondEnd);
        }
        if data.is_empty() {
            return Ok(());
        }
        if let Some(refusal) = self.read_only {
            return Err(refusal);
        }
        self.forget_sums(node.number)?;
        let contents = self.take_contents(&node)?;
        // The data and what is around it. This is what no journal is kept of: from the
        // first write on nothing may be missing but the disk.
        let mut around = zeros((data.len() + 2 * SECTOR_SIZE).min(REQUEST_BYTES))?;
        let mut left = data;
        for (place, bytes) in contents.places(offset, data.len() as u64) {
            let (part, rest) = left.split_at(bytes as usize);
            self.write_over(place, part, &mut around)?;
            left = rest;
        }
        self.last_file = Some((node.number, contents));
        Ok(())
    }

    fn do_write_near(&mut self, path: &str, offset: u64, data: &[u8], most_gap: u64) -> Result<(), FsError> {
        let mut node = self.resolve_file(path)?;
        if data.is_empty() {
            return Ok(());
        }
        if offset.saturating_sub(node.size) > most_gap {
            return Err(FsError::BeyondEnd);
        }
        let end = offset.checked_add(data.len() as u64).ok_or(FsError::NoSpace)?;
        self.begin()?;
        let mut change = Change::default();
        let mut contents = self.take_contents(&node)?;
        node.changed = self.now();
        let mut left = data;
        if offset < node.size {
            // The end of a file is hardly ever the end of a block.
            let inside = (contents.blocks() as u64 * BLOCK_BYTES as u64 - offset).min(data.len() as u64);
            let (part, rest) = data.split_at(inside as usize);
            self.write_inside(&mut change, &mut node, &mut contents, offset, part)?;
            left = rest;
        }
        if !left.is_empty() {
            let old = node.size;
            let from = self.lengthen(&mut change, &mut node, &mut contents, end)?;
            let gap = offset.saturating_sub(old);
            self.write_zeros(&mut change, &contents, old, gap)?;
            self.write_contents(&mut change, &contents, old + gap, left)?;
            self.store_contents(&mut change, &mut node, &mut contents, from)?;
        }
        self.commit(change, Some(node.number))?;
        self.last_file = Some((node.number, contents));
        self.finish_removal();
        Ok(())
    }

    fn do_set_len(&mut self, path: &str, size: u64) -> Result<(), FsError> {
        let mut node = self.resolve_file(path)?;
        if size == node.size {
            return Ok(());
        }
        self.begin()?;
        let is_cut = size < node.size && !size.is_multiple_of(BLOCK_BYTES as u64);
        let mut change = Change { takes_all: size < node.size, ..Change::default() };
        let mut contents = self.take_contents(&node)?;
        node.changed = self.now();
        if size < node.size {
            node.size = size;
            let cut_off = contents.split_off(size.div_ceil(BLOCK_BYTES as u64) as u32)?;
            self.release_part(&mut change, &node, cut_off)?;
            let last = contents.runs.len().saturating_sub(1);
            self.store_contents(&mut change, &mut node, &mut contents, last)?;
        } else {
            let old = node.size;
            let from = self.lengthen(&mut change, &mut node, &mut contents, size)?;
            self.write_zeros(&mut change, &contents, old, size - old)?;
            self.store_contents(&mut change, &mut node, &mut contents, from)?;
        }
        self.commit(change, Some(node.number))?;
        if is_cut {
            self.journal.has_cut(node.number);
        }
        self.last_file = Some((node.number, contents));
        self.finish_removal();
        Ok(())
    }

    fn do_set_modified(&mut self, path: &str, time: Timestamp) -> Result<(), FsError> {
        let (mut node, place) = self.resolve(&path::normalize(path::ROOT, path))?;
        if place.is_none() {
            return Err(FsError::RootFolder);
        }
        self.begin()?;
        let mut change = Change::default();
        node.changed = layout::seconds(time);
        self.store_node(&mut change, &node)?;
        self.commit(change, None)
    }

    /// Changes bytes where they are, and nothing else in the sectors they are
    /// in. `room` is for putting together what is written: for all of it, or for as
    /// much as goes to the disk with one request.
    fn write_over(&mut self, mut place: u64, mut data: &[u8], room: &mut [u8]) -> Result<(), BlockError> {
        const SECTOR: u64 = SECTOR_SIZE as u64;
        while !data.is_empty() {
            let in_front = (place % SECTOR) as usize;
            let whole = data.len() / SECTOR_SIZE * SECTOR_SIZE;
            let written = if in_front == 0 && whole > 0 && (whole == data.len() || data.len() > REQUEST_BYTES) {
                self.store.write_sectors(place / SECTOR, &data[..whole])?;
                whole
            } else {
                let written = data.len().min(REQUEST_BYTES - in_front);
                let end = in_front + written;
                let around = &mut room[..end.next_multiple_of(SECTOR_SIZE)];
                let start = place / SECTOR;
                // The first and the last sector may have bytes that stay.
                if in_front > 0 {
                    self.store.read_sectors(start, &mut around[..SECTOR_SIZE])?;
                }
                let last = around.len() - SECTOR_SIZE;
                if end < around.len() && (last > 0 || in_front == 0) {
                    self.store.read_sectors(start + (last / SECTOR_SIZE) as u64, &mut around[last..])?;
                }
                around[in_front..end].copy_from_slice(&data[..written]);
                self.store.write_sectors(start, around)?;
                written
            };
            place += written as u64;
            data = &data[written..];
        }
        Ok(())
    }

    /// Makes sure that the log has no sum of the contents of a file, which are
    /// about to be changed where they are.
    fn forget_sums(&mut self, node: u32) -> Result<(), FsError> {
        if self.journal.may_know(node) && !broken(Rule::InPlace) { self.empty_log() } else { Ok(()) }
    }

    fn do_runs(&mut self, path: &str) -> Result<Vec<(u64, u32)>, FsError> {
        /// Blocks of one run, so that the number of sectors has 32 bits.
        const MOST: u64 = 1 << 28;
        let node = self.resolve_file(path)?;
        // Whoever asks where a file is may write there, past this driver.
        self.forget_sums(node.number)?;
        let contents = self.take_contents(&node)?;
        let mut runs = Vec::new();
        for (place, bytes) in contents.places(0, node.size) {
            let mut lba = place / SECTOR_SIZE as u64;
            let mut left = bytes.div_ceil(SECTOR_SIZE as u64);
            while left > 0 {
                let sectors = left.min(MOST * BLOCK_SECTORS);
                memory::push(&mut runs, (lba, sectors as u32))?;
                lba += sectors;
                left -= sectors;
            }
        }
        self.last_file = Some((node.number, contents));
        Ok(runs)
    }

    fn do_read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        let node = self.resolve_file(path)?;
        if offset >= node.size || buffer.is_empty() {
            return Ok(0);
        }
        let length = (buffer.len() as u64).min(node.size - offset);
        let contents = self.take_contents(&node)?;
        self.read_contents(&contents, offset, &mut buffer[..length as usize])?;
        self.last_file = Some((node.number, contents));
        Ok(length as usize)
    }

    fn do_real_name(&mut self, path: &str) -> Result<String, FsError> {
        let none = Change::default();
        let mut real = String::new();
        let mut node = self.node(&none, ROOT)?;
        for component in path::components(&path::normalize(path::ROOT, path)) {
            if !node.is_folder() {
                return Err(FsError::NotAFolder);
            }
            (_, node) = self.find(&none, &node, component)?.ok_or(FsError::NotFound)?;
            real.push(path::SEPARATOR);
            real.push_str(&node.name);
        }
        Ok(if real.is_empty() { path::ROOT.into() } else { real })
    }

    fn do_set_access(&mut self, path: &str, access: Access) -> Result<(), FsError> {
        let (mut node, _) = self.resolve(&path::normalize(path::ROOT, path))?;
        self.begin()?;
        let mut change = Change::default();
        node.access = Access { mode: access.mode & ALL_RIGHTS, ..access };
        self.store_node(&mut change, &node)?;
        self.commit(change, None)
    }

    fn do_rights(&mut self, path: &str, who: &Who<'_>) -> Result<Reach, FsError> {
        let normalized = path::normalize(path::ROOT, path);
        let way = who.on_the_way(&normalized);
        let count = path::components(&normalized).count();
        let none = Change::default();
        let mut node = self.node(&none, ROOT)?;
        let mut folder = way.may(0, node.access);
        for (depth, component) in path::components(&normalized).enumerate() {
            if !node.is_folder() {
                return Err(FsError::NotAFolder);
            }
            folder = way.may(depth, node.access);
            if !folder.read {
                // Nor does he learn whether there is something of that name.
                let closed = Rights { write: false, ..folder };
                return Ok(Reach { folder: closed, thing: Some(closed) });
            }
            node = match self.find(&none, &node, component)? {
                Some((_, node)) => node,
                None if depth + 1 == count => return Ok(Reach { folder, thing: None }),
                None => return Err(FsError::NotFound),
            };
        }
        Ok(Reach { folder, thing: Some(way.may(count, node.access)) })
    }

    fn do_closed_in(&mut self, path: &str, who: &Who<'_>) -> Result<Option<Rights>, FsError> {
        let normalized = path::normalize(path::ROOT, path);
        let (top, _) = self.resolve(&normalized)?;
        if !top.is_folder() {
            return Ok(None);
        }
        let none = Change::default();
        let mut pending = memory::filled((top.number, GoingDown::at(who, &normalized)), 1)?;
        // This comes to an end on a damaged volume too: something is in the folder that its
        // node names, and in no other.
        while let Some((number, way)) = pending.pop() {
            let folder = self.node(&none, number)?;
            let mut closed = None;
            let missing = self.each_child(&folder, 0, |child| {
                let way = way.step(&child.name);
                let rights = way.may(child.access);
                if !rights.read {
                    closed.get_or_insert(rights);
                } else if child.is_folder() {
                    memory::push(&mut pending, (child.number, way))?;
                }
                Ok(())
            })?;
            if closed.is_some() {
                return Ok(closed);
            }
            match missing {
                // On a volume with damage nothing is moved, and what is lost is not copied.
                Some(FsError::Corrupt(_)) if self.needs_check() => {}
                Some(why) => return Err(why),
                None => {}
            }
        }
        Ok(None)
    }

    fn do_settle(&mut self) -> Result<(), FsError> {
        if self.frozen {
            return Ok(());
        }
        self.finish_removal();
        while self.journal.has_work() {
            self.empty_log()?;
        }
        if self.store.is_unsynced() {
            self.flush()?;
        }
        Ok(())
    }
}

/// Reads the superblock, or its copy where the first one is damaged, or the
/// disk cannot read it. Also returns the number of the one that is to be
/// written anew, and what has to be there: all that the other one has, also what
/// this driver does not know of. A disk that takes that may have put a good
/// sector in the place of the one it could not read.
fn read_superblock<D: BlockDevice>(device: &mut D) -> Result<(Superblock, Option<NumberedBlock>), FsError> {
    let room = device.sector_count() / BLOCK_SECTORS;
    // The least a volume has: its fixed blocks, the log, one block of each map
    // and of nodes, and the block of the attic.
    if room < LOG_BLOCKS.start as u64 {
        return Err(FsError::Unsupported("too small for a DuffFS volume"));
    }
    let mut block = empty_block()?;
    let read = device.read(0, &mut block[..]).map_err(FsError::from);
    match read.and_then(|()| Superblock::parse(&block, SUPERBLOCK, room)) {
        Err(FsError::Corrupt(_) | FsError::Disk(BlockError::DeviceError)) => {}
        Err(error) => return Err(error),
        Ok(superblock) => {
            let last = superblock.layout.blocks - 1;
            // If the disk cannot read the copy there is nothing to be done.
            let mut copy = empty_block()?;
            let is_damaged = device.read(last as u64 * BLOCK_SECTORS, &mut copy[..]).is_ok()
                && Superblock::parse(&copy, last, room).as_ref() != Ok(&superblock);
            VolumeId(superblock.id).seal(last, &mut block[..]);
            return Ok((superblock, is_damaged.then_some((last, block))));
        }
    }
    // Something else may have been put here since.
    let last = u32::try_from(room - 1).map_err(|_| FsError::Unsupported("no DuffFS volume"))?;
    if probe::look(device)? != Content::Duff {
        return Err(FsError::Unsupported("no DuffFS volume"));
    }
    device.read(last as u64 * BLOCK_SECTORS, &mut block[..])?;
    let copy = Superblock::parse(&block, last, room)?;
    if copy.layout.blocks - 1 != last {
        return Err(FsError::Corrupt("superblock"));
    }
    VolumeId(copy.id).seal(SUPERBLOCK, &mut block[..]);
    Ok((copy, Some((SUPERBLOCK, block))))
}

/// The name of the volume on a device and the number it was given when it was made, read without
/// opening it. `None` if there is no superblock to tell.
pub(crate) fn label_and_id_of<D: BlockDevice>(device: &mut D) -> Option<(String, [u8; 16])> {
    read_superblock(device).ok().map(|(superblock, _)| (superblock.label, superblock.id))
}

/// Checks a name for something new.
fn check_name(name: &str) -> Result<(), FsError> {
    validate(name)?;
    if name.len() > MAX_NAME_BYTES { Err(FsError::NameTooLong) } else { Ok(()) }
}

fn describe(node: &Node) -> Metadata {
    Metadata {
        name: node.name.clone(),
        is_dir: node.is_folder(),
        size: if node.is_folder() { 0 } else { node.size },
        modified: layout::timestamp(node.changed),
    }
}

impl<D: BlockDevice> FileSystem for Duff<D> {
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        let folder = self.resolve_folder(&path::normalize(path::ROOT, path));
        // Whoever asks again wants to know whether the disk can read more by now.
        self.unread.clear();
        let children = folder.and_then(|folder| self.children(&folder));
        if let Ok(Listing { missing: Some(why), .. }) = &children {
            self.note(*why);
        }
        self.noted(children.and_then(Listing::unless_empty))
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        let found = self.resolve(&path::normalize(path::ROOT, path));
        let (node, place) = self.noted(found)?;
        Ok(match place {
            Some(_) => describe(&node),
            None => Metadata { name: path::ROOT.into(), modified: None, ..describe(&node) },
        })
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        let result = self.do_read_at(path, offset, buffer);
        self.noted(result)
    }

    /// Either all of `data` is written or nothing is, also when the volume is
    /// full. To replace a file takes room for the old and the new contents at
    /// the same time.
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        let result = self.do_write(path, data, mode);
        self.noted(result)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        let result = self.do_create_dir(path);
        self.noted(result)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        let result = self.do_remove(path);
        self.noted(result)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let result = self.do_rename(from, to, false);
        self.noted(result)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let result = self.do_rename(from, to, true);
        self.noted(result)
    }

    fn sync(&mut self) -> Result<(), FsError> {
        if self.frozen {
            return Ok(());
        }
        if self.log_is_in_doubt() {
            return self.empty_log();
        }
        if self.store.is_unsynced() {
            self.flush()?;
        }
        Ok(())
    }

    fn unmount(&mut self) -> Result<(), FsError> {
        self.settle()
    }

    /// The log is empty afterwards, so that there is nothing to complete when
    /// the volume is mounted.
    fn settle(&mut self) -> Result<(), FsError> {
        self.do_settle()
    }

    fn info(&mut self) -> Result<VolumeInfo, FsError> {
        let data = self.store.layout.data_blocks();
        let most = self.store.layout.nodes - FIRST_FREE_NODE - NODES_ASIDE;
        Ok(VolumeInfo {
            label: self.label.clone(),
            total_bytes: data.len() as u64 * BLOCK_BYTES as u64,
            free_bytes: self.space.free_blocks() as u64 * BLOCK_BYTES as u64,
            cluster_bytes: BLOCK_BYTES as u32,
            files: Some(FileCount { there: most.saturating_sub(self.space.free_nodes()), most }),
        })
    }

    fn kind(&self) -> VolumeKind {
        VolumeKind::Duff
    }

    fn health(&self) -> Health {
        // Changes are refused with the error of the disk while it does not take
        // what a power cut has left in the journal.
        let stuck = self.journal.is_stuck().then_some("its disk cannot be written to");
        Health {
            read_only: match self.read_only {
                Some(FsError::Corrupt(why) | FsError::Unsupported(why)) => Some(why),
                _ => stuck,
            },
            marked: self.needs_check(),
            // Nor may what a power cut has left in the journal, if it could not
            // be completed. Whoever hears that tries again with a sync.
            unsynced: self.store.is_unsynced() || self.log_is_in_doubt() && !self.frozen,
        }
    }

    fn inspect(
        &mut self,
        repair: Option<WriteReport<'_>>,
        say: &mut dyn FnMut(u32),
    ) -> Result<Findings, FsError> {
        let is_repaired = repair.is_some();
        self.check(is_repaired, say).map(|report| Findings::Duff { report, is_repaired })
    }

    fn may_leave_out(&mut self) {
        self.may_leave_out = true;
    }

    fn was_repair_cut_off(&self) -> bool {
        self.is_in_repair()
    }

    fn overwrite(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<(), FsError> {
        let result = self.do_overwrite(path, offset, data);
        self.noted(result)
    }

    fn create_contiguous(&mut self, path: &str, bytes: u32) -> Result<(), FsError> {
        let result = self.do_create_contiguous(path, bytes);
        self.noted(result)
    }

    /// Either all of it happens or nothing does. Where bytes are changed that are there,
    /// other blocks take the place of the old ones: that takes room for both at the same
    /// time, and a file that is changed at many places comes to lie in many pieces.
    fn write_near(&mut self, path: &str, offset: u64, data: &[u8], most_gap: u64) -> Result<(), FsError> {
        let result = self.do_write_near(path, offset, data, most_gap);
        self.noted(result)
    }

    fn set_len(&mut self, path: &str, size: u64) -> Result<(), FsError> {
        let result = self.do_set_len(path, size);
        self.noted(result)
    }

    fn set_modified(&mut self, path: &str, time: Timestamp) -> Result<(), FsError> {
        let result = self.do_set_modified(path, time);
        self.noted(result)
    }

    fn runs(&mut self, path: &str) -> Result<Vec<(u64, u32)>, FsError> {
        let result = self.do_runs(path);
        self.noted(result)
    }

    fn real_name(&mut self, path: &str) -> Result<String, FsError> {
        let result = self.do_real_name(path);
        self.noted(result)
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        let found = self.resolve(&path::normalize(path::ROOT, path));
        self.noted(found).map(|(node, _)| node.access)
    }

    fn set_access(&mut self, path: &str, access: Access) -> Result<(), FsError> {
        let result = self.do_set_access(path, access);
        self.noted(result)
    }

    fn rights(&mut self, path: &str, who: &Who<'_>) -> Result<Reach, FsError> {
        let result = self.do_rights(path, who);
        self.noted(result)
    }

    fn closed_in(&mut self, path: &str, who: &Who<'_>) -> Result<Option<Rights>, FsError> {
        let result = self.do_closed_in(path, who);
        self.noted(result)
    }

    fn set_maker(&mut self, maker: Option<u32>) {
        self.maker = maker;
    }
}
