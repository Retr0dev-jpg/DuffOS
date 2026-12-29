//! FAT32 file system driver.
//!
//! Supports what DuffOS needs: listing folders, reading files, creating,
//! replacing and appending to files, creating folders and removing files and
//! empty folders, all with long file names; writing at any place of a file and
//! giving it another length; files that lie in one piece, and changing bytes
//! where they are; and making a new volume ([`format`]).
//!
//! # Consistency
//!
//! Every modifying operation leaves the volume consistent on disk when it
//! returns. FAT has no journal, so the driver orders its writes instead: an
//! interruption (power loss, disk failure) between any two of them can leak
//! clusters, but never makes two files share one and never leaves a folder
//! entry or a cluster chain pointing at free space. The rules are:
//!
//! * new clusters are recorded in the FAT on disk, as a chain nothing refers
//!   to, before a folder entry or an existing chain is pointed at them;
//! * a folder entry is cleared on disk before the clusters it names are
//!   freed, and the chain of a file that gets shorter is ended there before
//!   what followed is freed;
//! * a file's size is updated last, after its data and its chain, and first
//!   where it gets smaller.
//!
//! The volume is marked dirty before the first change and marked clean again
//! by [`FileSystem::settle`] and [`FileSystem::unmount`], so an interrupted
//! session can be recognized. [`Fat32::check`] then verifies the volume and
//! gives leaked clusters back. A session in which the disk failed a request
//! counts as interrupted too: the operation that was cut short may have
//! leaked clusters, so the volume keeps its mark and is checked the next time
//! it is mounted.
//!
//! All this is about the order in which the disk is told. One with a write
//! cache may carry the writes out in another order, and what a power cut
//! leaves of them is then a matter of luck, until [`FileSystem::sync`] has
//! emptied the cache. A cache that is emptied after every write would make a
//! disk crawl, so the driver does it in two places only:
//!
//! * between the mark and the first change: whatever the disk made of the
//!   changes, the volume says that it was being changed;
//! * where a file or folder gets another name, or a file takes the one of
//!   another, between the new name and the end of the old one. What was on the
//!   medium already is there under one name or the other, however large the
//!   folder is that was moved.
//!
//! # Robustness
//!
//! Nothing read from the disk is trusted. Cluster numbers are range-checked,
//! chain walks are bounded by the number of clusters on the volume, and
//! damaged structures produce [`FsError::Corrupt`] instead of a panic.
//!
//! A volume keeps two copies of what it cannot do without: the boot sector and
//! the FAT. [`Fat32::open`] and [`Fat32::check`] use the second one where the
//! first is damaged, and put it in its place ([`rescue`]). What has no second copy
//! [`Fat32::repair`] puts in order as far as nothing has to be guessed
//! ([`repair`]). A volume where somebody came across damage keeps its mark, so
//! that the next start looks at all of it.

pub(crate) mod bpb;
mod check;
mod dir;
mod format;
pub(crate) mod name;
mod readable;
mod repair;
mod report;
mod rescue;
mod survey;
mod table;

pub use check::CheckReport;
pub use dir::fit_in_a_folder;
pub use format::{Format, FormatError, can_format, efi_partition_bytes, format};
pub use repair::{Repair, WriteReport};
pub use rescue::Rescue;
pub use report::report_text;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use bpb::Geometry;
use dir::{DirEntry, SLOT_SIZE};
use duffos_kcore::speculation::barrier;
use readable::Damaged;
use table::{FatTable, Link};

use crate::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::findings::Findings;
use crate::memory::{push, zeros};
use crate::path;
use crate::{FileSystem, FsError, Health, Listing, Metadata, Timestamp, VolumeInfo, VolumeKind, WriteMode};

/// Bytes written with one request where many zeros have to be written.
const ZERO_BYTES: usize = 64 * 1024;

/// Files whose clusters are remembered: the one that is read and the one that is
/// written when a file is copied.
const REMEMBERED_CHAINS: usize = 2;

/// Supplies the current time for the time stamps of new and changed files.
pub type Clock = fn() -> Timestamp;

/// The device a volume is on, with a note of whether it has failed a
/// request since the volume was last known to be sound, and one of whether
/// it was written to since its cache was last emptied.
struct Watched<D> {
    inner: D,
    failed: bool,
    unsynced: bool,
}

impl<D: BlockDevice> BlockDevice for Watched<D> {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.inner.native_sector_bytes()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let result = self.inner.read(lba, buffer);
        self.failed |= result.is_err();
        result
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        // A write that failed may have been carried out in part.
        self.unsynced = true;
        let result = self.inner.write(lba, data);
        self.failed |= result.is_err();
        result
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        let result = self.inner.flush();
        self.failed |= result.is_err();
        self.unsynced &= result.is_err();
        result
    }
}

/// A folder loaded into memory.
struct Directory {
    /// The clusters that hold the folder, in order.
    clusters: Vec<u32>,
    /// Their contents, concatenated.
    raw: Vec<u8>,
    entries: Vec<DirEntry>,
    /// Index of the first never-used slot.
    end_slot: usize,
    /// The volume label entry, present in the root folder only.
    volume_label: Option<[u8; 11]>,
    /// Long-name slots that belong to no entry.
    orphans: Vec<usize>,
}

impl Directory {
    fn new(clusters: Vec<u32>, raw: Vec<u8>) -> Result<Self, FsError> {
        let scan = dir::parse(&raw)?;
        Ok(Self {
            clusters,
            raw,
            entries: scan.entries,
            end_slot: scan.end_slot,
            volume_label: scan.volume_label,
            orphans: scan.orphans,
        })
    }

    /// The same after its bytes have changed.
    fn read_again(self) -> Result<Self, FsError> {
        Self::new(self.clusters, self.raw)
    }

    /// The same up to the cluster `length`.
    fn cut_off(mut self, length: usize, cluster_bytes: usize) -> Result<Self, FsError> {
        self.clusters.truncate(length);
        self.raw.truncate(length * cluster_bytes);
        self.read_again()
    }

    fn slot_count(&self) -> usize {
        self.raw.len() / SLOT_SIZE
    }

    fn slot(&self, slot: usize) -> &[u8] {
        &self.raw[slot * SLOT_SIZE..][..SLOT_SIZE]
    }

    fn slot_mut(&mut self, slot: usize) -> &mut [u8] {
        &mut self.raw[slot * SLOT_SIZE..][..SLOT_SIZE]
    }

    fn find(&self, name: &str) -> Option<&DirEntry> {
        self.entries.iter().find(|entry| !entry.is_dot() && entry.matches(name))
    }

    fn slot_is_free(&self, slot: usize) -> bool {
        slot >= self.end_slot || self.raw[slot * SLOT_SIZE] == dir::SLOT_DELETED
    }

    /// Finds `count` consecutive free slots, from the slot `from` on.
    fn find_free_run(&self, count: usize, from: usize) -> Option<usize> {
        let mut run = 0;
        for slot in from..self.slot_count() {
            run = if self.slot_is_free(slot) { run + 1 } else { 0 };
            if run == count {
                return Some(slot + 1 - count);
            }
        }
        None
    }
}

/// The number that the volume on a device was given when it was made. `None` if it has none, or if
/// that cannot be read.
pub(crate) fn serial_of<D: BlockDevice>(device: &mut D) -> Option<u32> {
    let mut sector = [0u8; SECTOR_SIZE];
    device.read(0, &mut sector).ok()?;
    bpb::serial(&sector)
}

/// What a path leads to.
enum Node {
    Root,
    Entry(DirEntry),
}

/// A mounted FAT32 volume.
pub struct Fat32<D: BlockDevice> {
    device: Watched<D>,
    geometry: Geometry,
    fat: FatTable,
    clock: Clock,
    label: String,
    /// Number of free clusters, when known.
    free_clusters: Option<u32>,
    /// Where the search for a free cluster starts.
    next_free: u32,
    /// The boot sector the volume is to have, where the one on the disk is
    /// damaged and this one could not be put in its place yet.
    lost_boot_sector: Option<Vec<u8>>,
    /// Whether the first FAT was damaged and is not in order again: until then
    /// another one counts alone.
    lost_fat: bool,
    /// Whether the volume was not cleanly unmounted before this mount, or was
    /// damaged.
    was_dirty: bool,
    /// Whether a repair was begun that is not finished. The disk says so as well.
    in_repair: bool,
    /// Why nothing can be changed on the volume, if that is so.
    read_only: Option<&'static str>,
    /// Whether the dirty flag is currently set on disk.
    flag_set: bool,
    /// Whether another system has noted the same in the FAT ([`bpb::says_open`]).
    has_note: bool,
    /// Whether that is not certain, because the disk failed while the flag was
    /// being cleared. It has to be set once more.
    flag_unsure: bool,
    /// Whether the structure of the volume is known to be sound: it was
    /// clean when mounted, or a check found nothing wrong.
    trusted: bool,
    /// Whether somebody came across damage since then. The volume gets its mark for that
    /// too, so that the next start looks at all of it.
    has_seen_damage: bool,
    /// Whether the hints in the FSInfo sector are out of date.
    info_stale: bool,
    /// The cluster chains of the files accessed last, keyed by their first
    /// clusters, the last one at the end; [`REMEMBERED_CHAINS`] at most.
    chains: Vec<(u32, Vec<u32>)>,
    /// The files and folders, by their first cluster, that may have more names
    /// than one, and how many more: the disk failed while they were renamed or
    /// put in the place of another file. The check at the next start takes
    /// those names away. Until then, what is done to one of them must not take
    /// the contents from the others.
    in_doubt: BTreeMap<u32, u32>,
    /// The last folder of which only a part could be read.
    damaged: Option<Damaged>,
    /// The folders with entries behind their end of which it is known that nothing is missing in
    /// them ([`Self::is_elsewhere`]).
    ended: Vec<u32>,
}

impl<D: BlockDevice> Fat32<D> {
    /// Mounts the FAT32 volume on `device`. Nothing is written until the
    /// first modifying operation. A volume whose boot sector is damaged, or
    /// whose root folder cannot be read, is refused: [`Self::open`] is for
    /// those.
    pub fn mount(mut device: D, clock: Clock) -> Result<Self, FsError> {
        let mut sector = [0u8; SECTOR_SIZE];
        device.read(0, &mut sector)?;
        let geometry = bpb::parse(&sector, device.sector_count())?;
        let mut volume = Self::new(device, geometry, clock)?;
        volume.read_label()?;
        Ok(volume)
    }

    /// A volume with this geometry, of which nothing but the FSInfo sector has
    /// been read.
    fn new(mut device: D, geometry: Geometry, clock: Clock) -> Result<Self, FsError> {
        // The FSInfo hints are only believed if the volume was cleanly
        // unmounted; otherwise they may not match the FAT.
        let mut sector = [0u8; SECTOR_SIZE];
        let fat = geometry.fat_start + geometry.active_fat.unwrap_or(0) as u64 * geometry.fat_sectors;
        // What to do if that sector cannot be read is decided by those who need the FAT.
        let has_note = device.read(fat, &mut sector).is_ok() && bpb::says_open(&sector);
        let (was_dirty, in_repair) = (geometry.dirty || has_note, geometry.in_repair);
        let mut free_clusters = None;
        let mut next_free = 2;
        if let Some(info_sector) = geometry.fs_info_sector.filter(|_| !was_dirty) {
            device.read(info_sector, &mut sector)?;
            if let Some(info) = bpb::parse_fs_info(&sector, &geometry) {
                free_clusters = info.free_clusters;
                next_free = info.next_free.unwrap_or(2);
            }
        }

        Ok(Self {
            flag_set: geometry.dirty,
            has_note,
            fat: FatTable::new(&geometry),
            device: Watched {
                inner: device,
                failed: false,
                unsynced: false,
            },
            geometry,
            clock,
            label: String::new(),
            free_clusters,
            next_free,
            lost_boot_sector: None,
            lost_fat: false,
            was_dirty,
            in_repair,
            read_only: None,
            flag_unsure: false,
            trusted: !was_dirty,
            has_seen_damage: false,
            info_stale: false,
            chains: Vec::new(),
            in_doubt: BTreeMap::new(),
            damaged: None,
            ended: Vec::new(),
        })
    }

    /// Looks up the name of the volume. That takes its root folder, without
    /// which nothing on it can be told from anything else.
    fn read_label(&mut self) -> Result<(), FsError> {
        // The label entry in the root folder takes precedence over the copy
        // in the boot sector, which many tools never update.
        let root = self.load_dir(self.geometry.root_cluster)?;
        self.take_label(&root);
        Ok(())
    }

    /// The same if the disk cannot read a part of that folder: whatever else is on the volume
    /// can still be saved.
    fn read_label_left(&mut self) -> Result<(), FsError> {
        let root = self.load_readable(self.geometry.root_cluster)?.0;
        self.take_label(&root);
        Ok(())
    }

    fn take_label(&mut self, root: &Directory) {
        let label = root.volume_label.unwrap_or(self.geometry.label);
        self.label = String::from_utf8_lossy(&label).trim_end().into();
    }

    /// The name of the volume; empty if it has none.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether the volume was not cleanly unmounted before this mount, or was
    /// damaged ([`Self::open`]). Such a volume stays marked dirty until
    /// [`Self::check`] finds it sound.
    pub fn was_dirty(&self) -> bool {
        self.was_dirty
    }

    /// Whether the volume is marked on the disk as needing a check: because
    /// it is being changed, because it was found that way and has not been
    /// checked since, or because its disk failed a request and the unmount
    /// left the mark in place. A boot sector that could not be written when it
    /// had to be is as good as the mark.
    ///
    /// [`Self::has_seen_damage`] is what will be marked with the next settling.
    pub fn is_marked_dirty(&self) -> bool {
        self.flag_set || self.flag_unsure || self.has_note || self.lost_boot_sector.is_some()
    }

    /// Whether somebody came across damage since the volume was mounted or checked. That
    /// is a reason for a check at once, whatever the volume says of itself.
    pub fn has_seen_damage(&self) -> bool {
        self.has_seen_damage
    }

    /// Gives the device back without unmounting.
    pub fn into_device(self) -> D {
        self.device.inner
    }

    // --- Raw byte access -------------------------------------------------

    /// Reads bytes at a byte offset of the volume, whatever their alignment.
    fn read_bytes(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), FsError> {
        let mut lba = offset / SECTOR_SIZE as u64;
        let skip = (offset % SECTOR_SIZE as u64) as usize;
        let mut done = 0;
        let mut sector = [0u8; SECTOR_SIZE];
        if skip != 0 {
            self.device.read(lba, &mut sector)?;
            let take = (SECTOR_SIZE - skip).min(buffer.len());
            buffer[..take].copy_from_slice(&sector[skip..skip + take]);
            done = take;
            lba += 1;
        }
        let whole = (buffer.len() - done) / SECTOR_SIZE * SECTOR_SIZE;
        if whole > 0 {
            self.device.read(lba, &mut buffer[done..done + whole])?;
            lba += (whole / SECTOR_SIZE) as u64;
            done += whole;
        }
        if done < buffer.len() {
            self.device.read(lba, &mut sector)?;
            let rest = buffer.len() - done;
            buffer[done..].copy_from_slice(&sector[..rest]);
        }
        Ok(())
    }

    /// Writes bytes at a byte offset of the volume. Sectors that are only
    /// partly covered are read, patched and written back.
    fn write_bytes(&mut self, offset: u64, data: &[u8]) -> Result<(), FsError> {
        let mut lba = offset / SECTOR_SIZE as u64;
        let skip = (offset % SECTOR_SIZE as u64) as usize;
        let mut done = 0;
        let mut sector = [0u8; SECTOR_SIZE];
        if skip != 0 {
            self.device.read(lba, &mut sector)?;
            let take = (SECTOR_SIZE - skip).min(data.len());
            sector[skip..skip + take].copy_from_slice(&data[..take]);
            self.device.write(lba, &sector)?;
            done = take;
            lba += 1;
        }
        let whole = (data.len() - done) / SECTOR_SIZE * SECTOR_SIZE;
        if whole > 0 {
            self.device.write(lba, &data[done..done + whole])?;
            lba += (whole / SECTOR_SIZE) as u64;
            done += whole;
        }
        if done < data.len() {
            self.device.read(lba, &mut sector)?;
            let rest = data.len() - done;
            sector[..rest].copy_from_slice(&data[done..]);
            self.device.write(lba, &sector)?;
        }
        Ok(())
    }

    // --- Cluster chains ---------------------------------------------------

    /// Passes a result on, and takes a note if it says that something is damaged.
    fn noted<T>(&mut self, result: Result<T, FsError>) -> Result<T, FsError> {
        if let Err(FsError::Corrupt(_)) = result {
            self.has_seen_damage = true;
            self.trusted = false;
        }
        result
    }

    /// Collects the clusters of the chain that starts at `first`.
    ///
    /// Of a chain with more of them than a file can have only so much is read
    /// that this is certain. So what it takes is told by what is on the disk and
    /// not by a number there: a volume may come from anywhere.
    fn chain(&mut self, first: u32) -> Result<Vec<u32>, FsError> {
        let most = (1u64 << 32) / self.geometry.cluster_bytes() as u64;
        let most = most.min(self.geometry.cluster_count as u64) as usize;
        let clusters = self.chain_up_to(first, most + 1)?;
        self.noted(if clusters.len() > most { Err(FsError::Corrupt("cluster chain loops")) } else { Ok(clusters) })
    }

    /// The first `most` clusters of the chain that starts at `first`, or all of
    /// them if it has fewer.
    fn chain_up_to(&mut self, first: u32, most: usize) -> Result<Vec<u32>, FsError> {
        let clusters = self.collect_chain(first, most);
        self.noted(clusters)
    }

    fn collect_chain(&mut self, first: u32, most: usize) -> Result<Vec<u32>, FsError> {
        let mut clusters = Vec::new();
        self.follow_chain(first, most, &mut clusters)?;
        Ok(clusters)
    }

    /// The same. With an error `clusters` has those in front of what is wrong.
    fn follow_chain(&mut self, first: u32, most: usize, clusters: &mut Vec<u32>) -> Result<(), FsError> {
        let mut cluster = first;
        // A chain that runs in a circle comes back to one of these, which are
        // further and further apart, soon after it was all around.
        let mut landmark = first;
        while clusters.len() < most {
            let link = self.fat.get(&mut self.device, cluster)?;
            match link {
                Link::Next(_) | Link::End => {}
                Link::Free => return Err(FsError::Corrupt("cluster chain runs into free space")),
                Link::Bad | Link::Invalid => return Err(FsError::Corrupt("invalid cluster chain")),
            }
            push(clusters, cluster)?;
            let Link::Next(next) = link else {
                break;
            };
            if next == landmark {
                return Err(FsError::Corrupt("cluster chain loops"));
            }
            if clusters.len().is_power_of_two() {
                landmark = next;
            }
            cluster = next;
        }
        Ok(())
    }

    /// Like [`Self::chain`], but remembers the result for the next access to
    /// the same file. The caller gives the chain back with `keep_chain`.
    fn take_chain(&mut self, first: u32) -> Result<Vec<u32>, FsError> {
        match self.chains.iter().position(|(remembered, _)| *remembered == first) {
            Some(place) => Ok(self.chains.remove(place).1),
            None => self.chain(first),
        }
    }

    fn keep_chain(&mut self, first: u32, chain: Vec<u32>) {
        if self.chains.len() == REMEMBERED_CHAINS {
            self.chains.remove(0);
        }
        self.chains.push((first, chain));
    }

    /// The chain of a file that is to grow. What is remembered has to end where
    /// the table says that the file ends: on a damaged volume two files can
    /// share their last clusters, and the other one may have grown.
    fn take_chain_to_extend(&mut self, first: u32) -> Result<Vec<u32>, FsError> {
        let chain = self.take_chain(first)?;
        match chain.last() {
            Some(&last) if self.fat.get(&mut self.device, last)? == Link::End => Ok(chain),
            _ => self.chain(first),
        }
    }

    /// Splits the byte range `[offset, offset + len)` of a file into pieces
    /// that are contiguous on disk: `(volume byte offset, length)`.
    fn extents(&self, chain: &[u32], offset: u64, len: usize) -> Result<Vec<(u64, usize)>, FsError> {
        let cluster_bytes = self.geometry.cluster_bytes() as u64;
        let mut extents: Vec<(u64, usize)> = Vec::new();
        let mut position = offset;
        let mut remaining = len;
        while remaining > 0 {
            let cluster = *chain
                .get((position / cluster_bytes) as usize)
                .ok_or(FsError::Corrupt("file is shorter than its size"))?;
            let within = position % cluster_bytes;
            let take = ((cluster_bytes - within) as usize).min(remaining);
            let disk = self.geometry.cluster_offset(cluster) + within;
            match extents.last_mut() {
                Some((start, length)) if *start + *length as u64 == disk => *length += take,
                _ => push(&mut extents, (disk, take))?,
            }
            position += take as u64;
            remaining -= take;
        }
        Ok(extents)
    }

    /// The same for the file an entry describes.
    fn file_extents(&mut self, entry: &DirEntry, offset: u64, len: usize) -> Result<Vec<(u64, usize)>, FsError> {
        let chain = self.take_chain(entry.first_cluster)?;
        let extents = self.extents(&chain, offset, len);
        self.keep_chain(entry.first_cluster, chain);
        self.noted(extents)
    }

    /// Writes over bytes of a file that are all there.
    fn write_inside(&mut self, entry: &DirEntry, offset: u64, data: &[u8]) -> Result<(), FsError> {
        let mut done = 0;
        for (disk, length) in self.file_extents(entry, offset, data.len())? {
            self.write_bytes(disk, &data[done..done + length])?;
            done += length;
        }
        Ok(())
    }

    /// Allocates a cluster and appends it to the chain ending at `previous`.
    /// The chains that are remembered stay what they are, because a free cluster
    /// is in none of them.
    fn allocate(&mut self, previous: Option<u32>) -> Result<u32, FsError> {
        let cluster = self
            .fat
            .find_free(&mut self.device, self.next_free)?
            .ok_or(FsError::NoSpace)?;
        self.fat.mark_end(&mut self.device, cluster)?;
        if let Some(previous) = previous {
            self.fat.link(&mut self.device, previous, cluster)?;
        }
        self.next_free = if cluster + 1 < self.geometry.cluster_limit() { cluster + 1 } else { 2 };
        if let Some(free) = self.free_clusters.as_mut() {
            *free = free.saturating_sub(1);
        }
        self.info_stale = true;
        Ok(cluster)
    }

    /// Allocates `count` clusters that follow one another, as a chain of
    /// their own, and fills them with zeros. Returns the first of them.
    fn allocate_run(&mut self, count: u32) -> Result<u32, FsError> {
        let first = self.fat.find_free_run(&mut self.device, count)?.ok_or(FsError::NoSpace)?;
        let result = self.claim_run(first, count);
        if result.is_err() {
            // Give the clusters back; the original error is what matters.
            let _ = self.free_chain(first);
        }
        result.map(|()| first)
    }

    fn claim_run(&mut self, first: u32, count: u32) -> Result<(), FsError> {
        let zeros = zeros(ZERO_BYTES)?;
        self.info_stale = true;
        for cluster in first..first + count {
            if cluster + 1 < first + count {
                self.fat.link(&mut self.device, cluster, cluster + 1)?;
            } else {
                self.fat.mark_end(&mut self.device, cluster)?;
            }
            if let Some(free) = self.free_clusters.as_mut() {
                *free = free.saturating_sub(1);
            }
        }
        let mut place = self.geometry.cluster_offset(first);
        let end = place + count as u64 * self.geometry.cluster_bytes() as u64;
        while place < end {
            let length = (end - place).min(ZERO_BYTES as u64);
            self.write_bytes(place, &zeros[..length as usize])?;
            place += length;
        }
        Ok(())
    }

    /// Frees every cluster of the chain that starts at `first` and returns
    /// how many there were. A damaged chain is freed as far as it can be
    /// followed: clusters that are out of range, already free or marked
    /// defective end the walk.
    fn free_chain(&mut self, first: u32) -> Result<u32, FsError> {
        self.chains.clear();
        let mut cluster = first;
        let mut freed = 0;
        while freed < self.geometry.cluster_count {
            if cluster < 2 || cluster >= self.geometry.cluster_limit() {
                break;
            }
            let next = match self.fat.get(&mut self.device, cluster)? {
                Link::Free | Link::Bad | Link::Invalid => break,
                Link::Next(next) => Some(next),
                Link::End => None,
            };
            self.fat.mark_free(&mut self.device, cluster)?;
            freed += 1;
            if let Some(free) = self.free_clusters.as_mut() {
                *free += 1;
            }
            self.next_free = self.next_free.min(cluster);
            self.info_stale = true;
            match next {
                Some(next) => cluster = next,
                None => break,
            }
        }
        Ok(freed)
    }

    /// Notes that the contents at `first` may have one more name from now on.
    fn doubt(&mut self, first: u32) {
        // Contents that take no room have nothing to lose.
        if first != 0 {
            *self.in_doubt.entry(first).or_default() += 1;
        }
    }

    /// Notes that the contents at `first` have lost a name, and says whether
    /// they may have another one.
    fn one_name_less(&mut self, first: u32) -> bool {
        let Some(more) = self.in_doubt.get_mut(&first) else {
            return false;
        };
        *more -= 1;
        if *more == 0 {
            self.in_doubt.remove(&first);
        }
        true
    }

    /// Frees the clusters of contents that have just lost a name. If they may
    /// have another one they stay as they are: should there be none, the next
    /// check frees them.
    fn let_go(&mut self, first: u32) -> Result<(), FsError> {
        if self.one_name_less(first) {
            return Ok(());
        }
        self.free_chain(first).map(|_| ())
    }

    // --- Folders ----------------------------------------------------------

    /// How many clusters a folder can have.
    fn most_folder_clusters(&self) -> usize {
        dir::MAX_SLOTS * SLOT_SIZE / self.geometry.cluster_bytes()
    }

    /// Reads a whole folder into memory.
    fn load_dir(&mut self, first_cluster: u32) -> Result<Directory, FsError> {
        let most = self.most_folder_clusters();
        let clusters = self.chain_up_to(first_cluster, most + 1)?;
        if clusters.len() > most {
            return self.noted(Err(FsError::Corrupt("folder is too large")));
        }
        self.read_folder(clusters)
    }

    /// The same for the clusters it is in.
    fn read_folder(&mut self, clusters: Vec<u32>) -> Result<Directory, FsError> {
        let mut raw = zeros(clusters.len() * self.geometry.cluster_bytes())?;
        // Extents come in file order, so each one continues where the
        // previous one ended.
        let mut done = 0;
        for (disk, length) in self.extents(&clusters, 0, raw.len())? {
            self.read_bytes(disk, &mut raw[done..done + length])?;
            done += length;
        }
        Directory::new(clusters, raw)
    }

    /// Writes the given slots of a loaded folder back to the disk.
    fn store_dir(&mut self, directory: &Directory, slots: Range<usize>) -> Result<(), FsError> {
        let cluster_bytes = self.geometry.cluster_bytes();
        let start = slots.start * SLOT_SIZE;
        let end = (slots.end * SLOT_SIZE).min(directory.raw.len());
        for (index, &cluster) in directory.clusters.iter().enumerate() {
            let cluster_start = index * cluster_bytes;
            let low = start.max(cluster_start);
            let high = end.min(cluster_start + cluster_bytes);
            if low >= high {
                continue;
            }
            // Whole sectors only, so no read-modify-write is needed.
            let low = low / SECTOR_SIZE * SECTOR_SIZE;
            let high = high.div_ceil(SECTOR_SIZE) * SECTOR_SIZE;
            let disk = self.geometry.cluster_offset(cluster) + (low - cluster_start) as u64;
            self.write_bytes(disk, &directory.raw[low..high])?;
        }
        Ok(())
    }

    /// The first cluster of the folder an entry describes.
    fn folder_cluster(&self, entry: &DirEntry) -> Result<u32, FsError> {
        if !entry.is_dir() {
            return Err(FsError::NotAFolder);
        }
        if entry.first_cluster < 2 || entry.first_cluster >= self.geometry.cluster_limit() {
            return Err(FsError::Corrupt("folder has no valid first cluster"));
        }
        Ok(entry.first_cluster)
    }

    /// Follows a normalized absolute path. For whoever only reads (`to_read`) that leads
    /// through folders of which a part is gone as well.
    fn resolve(&mut self, normalized: &str, to_read: bool) -> Result<Node, FsError> {
        self.follow(normalized, to_read, |_| {})
    }

    /// The same, and shows `on_the_way` each entry that the path goes through.
    fn follow(
        &mut self,
        normalized: &str,
        to_read: bool,
        mut on_the_way: impl FnMut(&DirEntry),
    ) -> Result<Node, FsError> {
        let mut node = Node::Root;
        let mut passed = Vec::new();
        for component in path::components(normalized) {
            let cluster = match &node {
                Node::Root => Ok(self.geometry.root_cluster),
                Node::Entry(entry) => self.folder_cluster(entry),
            };
            let cluster = self.noted(cluster)?;
            // Whoever goes through such folders would never come to an end.
            if passed.contains(&cluster) {
                return self.noted(Err(FsError::Corrupt("a folder is inside itself")));
            }
            passed.push(cluster);
            let entry = if to_read {
                self.find_readable(cluster, component)?
            } else {
                self.load_whole(cluster)?.find(component).cloned().ok_or(FsError::NotFound)?
            };
            on_the_way(&entry);
            node = Node::Entry(entry);
        }
        Ok(node)
    }

    /// The entry of the file at a path.
    fn resolve_file(&mut self, path: &str, to_read: bool) -> Result<DirEntry, FsError> {
        match self.resolve(&path::normalize(path::ROOT, path), to_read)? {
            Node::Entry(entry) if !entry.is_dir() => Ok(entry),
            _ => Err(FsError::IsAFolder),
        }
    }

    /// The entry of a file that is to be changed, and the folder it is in.
    fn locate_file(&mut self, path: &str) -> Result<(Directory, DirEntry), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        if normalized == path::ROOT {
            return Err(FsError::IsAFolder);
        }
        let (directory, _, entry) = self.locate(&normalized)?;
        let entry = entry.ok_or(FsError::NotFound)?;
        if entry.is_dir() { Err(FsError::IsAFolder) } else { Ok((directory, entry)) }
    }

    /// The first cluster of the folder at a normalized absolute path.
    fn resolve_folder(&mut self, normalized: &str, to_read: bool) -> Result<u32, FsError> {
        match self.resolve(normalized, to_read)? {
            Node::Root => Ok(self.geometry.root_cluster),
            Node::Entry(entry) => self.folder_cluster(&entry),
        }
    }

    /// Loads the folder that contains the last component of `normalized` and
    /// looks that component up in it.
    fn locate<'p>(&mut self, normalized: &'p str) -> Result<(Directory, &'p str, Option<DirEntry>), FsError> {
        let name = path::file_name(normalized).ok_or(FsError::RootFolder)?;
        let cluster = self.resolve_folder(path::parent(normalized), false)?;
        let directory = self.load_whole(cluster)?;
        let entry = directory.find(name).cloned();
        Ok((directory, name, entry))
    }

    /// Adds one cluster to a loaded folder.
    fn extend_dir(&mut self, directory: &mut Directory) -> Result<(), FsError> {
        let cluster_bytes = self.geometry.cluster_bytes();
        if (directory.raw.len() + cluster_bytes) / SLOT_SIZE > dir::MAX_SLOTS {
            return Err(FsError::NoSpace);
        }
        let Some(&tail) = directory.clusters.last() else {
            return Err(FsError::Corrupt("folder has no clusters"));
        };
        // The new cluster is zeroed and recorded in the FAT on disk before
        // the folder's chain is made to lead to it.
        let zeros = zeros(cluster_bytes)?;
        directory.raw.try_reserve(cluster_bytes)?;
        directory.clusters.try_reserve(1)?;
        let cluster = self.allocate(None)?;
        let attached = self
            .write_bytes(self.geometry.cluster_offset(cluster), &zeros)
            .and_then(|()| self.fat.flush(&mut self.device))
            .and_then(|()| self.fat.link(&mut self.device, tail, cluster))
            .and_then(|()| self.fat.flush(&mut self.device));
        if let Err(error) = attached {
            // Undo what is still only in memory; the error is what matters.
            let _ = self.fat.mark_end(&mut self.device, tail);
            let _ = self.free_chain(cluster);
            return Err(error);
        }
        directory.clusters.push(cluster);
        directory.raw.extend_from_slice(&zeros);
        Ok(())
    }

    /// Creates a new entry in a loaded folder and writes it to the disk.
    /// Returns the index of its short slot.
    ///
    /// With `carried`, the short slot of an entry that exists, the new
    /// entry is another name for the same contents: it takes over the size
    /// and the times. The slot may also be one that was made for this.
    fn add_entry(
        &mut self,
        directory: &mut Directory,
        new_name: &str,
        attributes: u8,
        first_cluster: u32,
        carried: Option<&[u8; SLOT_SIZE]>,
    ) -> Result<usize, FsError> {
        name::validate(new_name)?;
        let (short_name, case_flags, long) = match name::as_short_name(new_name) {
            Some((short_name, case_flags)) => (short_name, case_flags, false),
            None => {
                let taken: BTreeSet<[u8; 11]> = directory.entries.iter().map(|entry| entry.short_name).collect();
                let alias = name::generate_short_name(new_name, |candidate| taken.contains(candidate))
                    .ok_or(FsError::NoSpace)?;
                (alias, 0, true)
            }
        };
        let now = (self.clock)();
        let mut slots = dir::encode(new_name, &short_name, case_flags, long, attributes, first_cluster, 0, now);
        if let (Some(carried), Some(short)) = (carried, slots.last_mut()) {
            short[dir::CARRIED_FIELDS].copy_from_slice(&carried[dir::CARRIED_FIELDS]);
        }

        let position = loop {
            match directory.find_free_run(slots.len(), 0) {
                Some(position) => break position,
                None => self.extend_dir(directory)?,
            }
        };
        self.put_slots(directory, &slots, position)?;
        Ok(position + slots.len() - 1)
    }

    /// Writes the slots of an entry into free ones of a loaded folder.
    fn put_slots(
        &mut self,
        directory: &mut Directory,
        slots: &[[u8; SLOT_SIZE]],
        position: usize,
    ) -> Result<(), FsError> {
        let end = position + slots.len();
        if end > directory.end_slot {
            // The entry goes past the old end of the folder. Whatever follows
            // it was never initialized, so it needs a fresh end marker. If that
            // is in another sector it comes first: nobody would tell what is
            // behind it from entries.
            if end < directory.slot_count() && directory.raw[end * SLOT_SIZE] != dir::SLOT_END {
                directory.raw[end * SLOT_SIZE] = dir::SLOT_END;
                if end.is_multiple_of(SECTOR_SIZE / SLOT_SIZE) {
                    self.store_dir(directory, end..end + 1)?;
                    self.device.flush()?;
                }
            }
            directory.end_slot = end;
        }
        for (index, slot) in slots.iter().enumerate() {
            directory.slot_mut(position + index).copy_from_slice(slot);
        }
        self.store_dir(directory, position..end)
    }

    /// Makes the entry of a file lead to the contents of another one, whose
    /// entry `carried` is, with one write of one sector. The entry keeps its
    /// name, and was made before the other one, or says so from now on: of the
    /// two names the contents have, that tells [`Self::check`] which one is to
    /// stay.
    fn take_over(
        &mut self,
        directory: &mut Directory,
        entry: &DirEntry,
        carried: &[u8; SLOT_SIZE],
    ) -> Result<(), FsError> {
        let short = &mut directory.raw[entry.short_slot * SLOT_SIZE..(entry.short_slot + 1) * SLOT_SIZE];
        dir::take_contents(short, carried);
        self.store_dir(directory, entry.short_slot..entry.short_slot + 1)
    }

    /// Takes an entry out of a loaded folder and writes that to the disk.
    /// What the entry led to is not touched.
    fn erase_entry(&mut self, directory: &mut Directory, entry: &DirEntry) -> Result<(), FsError> {
        for slot in entry.first_slot..=entry.short_slot {
            directory.raw[slot * SLOT_SIZE] = dir::SLOT_DELETED;
        }
        // The main part of the entry goes first. If its long name is in
        // another sector and that write never happens, what stays behind
        // is a long name without an entry, which the check clears; the
        // other way round, the entry would stay under its short name.
        let slots_per_sector = SECTOR_SIZE / SLOT_SIZE;
        self.store_dir(directory, entry.short_slot..entry.short_slot + 1)?;
        if entry.first_slot / slots_per_sector != entry.short_slot / slots_per_sector {
            self.store_dir(directory, entry.first_slot..entry.short_slot)?;
        }
        Ok(())
    }

    /// Gives an entry another name. `target` is the folder it goes into, if
    /// that is not the one it is in.
    fn move_entry(
        &mut self,
        source: &mut Directory,
        target: Option<&mut Directory>,
        entry: &DirEntry,
        new_name: &str,
    ) -> Result<(), FsError> {
        // The new name first, the old one last: in between, both lead to
        // the same contents, and nothing is lost if it ends there. The
        // check then takes one of the two away again (see `check`). The
        // new one is on the medium before the old one goes: a disk that
        // did the second and not the first would leave contents without
        // any name, with a folder all that is in it.
        let mut carried = [0u8; SLOT_SIZE];
        carried.copy_from_slice(&source.raw[entry.short_slot * SLOT_SIZE..(entry.short_slot + 1) * SLOT_SIZE]);
        match target {
            None => {
                self.add_entry(source, new_name, entry.attributes, entry.first_cluster, Some(&carried))?;
            }
            Some(target) => {
                self.add_entry(target, new_name, entry.attributes, entry.first_cluster, Some(&carried))?;
                if entry.is_dir() {
                    // The folder says itself which folder it is in. From this
                    // write on it is in the new one.
                    let mut moved = self.load_dir(self.folder_cluster(entry)?)?;
                    let slot = moved
                        .entries
                        .iter()
                        .find(|child| child.short_name == dir::DOT_DOT)
                        .map(|child| child.short_slot)
                        .ok_or(FsError::Corrupt("folder without an entry for its parent"))?;
                    let parent = target.clusters[0];
                    // In a `..` entry, cluster 0 stands for the root folder.
                    let link = if parent == self.geometry.root_cluster { 0 } else { parent };
                    dir::set_first_cluster(&mut moved.raw[slot * SLOT_SIZE..(slot + 1) * SLOT_SIZE], link);
                    self.store_dir(&moved, slot..slot + 1)?;
                }
            }
        }
        self.device.flush()?;
        self.erase_entry(source, entry)
    }

    // --- Volume state -----------------------------------------------------

    /// Makes the boot sector on the disk say that the volume is being changed,
    /// and which of its FATs count.
    fn write_state(&mut self) -> Result<(), FsError> {
        let mut sector = match &self.lost_boot_sector {
            Some(sector) => sector.clone(),
            None => {
                let mut sector = vec![0u8; SECTOR_SIZE];
                self.device.read(0, &mut sector)?;
                sector
            }
        };
        sector[bpb::STATE_OFFSET] |= bpb::STATE_DIRTY | if self.in_repair { bpb::STATE_IN_REPAIR } else { 0 };
        bpb::set_active_fat(&mut sector, self.geometry.active_fat);
        self.device.write(0, &sector)?;
        self.lost_boot_sector = None;
        self.flag_set = true;
        self.flag_unsure = false;
        Ok(())
    }

    /// Sets the volume's dirty flag before the first change.
    fn mark_dirty(&mut self) -> Result<(), FsError> {
        self.damaged = None;
        match self.read_only {
            Some(why) => Err(FsError::Corrupt(why)),
            None => self.raise_mark(),
        }
    }

    /// The same for a volume that is not going to be changed.
    fn raise_mark(&mut self) -> Result<(), FsError> {
        if self.flag_set && !self.flag_unsure {
            return Ok(());
        }
        self.write_state()?;
        // The mark has to be on the medium before anything it stands for. A
        // disk that cannot do that still gets the change: to refuse it would
        // help nobody, and what `Watched` notes about the failure keeps the
        // volume marked until it was checked.
        let _ = self.device.flush();
        Ok(())
    }

    /// Ends a modifying operation: everything it changed reaches the disk.
    fn finish(&mut self) -> Result<(), FsError> {
        self.fat.flush(&mut self.device)
    }

    fn free_cluster_count(&mut self) -> Result<u32, FsError> {
        match self.free_clusters {
            Some(free) => Ok(free),
            None => {
                let free = self.fat.count_free(&mut self.device)?;
                self.free_clusters = Some(free);
                self.info_stale = true;
                Ok(free)
            }
        }
    }

    /// Appends `gap` zeros and then `data` to a file that currently has `size` bytes in the
    /// chain starting at `first_cluster` (zero if it has none). Returns the first
    /// cluster and size afterwards, and the error that stopped the write
    /// early, if any. The returned cluster and size always describe a chain
    /// that is recorded in the FAT on disk, so the caller may store them in
    /// the file's folder entry.
    fn append(&mut self, first_cluster: u32, size: u32, gap: u64, data: &[u8]) -> (u32, u32, Option<FsError>) {
        let cluster_bytes = self.geometry.cluster_bytes() as u64;
        let mut chain = match first_cluster {
            0 => Vec::new(),
            first => match self.take_chain_to_extend(first) {
                Ok(chain) => chain,
                Err(error) => return (first_cluster, size, Some(error)),
            },
        };
        let old_len = chain.len();
        if (old_len as u64) < (size as u64).div_ceil(cluster_bytes) {
            return (first_cluster, size, Some(FsError::Corrupt("file is shorter than its size")));
        }
        let zeros = match zeros(gap.min(ZERO_BYTES as u64) as usize) {
            Ok(zeros) => zeros,
            Err(error) => return (first_cluster, size, Some(error)),
        };
        let (mut more, mut failure) = (gap.saturating_add(data.len() as u64), None);
        if more > (u32::MAX - size) as u64 {
            (more, failure) = ((u32::MAX - size) as u64, Some(FsError::FileTooLarge));
        }

        // New clusters first form a chain of their own that nothing refers to.
        let needed = (size as u64 + more).div_ceil(cluster_bytes) as usize;
        if let Err(error) = chain.try_reserve(needed.saturating_sub(old_len)) {
            return (first_cluster, size, Some(error.into()));
        }
        while chain.len() < needed {
            let previous = if chain.len() > old_len { chain.last().copied() } else { None };
            match self.allocate(previous) {
                Ok(cluster) => chain.push(cluster),
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        let capacity = chain.len() as u64 * cluster_bytes;
        let writable = capacity.saturating_sub(size as u64).min(more) as usize;
        let mut written = 0;
        match self.extents(&chain, size as u64, writable) {
            Ok(extents) => {
                'extents: for (mut disk, mut length) in extents {
                    while length > 0 {
                        let piece = match (written as u64).checked_sub(gap) {
                            Some(at) => &data[at as usize..at as usize + length],
                            None => &zeros[..length.min(zeros.len()).min((gap - written as u64) as usize)],
                        };
                        if let Err(error) = self.write_bytes(disk, piece) {
                            failure = Some(error);
                            break 'extents;
                        }
                        written += piece.len();
                        disk += piece.len() as u64;
                        length -= piece.len();
                    }
                }
            }
            Err(error) => failure = Some(error),
        }
        if chain.len() == old_len {
            if old_len > 0 {
                self.keep_chain(first_cluster, chain);
            }
            return (first_cluster, size + written as u32, failure);
        }

        // The new clusters must be in the FAT on disk before the old end of
        // the file is linked to them.
        let attached = self.fat.flush(&mut self.device).and_then(|()| match old_len {
            0 => Ok(()),
            _ => self
                .fat
                .link(&mut self.device, chain[old_len - 1], chain[old_len])
                .and_then(|()| self.fat.flush(&mut self.device)),
        });
        match attached {
            Ok(()) => {
                let first = chain[0];
                self.keep_chain(first, chain);
                (first, size + written as u32, failure)
            }
            Err(error) => {
                // The new clusters cannot be reached, so only what went into
                // the old ones counts. Undo what is still only in memory.
                if old_len > 0 {
                    let _ = self.fat.mark_end(&mut self.device, chain[old_len - 1]);
                }
                let _ = self.free_chain(chain[old_len]);
                let kept = (size as u64 + written as u64).min(old_len as u64 * cluster_bytes);
                (first_cluster, kept as u32, Some(error))
            }
        }
    }
}

/// Files that get another length.
impl<D: BlockDevice> Fat32<D> {
    /// Refuses to give a file another length that may have two names: the entry with the
    /// other one would not get it.
    fn has_one_name(&self, entry: &DirEntry) -> Result<(), FsError> {
        if self.in_doubt.contains_key(&entry.first_cluster) {
            return Err(FsError::Corrupt("a failure of the disk left the file with two names"));
        }
        Ok(())
    }

    /// Writes `gap` zeros and then `data` behind the end of a file. Returns its first
    /// cluster; its entry is as it was, and the caller changes it when all of this has
    /// reached the disk.
    ///
    /// If there is no room for all of it nothing is written, and if the disk fails what
    /// was written is given back.
    fn grow(&mut self, entry: &DirEntry, gap: u64, data: &[u8]) -> Result<u32, FsError> {
        let cluster_bytes = self.geometry.cluster_bytes() as u64;
        let size = entry.size as u64;
        let more = (size + gap + data.len() as u64).div_ceil(cluster_bytes) - size.div_ceil(cluster_bytes);
        if more > self.free_cluster_count()? as u64 {
            return Err(FsError::NoSpace);
        }
        let (first, _, failure) = self.append(entry.first_cluster, entry.size, gap, data);
        let Some(error) = failure else {
            return Ok(first);
        };
        self.give_up(entry, first);
        Err(error)
    }

    /// Gives back what was written behind the end of a file whose entry knows nothing of it.
    /// Should that fail as well, the next check does it; what went wrong before is what
    /// matters.
    fn give_up(&mut self, entry: &DirEntry, first: u32) {
        if entry.first_cluster != 0 {
            let _ = self.cut_chain(entry.first_cluster, entry.size);
        } else if first != 0 {
            let _ = self.free_chain(first);
        }
        let _ = self.finish();
    }

    /// Ends the chain of a file with the cluster that its byte `size` would be the end of,
    /// and frees what follows. The end has to be on the disk first: a chain must not lead to
    /// clusters that are free.
    fn cut_chain(&mut self, first: u32, size: u32) -> Result<(), FsError> {
        let needed = (size as usize).div_ceil(self.geometry.cluster_bytes()).max(1);
        let chain = self.take_chain_to_extend(first)?;
        let Some(&excess) = chain.get(needed) else {
            self.keep_chain(first, chain);
            return Ok(());
        };
        self.fat.mark_end(&mut self.device, chain[needed - 1])?;
        self.fat.flush(&mut self.device)?;
        self.free_chain(excess).map(drop)
    }

    /// Writes the entry of a file whose contents were changed, if that is another one now:
    /// the time has two seconds here, and a program may write many times in them.
    fn store_entry(
        &mut self,
        directory: &mut Directory,
        slot: usize,
        first_cluster: u32,
        size: u32,
    ) -> Result<(), FsError> {
        let mut before = [0u8; SLOT_SIZE];
        before.copy_from_slice(directory.slot(slot));
        dir::update_short(directory.slot_mut(slot), first_cluster, size, (self.clock)());
        if directory.slot(slot) == before { Ok(()) } else { self.store_dir(directory, slot..slot + 1) }
    }
}

impl<D: BlockDevice> FileSystem for Fat32<D> {
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        // Whoever asks again wants to know whether the disk can read more by now.
        self.damaged = None;
        let normalized = path::normalize(path::ROOT, path);
        let cluster = self.resolve_folder(&normalized, true)?;
        let (directory, missing) = self.load_readable(cluster)?;
        let mut list = Vec::new();
        list.try_reserve_exact(directory.entries.len())?;
        list.extend(directory.entries.iter().filter(|entry| !entry.is_dot()).map(|entry| Metadata {
            name: entry.name.clone(),
            is_dir: entry.is_dir(),
            size: if entry.is_dir() { 0 } else { entry.size as u64 },
            modified: entry.modified,
        }));
        Listing { entries: list, missing }.unless_empty()
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        let normalized = path::normalize(path::ROOT, path);
        Ok(match self.resolve(&normalized, true)? {
            Node::Root => Metadata {
                name: path::ROOT.into(),
                is_dir: true,
                size: 0,
                modified: None,
            },
            Node::Entry(entry) => Metadata {
                is_dir: entry.is_dir(),
                size: if entry.is_dir() { 0 } else { entry.size as u64 },
                modified: entry.modified,
                name: entry.name,
            },
        })
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        let entry = self.resolve_file(path, true)?;
        let size = entry.size as u64;
        if offset >= size || buffer.is_empty() {
            return Ok(0);
        }
        // A program has chosen the offset, and it decides which cluster is looked up.
        barrier();
        let len = (buffer.len() as u64).min(size - offset) as usize;
        let mut done = 0;
        for (disk, length) in self.file_extents(&entry, offset, len)? {
            self.read_bytes(disk, &mut buffer[done..done + length])?;
            done += length;
        }
        Ok(len)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        if normalized == path::ROOT {
            return Err(FsError::IsAFolder);
        }
        let (mut directory, file_name, existing) = self.locate(&normalized)?;
        match &existing {
            Some(entry) if entry.is_dir() => return Err(FsError::IsAFolder),
            Some(entry) if mode == WriteMode::Append => self.has_one_name(entry)?,
            Some(_) => {}
            None => name::validate(file_name)?,
        }
        self.mark_dirty()?;

        let (slot, mut first_cluster, mut size) = match existing {
            Some(entry) => (entry.short_slot, entry.first_cluster, entry.size),
            None => (self.add_entry(&mut directory, file_name, dir::ATTR_ARCHIVE, 0, None)?, 0, 0),
        };
        let slot_bytes = slot * SLOT_SIZE..(slot + 1) * SLOT_SIZE;

        if mode == WriteMode::Replace && (first_cluster != 0 || size != 0) {
            // Detach the old contents from the entry before freeing them, so
            // that the entry never points at free clusters.
            let old_chain = first_cluster;
            first_cluster = 0;
            size = 0;
            dir::update_short(&mut directory.raw[slot_bytes.clone()], 0, 0, (self.clock)());
            self.store_dir(&directory, slot..slot + 1)?;
            self.let_go(old_chain)?;
        }

        // What the entry on the disk says at this point.
        let stored_cluster = first_cluster;
        let mut failure = None;
        if !data.is_empty() {
            (first_cluster, size, failure) = self.append(first_cluster, size, 0, data);
        }
        if size == 0 && stored_cluster == 0 && first_cluster != 0 {
            // The disk failed before a single byte got through. A file
            // without contents has no clusters, so the ones it was given go
            // back instead of into its entry. Should that fail as well,
            // they belong to nothing and the next check frees them.
            let _ = self.free_chain(first_cluster);
            first_cluster = 0;
        }
        // The FAT goes first, the entry last.
        self.finish()?;
        dir::update_short(&mut directory.raw[slot_bytes], first_cluster, size, (self.clock)());
        self.store_dir(&directory, slot..slot + 1)?;
        failure.map_or(Ok(()), Err)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        if normalized == path::ROOT {
            return Err(FsError::AlreadyExists);
        }
        let (mut directory, folder_name, existing) = self.locate(&normalized)?;
        if existing.is_some() {
            return Err(FsError::AlreadyExists);
        }
        name::validate(folder_name)?;
        self.mark_dirty()?;

        // Build the new folder first and enter it into its parent last.
        let mut contents = zeros(self.geometry.cluster_bytes())?;
        let cluster = self.allocate(None)?;
        let parent = directory.clusters[0];
        // In a `..` entry, cluster 0 stands for the root folder.
        let parent_link = if parent == self.geometry.root_cluster { 0 } else { parent };
        let now = (self.clock)();
        contents[..SLOT_SIZE].copy_from_slice(&dir::encode_short(b".          ", 0, dir::ATTR_DIRECTORY, cluster, 0, now));
        contents[SLOT_SIZE..2 * SLOT_SIZE]
            .copy_from_slice(&dir::encode_short(b"..         ", 0, dir::ATTR_DIRECTORY, parent_link, 0, now));
        let result = self
            .write_bytes(self.geometry.cluster_offset(cluster), &contents)
            .and_then(|()| self.fat.flush(&mut self.device))
            .and_then(|()| self.add_entry(&mut directory, folder_name, dir::ATTR_DIRECTORY, cluster, None));
        if result.as_ref().is_err_and(|error| !matches!(error, FsError::Disk(_))) {
            // Give the cluster back; the original error is what matters. A
            // disk that failed may have written the entry all the same, so
            // the cluster is left to the next check then.
            let _ = self.free_chain(cluster);
        }
        let finished = self.finish();
        result.map(|_| ()).and(finished)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        let (mut directory, _, existing) = self.locate(&normalized)?;
        let entry = existing.ok_or(FsError::NotFound)?;
        if entry.is_dir() {
            let cluster = self.folder_cluster(&entry)?;
            // One that has lost something can look as if it were empty. What was in it would
            // be gone for good then.
            let (contents, missing) = self.load_readable(cluster)?;
            if contents.entries.iter().any(|child| !child.is_dot()) {
                return Err(FsError::FolderNotEmpty);
            }
            if let Some(why) = missing {
                return Err(why);
            }
            // Another folder can begin there later.
            self.ended.retain(|&folder| folder != cluster);
        }
        self.mark_dirty()?;

        // Remove the entry first; only then free what it pointed to.
        self.erase_entry(&mut directory, &entry)?;
        let freed = self.let_go(entry.first_cluster);
        self.finish()?;
        freed
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let from = path::normalize(path::ROOT, from);
        let to = path::normalize(path::ROOT, to);
        if from == path::ROOT || to == path::ROOT {
            return Err(FsError::RootFolder);
        }
        let (mut source, _, existing) = self.locate(&from)?;
        let entry = existing.ok_or(FsError::NotFound)?;
        let (mut target, new_name, taken) = self.locate(&to)?;
        name::validate(new_name)?;
        let same_folder = source.clusters[0] == target.clusters[0];
        match &taken {
            // Its own name in another spelling is not taken.
            Some(found) if same_folder && found.short_slot == entry.short_slot => {
                if found.name == new_name {
                    return Ok(());
                }
            }
            Some(_) => return Err(FsError::AlreadyExists),
            None => {}
        }
        if entry.is_dir() && !same_folder {
            // A folder cannot go into itself or into a folder inside it:
            // none of the folders on the way to its new place may be it.
            let moved = self.folder_cluster(&entry)?;
            let mut cluster = self.geometry.root_cluster;
            for component in path::components(path::parent(&to)) {
                let directory = self.load_dir(cluster)?;
                let step = directory.find(component).ok_or(FsError::NotFound)?;
                cluster = self.folder_cluster(step)?;
                if cluster == moved {
                    return Err(FsError::IntoItself);
                }
            }
        }
        self.mark_dirty()?;

        let moved = self.move_entry(&mut source, (!same_folder).then_some(&mut target), &entry, new_name);
        // Without room for the new name there is none. Whatever else went
        // wrong, there may be both.
        if moved.as_ref().is_err_and(|error| *error != FsError::NoSpace) {
            self.doubt(entry.first_cluster);
        }
        moved?;
        self.finish()
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let from = path::normalize(path::ROOT, from);
        let to = path::normalize(path::ROOT, to);
        if from == path::ROOT || to == path::ROOT {
            return Err(FsError::RootFolder);
        }
        let (mut source, _, existing) = self.locate(&from)?;
        let entry = existing.ok_or(FsError::NotFound)?;
        let (mut target, _, taken) = self.locate(&to)?;
        let same_folder = source.clusters[0] == target.clusters[0];
        let old = match taken {
            Some(found) if !(same_folder && found.short_slot == entry.short_slot) => found,
            // The name is free, or it is the file's own in another spelling.
            _ => return self.rename(&from, &to),
        };
        if entry.is_dir() || old.is_dir() {
            return Err(FsError::AlreadyExists);
        }
        self.mark_dirty()?;

        // The new contents get their second name first, by the write that
        // takes the old ones their only name. Then the first name goes, and
        // last the clusters of the old contents, which nothing leads to by
        // now. In between, the check finds two names (see `check`).
        //
        // The disk is free to do what comes after the flush in any order, but not
        // before the name leads to the new contents: it would lead to clusters that
        // are free. Whoever checks the volume could put that right; the firmware,
        // which reads the boot manager from one, checks nothing.
        let mut carried = [0u8; SLOT_SIZE];
        carried.copy_from_slice(&source.raw[entry.short_slot * SLOT_SIZE..(entry.short_slot + 1) * SLOT_SIZE]);
        let taken_over = if same_folder {
            self.take_over(&mut source, &old, &carried)
        } else {
            self.take_over(&mut target, &old, &carried)
        };
        let replaced = taken_over
            .and_then(|()| Ok(self.device.flush()?))
            .and_then(|()| self.erase_entry(&mut source, &entry));
        if replaced.is_err() {
            self.doubt(entry.first_cluster);
        }
        replaced?;
        let freed = if old.first_cluster == entry.first_cluster {
            // The two had the same contents already: this was tried before,
            // and the disk failed in the middle.
            self.one_name_less(entry.first_cluster);
            Ok(())
        } else {
            self.let_go(old.first_cluster)
        };
        self.finish()?;
        freed
    }

    fn sync(&mut self) -> Result<(), FsError> {
        self.fat.flush(&mut self.device)?;
        // Where nothing may be changed these hints are not either.
        if self.info_stale && self.read_only.is_none() {
            if let Some(info_sector) = self.geometry.fs_info_sector {
                let mut sector = [0u8; SECTOR_SIZE];
                self.device.read(info_sector, &mut sector)?;
                if bpb::update_fs_info(&mut sector, self.free_clusters, self.next_free) {
                    self.device.write(info_sector, &sector)?;
                }
            }
            self.info_stale = false;
        }
        self.device.flush()?;
        Ok(())
    }

    fn unmount(&mut self) -> Result<(), FsError> {
        self.settle()
    }

    fn settle(&mut self) -> Result<(), FsError> {
        self.sync()?;
        // What the boot sector could not be told when it had to be comes first:
        // without the mark nobody would look whether anything is missing. The same
        // holds for damage that somebody came across.
        if self.flag_unsure || self.lost_boot_sector.is_some() || self.has_seen_damage && !self.flag_set {
            self.raise_mark()?;
        }
        // A volume that was found dirty keeps its mark unless a check has
        // shown it to be sound: it still needs to be looked at. So does one
        // whose disk failed a request, which may have cut an operation short.
        if self.has_note && self.trusted && !self.device.failed {
            // The FATs get this one after the other, and are not alike in between.
            self.raise_mark()?;
            self.fat.mark_closed(&mut self.device)?;
            self.fat.flush(&mut self.device)?;
            self.device.flush()?;
            self.has_note = false;
        }
        if self.flag_set && self.trusted && !self.device.failed {
            let mut sector = [0u8; SECTOR_SIZE];
            self.device.read(0, &mut sector)?;
            sector[bpb::STATE_OFFSET] &= !(bpb::STATE_DIRTY | bpb::STATE_IN_REPAIR);
            // The disk may do this and still say that it failed. Then nobody
            // knows whether the mark is there, and it is put back: at once,
            // or if that fails too, by whoever comes next.
            self.flag_unsure = true;
            let cleared = self.device.write(0, &sector).and_then(|()| self.device.flush());
            if let Err(error) = cleared {
                let _ = self.raise_mark();
                return Err(error.into());
            }
            self.flag_unsure = false;
            self.flag_set = false;
            self.in_repair = false;
        }
        Ok(())
    }

    fn info(&mut self) -> Result<VolumeInfo, FsError> {
        let free = self.free_cluster_count()?;
        let cluster_bytes = self.geometry.cluster_bytes() as u64;
        Ok(VolumeInfo {
            label: self.label.clone(),
            total_bytes: self.geometry.cluster_count as u64 * cluster_bytes,
            free_bytes: free as u64 * cluster_bytes,
            cluster_bytes: cluster_bytes as u32,
            files: None,
        })
    }

    fn kind(&self) -> VolumeKind {
        VolumeKind::Fat32
    }

    fn health(&self) -> Health {
        Health {
            read_only: self.read_only,
            marked: self.is_marked_dirty(),
            unsynced: self.device.unsynced,
        }
    }

    /// What it does for a volume that was not unmounted it always does. If there is more to
    /// be done without being asked for, this says at least what that would be.
    fn inspect(
        &mut self,
        repair: Option<WriteReport<'_>>,
        say: &mut dyn FnMut(u32),
    ) -> Result<Findings, FsError> {
        let mut said = 0;
        let report = self.check_and_say(&mut |now| {
            said = now;
            say(now);
        })?;
        let Some(damage) = report.damage else {
            return Ok(Findings::Fat32(report));
        };
        // A check ends where it finds damage. What follows goes on from there.
        let say = &mut |now: u32| say(said + (1000 - said) * now.min(1000) / 1000);
        let repair = match repair {
            Some(write_report) => self.repair(damage, write_report, say),
            None => {
                let would_be = self.look(say);
                self.leave_damaged();
                return Ok(Findings::DamagedFat32 { damage, report, repair: would_be, is_repaired: false });
            }
        };
        Ok(Findings::DamagedFat32 { damage, report, is_repaired: repair.is_ok(), repair })
    }

    fn overwrite(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<(), FsError> {
        if let Some(why) = self.read_only {
            return Err(FsError::Corrupt(why));
        }
        let entry = self.resolve_file(path, false)?;
        let end = offset.checked_add(data.len() as u64);
        if end.is_none_or(|end| end > entry.size as u64) {
            return Err(FsError::BeyondEnd);
        }
        if data.is_empty() {
            return Ok(());
        }
        // The volume is not marked as changed: whatever moment this is cut
        // off at, there is nothing for a check to find.
        self.write_inside(&entry, offset, data)
    }

    /// What is behind the old end is there as a whole or not at all, and a gap is filled
    /// with zeros. Of what is changed in front of it a power cut leaves the old bytes or
    /// the new ones in each sector, as with [`FileSystem::overwrite`].
    fn write_near(&mut self, path: &str, offset: u64, data: &[u8], most_gap: u64) -> Result<(), FsError> {
        let (mut directory, entry) = self.locate_file(path)?;
        if data.is_empty() {
            return Ok(());
        }
        let size = entry.size as u64;
        let end = offset.checked_add(data.len() as u64).filter(|end| *end <= u32::MAX as u64);
        let end = end.ok_or(FsError::FileTooLarge)?;
        if offset.saturating_sub(size) > most_gap {
            return Err(FsError::BeyondEnd);
        }
        if end > size {
            self.has_one_name(&entry)?;
        }
        self.mark_dirty()?;

        let (inside, behind) = data.split_at(size.saturating_sub(offset).min(data.len() as u64) as usize);
        let first = if behind.is_empty() {
            entry.first_cluster
        } else {
            self.grow(&entry, offset.saturating_sub(size), behind)?
        };
        if !inside.is_empty() {
            // As in `read_at`.
            barrier();
            let written = self.write_inside(&entry, offset, inside);
            if written.is_err() && !behind.is_empty() {
                self.give_up(&entry, first);
            }
            written?;
        }
        // The FAT goes first, the entry last.
        self.finish()?;
        self.store_entry(&mut directory, entry.short_slot, first, size.max(end) as u32)
    }

    /// A power cut leaves the old length or the new one. If the file gets longer and there
    /// is not enough room, nothing has happened.
    fn set_len(&mut self, path: &str, size: u64) -> Result<(), FsError> {
        let (mut directory, entry) = self.locate_file(path)?;
        let size = u32::try_from(size).map_err(|_| FsError::FileTooLarge)?;
        if size == entry.size {
            return Ok(());
        }
        let slot = entry.short_slot;
        if size == 0 {
            self.mark_dirty()?;
            self.store_entry(&mut directory, slot, 0, 0)?;
            self.let_go(entry.first_cluster)?;
            return self.finish();
        }
        self.has_one_name(&entry)?;
        self.mark_dirty()?;
        if size > entry.size {
            let first = self.grow(&entry, (size - entry.size) as u64, &[])?;
            self.finish()?;
            return self.store_entry(&mut directory, slot, first, size);
        }
        // With the entry as it is to be, the chain is longer than it has to be for a moment,
        // which the check knows how to end.
        self.store_entry(&mut directory, slot, entry.first_cluster, size)?;
        self.cut_chain(entry.first_cluster, size)?;
        self.finish()
    }

    fn real_name(&mut self, path: &str) -> Result<String, FsError> {
        let mut real = String::new();
        // Whoever may only read has to get at what is left of a folder as well.
        self.follow(&path::normalize(path::ROOT, path), true, |entry| {
            real.push(path::SEPARATOR);
            real.push_str(&entry.name);
        })?;
        Ok(if real.is_empty() { path::ROOT.into() } else { real })
    }

    fn set_modified(&mut self, path: &str, time: Timestamp) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        let (mut directory, _, entry) = self.locate(&normalized)?;
        let slot = entry.ok_or(FsError::NotFound)?.short_slot;
        self.mark_dirty()?;
        dir::set_modified(directory.slot_mut(slot), time);
        self.store_dir(&directory, slot..slot + 1)
    }

    fn create_contiguous(&mut self, path: &str, bytes: u32) -> Result<(), FsError> {
        let normalized = path::normalize(path::ROOT, path);
        if normalized == path::ROOT {
            return Err(FsError::AlreadyExists);
        }
        let (mut directory, file_name, existing) = self.locate(&normalized)?;
        if existing.is_some() {
            return Err(FsError::AlreadyExists);
        }
        name::validate(file_name)?;
        self.mark_dirty()?;

        // The contents first, as a chain that nothing leads to, then the
        // entry, which has the size from the start.
        let clusters = (bytes as u64).div_ceil(self.geometry.cluster_bytes() as u64) as u32;
        let allocated = if clusters == 0 { Ok(0) } else { self.allocate_run(clusters) };
        let result = allocated.and_then(|first| {
            let contents = dir::encode_short(&[b' '; 11], 0, dir::ATTR_ARCHIVE, first, bytes, (self.clock)());
            let entered = self
                .fat
                .flush(&mut self.device)
                .and_then(|()| self.add_entry(&mut directory, file_name, dir::ATTR_ARCHIVE, first, Some(&contents)));
            if entered.as_ref().is_err_and(|error| !matches!(error, FsError::Disk(_))) {
                // As in `create_dir`.
                let _ = self.free_chain(first);
            }
            entered.map(|_| ())
        });
        let finished = self.finish();
        result.and(finished)
    }

    fn runs(&mut self, path: &str) -> Result<Vec<(u64, u32)>, FsError> {
        let entry = self.resolve_file(path, false)?;
        if entry.size == 0 {
            return Ok(Vec::new());
        }
        let extents = self.file_extents(&entry, 0, (entry.size as usize).next_multiple_of(SECTOR_SIZE))?;
        let sector = SECTOR_SIZE as u64;
        let mut runs = Vec::new();
        runs.try_reserve_exact(extents.len())?;
        runs.extend(extents.into_iter().map(|(disk, length)| (disk / sector, (length / SECTOR_SIZE) as u32)));
        Ok(runs)
    }
}
