//! The file allocation table.
//!
//! The FAT has one 32-bit entry per cluster. An entry says whether the
//! cluster is free, which cluster follows it in its file, or that it is the
//! last one. Only the low 28 bits carry the value.
//!
//! FAT sectors are cached in memory. Changes are collected in the cache and
//! written to every FAT copy by [`FatTable::flush`], which the driver calls
//! at the end of each operation.
//!
//! Whoever goes through the whole volume reads chains with [`FatTable::follow`],
//! which reads ahead: most files lie in one piece, and a request for each sector
//! of the FAT is what would take the time on a large disk.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::ControlFlow;

use super::bpb::{CLOSED_AND_SOUND, Geometry, SECOND_ENTRY};
use crate::FsError;
use crate::block::{BlockDevice, SECTOR_SIZE};
use crate::bytes::{put_u32, u32_at};
use crate::memory::zeros;
use crate::progress::Progress;

/// Entry value of a free cluster.
const ENTRY_FREE: u32 = 0;
/// Entry value written for the last cluster of a chain.
const ENTRY_END: u32 = 0x0FFF_FFFF;
/// Entry value that marks a defective cluster.
const ENTRY_BAD: u32 = 0x0FFF_FFF7;
/// Entry value for a cluster that a repair has taken and that nothing leads to
/// yet. All values from 0x0FFF_FFF8 on mean the end of a chain, to everybody, and
/// no system is known that writes this one.
const ENTRY_DRAFT: u32 = 0x0FFF_FFFA;
/// The bits of an entry that carry its value.
const ENTRY_MASK: u32 = 0x0FFF_FFFF;

/// FAT entries per sector.
const ENTRIES_PER_SECTOR: u32 = (SECTOR_SIZE / 4) as u32;
/// Number of FAT sectors kept in memory.
const CACHE_SECTORS: usize = 32;
/// Sectors read per request when scanning the whole FAT.
const SCAN_SECTORS: u64 = 64;
/// Pieces of so many sectors that are kept of what was read ahead: 512 KiB.
const PIECES_AHEAD: usize = 16;

/// What a FAT entry says about its cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// The cluster is not in use.
    Free,
    /// The cluster is followed by this one.
    Next(u32),
    /// The cluster is the last of its chain.
    End,
    /// The cluster is marked defective.
    Bad,
    /// The entry is nonsense.
    Invalid,
}

impl Link {
    /// Whether somebody has taken the cluster for something, wherever that goes on.
    pub fn is_in_use(self) -> bool {
        !matches!(self, Link::Free | Link::Bad)
    }
}

/// A set of cluster numbers, one bit each.
pub struct ClusterSet(Vec<u8>);

impl ClusterSet {
    /// An empty set of clusters below `limit`. That takes 32 MiB for the largest volume
    /// there can be, which not every computer has to spare.
    pub fn new(limit: u32) -> Result<Self, FsError> {
        Ok(Self(zeros(limit as usize / 8 + 1)?))
    }

    pub fn contains(&self, cluster: u32) -> bool {
        self.0[cluster as usize / 8] & (1 << (cluster % 8)) != 0
    }

    /// How many clusters are in the set.
    pub fn count(&self) -> u32 {
        self.0.iter().map(|byte| byte.count_ones()).sum()
    }

    /// Adds a cluster. Returns `false` if it was already in the set.
    pub fn insert(&mut self, cluster: u32) -> bool {
        let new = !self.contains(cluster);
        self.0[cluster as usize / 8] |= 1 << (cluster % 8);
        new
    }

    pub fn remove(&mut self, cluster: u32) {
        self.0[cluster as usize / 8] &= !(1 << (cluster % 8));
    }

    /// The first one in the set that is not below `from`.
    pub fn next(&self, from: u32) -> Option<u32> {
        let mut at = from as usize / 8;
        let mut bits = self.0.get(at)? & 0xFF << (from % 8);
        while bits == 0 {
            at += 1 + self.0.get(at + 1..)?.iter().position(|&bits| bits != 0)?;
            bits = self.0[at];
        }
        Some(at as u32 * 8 + bits.trailing_zeros())
    }
}

struct CachedSector {
    /// Index of the sector within the FAT.
    index: u64,
    data: Box<[u8; SECTOR_SIZE]>,
    dirty: bool,
    last_used: u64,
}

/// Cached access to the FAT.
pub struct FatTable {
    start: u64,
    sectors: u64,
    copies: u32,
    active: Option<u32>,
    cluster_limit: u32,
    cache: Vec<CachedSector>,
    clock: u64,
    /// What was read ahead: the first sector of each piece and its contents, the
    /// piece that was read last at the end.
    ahead: Vec<(u64, Vec<u8>)>,
}

impl FatTable {
    pub fn new(geometry: &Geometry) -> Self {
        Self {
            start: geometry.fat_start,
            sectors: geometry.fat_sectors,
            copies: geometry.fat_count,
            active: geometry.active_fat,
            cluster_limit: geometry.cluster_limit(),
            cache: Vec::new(),
            clock: 0,
            ahead: Vec::new(),
        }
    }

    /// First sector of the FAT copy that is read.
    fn read_base(&self) -> u64 {
        self.start + self.active.unwrap_or(0) as u64 * self.sectors
    }

    /// Writes the sector in this slot of the cache to the disk.
    fn write_out<D: BlockDevice>(&mut self, device: &mut D, position: usize) -> Result<(), FsError> {
        let sector = &self.cache[position];
        for (first, piece) in &mut self.ahead {
            let there = sector.index.checked_sub(*first).filter(|at| *at < SCAN_SECTORS).map(|at| at as usize * SECTOR_SIZE);
            if let Some(there) = there.and_then(|offset| piece.get_mut(offset..offset + SECTOR_SIZE)) {
                there.copy_from_slice(&sector.data[..]);
            }
        }
        let base = self.read_base();
        match self.active {
            Some(_) => device.write(base + sector.index, &sector.data[..])?,
            None => {
                for copy in 0..self.copies as u64 {
                    device.write(self.start + copy * self.sectors + sector.index, &sector.data[..])?;
                }
            }
        }
        Ok(())
    }

    /// Returns the cache slot holding FAT sector `index`, loading it first
    /// if necessary.
    fn slot<D: BlockDevice>(&mut self, device: &mut D, index: u64) -> Result<usize, FsError> {
        self.clock += 1;
        if let Some(position) = self.cache.iter().position(|sector| sector.index == index) {
            self.cache[position].last_used = self.clock;
            return Ok(position);
        }
        let mut data = Box::new([0u8; SECTOR_SIZE]);
        device.read(self.read_base() + index, &mut data[..])?;
        let loaded = CachedSector {
            index,
            data,
            dirty: false,
            last_used: self.clock,
        };
        if self.cache.len() < CACHE_SECTORS {
            self.cache.push(loaded);
            return Ok(self.cache.len() - 1);
        }
        let position = self
            .cache
            .iter()
            .enumerate()
            .min_by_key(|(_, sector)| sector.last_used)
            .map_or(0, |(position, _)| position);
        if self.cache[position].dirty {
            self.write_out(device, position)?;
        }
        self.cache[position] = loaded;
        Ok(position)
    }

    fn check(&self, cluster: u32) -> Result<(), FsError> {
        if cluster < 2 || cluster >= self.cluster_limit {
            return Err(FsError::Corrupt("cluster number out of range"));
        }
        Ok(())
    }

    fn raw<D: BlockDevice>(&mut self, device: &mut D, cluster: u32) -> Result<u32, FsError> {
        let slot = self.slot(device, (cluster / ENTRIES_PER_SECTOR) as u64)?;
        let offset = (cluster % ENTRIES_PER_SECTOR) as usize * 4;
        let data = &self.cache[slot].data;
        Ok(u32::from_le_bytes([data[offset], data[offset + 1], data[offset + 2], data[offset + 3]]))
    }

    fn classify(&self, value: u32) -> Link {
        match value & ENTRY_MASK {
            ENTRY_FREE => Link::Free,
            ENTRY_BAD => Link::Bad,
            value if value >= 0x0FFF_FFF8 => Link::End,
            value if value >= 2 && value < self.cluster_limit => Link::Next(value),
            _ => Link::Invalid,
        }
    }

    /// Reads the entry of a data cluster.
    pub fn get<D: BlockDevice>(&mut self, device: &mut D, cluster: u32) -> Result<Link, FsError> {
        self.check(cluster)?;
        let value = self.raw(device, cluster)?;
        Ok(self.classify(value))
    }

    /// As [`Self::get`], for whoever goes through many chains: what is not in the
    /// cache is read together with what follows it.
    pub fn follow<D: BlockDevice>(&mut self, device: &mut D, cluster: u32) -> Result<Link, FsError> {
        self.check(cluster)?;
        let index = (cluster / ENTRIES_PER_SECTOR) as u64;
        let offset = (cluster % ENTRIES_PER_SECTOR) as usize * 4;
        if let Some(cached) = self.cache.iter().find(|sector| sector.index == index) {
            return Ok(self.classify(u32_at(&cached.data[..], offset)));
        }
        let first = index / SCAN_SECTORS * SCAN_SECTORS;
        if self.ahead.last().is_none_or(|(there, _)| *there != first) {
            let piece = match self.ahead.iter().position(|(there, _)| *there == first) {
                Some(place) => self.ahead.remove(place),
                None => {
                    let mut data = if self.ahead.len() < PIECES_AHEAD { Vec::new() } else { self.ahead.remove(0).1 };
                    let bytes = SCAN_SECTORS.min(self.sectors - first) as usize * SECTOR_SIZE;
                    data.try_reserve_exact(bytes.saturating_sub(data.len()))?;
                    data.resize(bytes, 0);
                    device.read(self.read_base() + first, &mut data)?;
                    (first, data)
                }
            };
            self.ahead.push(piece);
        }
        let value = self.ahead.last().map_or(ENTRY_FREE, |(_, piece)| {
            u32_at(piece, (index - first) as usize * SECTOR_SIZE + offset)
        });
        Ok(self.classify(value))
    }

    /// Gives back what was read ahead, when nobody goes through many chains any more.
    pub fn forget_ahead(&mut self) {
        self.ahead = Vec::new();
    }

    /// Whether the last cluster of a chain was taken by a repair that has not come to
    /// making something lead to it.
    pub fn is_draft<D: BlockDevice>(&mut self, device: &mut D, cluster: u32) -> Result<bool, FsError> {
        self.check(cluster)?;
        Ok(self.raw(device, cluster)? & ENTRY_MASK == ENTRY_DRAFT)
    }

    /// Reads the entry of a data cluster in one of the FAT copies, whichever of
    /// them count. It comes from the disk, without what is still in the cache.
    pub fn get_from_copy<D: BlockDevice>(&self, device: &mut D, copy: u32, cluster: u32) -> Result<Link, FsError> {
        self.check(cluster)?;
        let mut sector = [0u8; SECTOR_SIZE];
        let index = (cluster / ENTRIES_PER_SECTOR) as u64;
        device.read(self.start + copy as u64 * self.sectors + index, &mut sector)?;
        Ok(self.classify(u32_at(&sector, (cluster % ENTRIES_PER_SECTOR) as usize * 4)))
    }

    /// Whether the disk may not have yet what is known of a cluster.
    pub fn is_changed(&self, cluster: u32) -> bool {
        let index = (cluster / ENTRIES_PER_SECTOR) as u64;
        self.cache.iter().any(|sector| sector.index == index && sector.dirty)
    }

    fn set_raw<D: BlockDevice>(&mut self, device: &mut D, cluster: u32, value: u32) -> Result<(), FsError> {
        self.check(cluster)?;
        let slot = self.slot(device, (cluster / ENTRIES_PER_SECTOR) as u64)?;
        let offset = (cluster % ENTRIES_PER_SECTOR) as usize * 4;
        let sector = &mut self.cache[slot];
        let old = u32::from_le_bytes([
            sector.data[offset],
            sector.data[offset + 1],
            sector.data[offset + 2],
            sector.data[offset + 3],
        ]);
        // The four top bits are reserved and must be preserved.
        let new = (old & !ENTRY_MASK) | (value & ENTRY_MASK);
        if new != old {
            sector.data[offset..offset + 4].copy_from_slice(&new.to_le_bytes());
            sector.dirty = true;
        }
        Ok(())
    }

    /// Makes `cluster` point to `next`.
    pub fn link<D: BlockDevice>(&mut self, device: &mut D, cluster: u32, next: u32) -> Result<(), FsError> {
        self.check(next)?;
        self.set_raw(device, cluster, next)
    }

    /// Marks `cluster` as the last of its chain.
    pub fn mark_end<D: BlockDevice>(&mut self, device: &mut D, cluster: u32) -> Result<(), FsError> {
        self.set_raw(device, cluster, ENTRY_END)
    }

    /// Marks `cluster` as taken by a repair, without anything that leads to it.
    pub fn mark_draft<D: BlockDevice>(&mut self, device: &mut D, cluster: u32) -> Result<(), FsError> {
        self.set_raw(device, cluster, ENTRY_DRAFT)
    }

    /// Notes that the volume was closed and that its disk is all right, as Windows does
    /// ([`super::bpb::says_open`]).
    pub fn mark_closed<D: BlockDevice>(&mut self, device: &mut D) -> Result<(), FsError> {
        let slot = self.slot(device, 0)?;
        let sector = &mut self.cache[slot];
        let old = u32_at(&sector.data[..], SECOND_ENTRY);
        let new = old | CLOSED_AND_SOUND;
        if new != old {
            put_u32(&mut sector.data[..], SECOND_ENTRY, new);
            sector.dirty = true;
        }
        Ok(())
    }

    /// Marks `cluster` as free.
    pub fn mark_free<D: BlockDevice>(&mut self, device: &mut D, cluster: u32) -> Result<(), FsError> {
        self.set_raw(device, cluster, ENTRY_FREE)
    }

    /// Finds a free cluster, searching from `hint` to the end of the volume
    /// and then from its start.
    pub fn find_free<D: BlockDevice>(&mut self, device: &mut D, hint: u32) -> Result<Option<u32>, FsError> {
        let hint = if hint >= 2 && hint < self.cluster_limit { hint } else { 2 };
        for cluster in (hint..self.cluster_limit).chain(2..hint) {
            if self.raw(device, cluster)? & ENTRY_MASK == ENTRY_FREE {
                return Ok(Some(cluster));
            }
        }
        Ok(None)
    }

    /// Reads the FAT from the cluster `first` on and tells `see` what it says about
    /// each, in the order of their numbers, until `see` has seen enough.
    pub fn scan<D: BlockDevice>(
        &mut self,
        device: &mut D,
        first: u32,
        mut see: impl FnMut(u32, Link) -> ControlFlow<()>,
    ) -> Result<(), FsError> {
        // What is seen must include changes that are still in the cache.
        self.flush(device)?;
        let mut buffer = zeros(SCAN_SECTORS as usize * SECTOR_SIZE)?;
        let needed = (self.cluster_limit as u64).div_ceil(ENTRIES_PER_SECTOR as u64);
        let mut sector = (first / ENTRIES_PER_SECTOR) as u64;
        while sector < needed {
            let count = SCAN_SECTORS.min(needed - sector);
            let bytes = &mut buffer[..count as usize * SECTOR_SIZE];
            device.read(self.read_base() + sector, bytes)?;
            for (index, entry) in bytes.as_chunks::<4>().0.iter().enumerate() {
                let cluster = sector * ENTRIES_PER_SECTOR as u64 + index as u64;
                if cluster < first.max(2) as u64 || cluster >= self.cluster_limit as u64 {
                    continue;
                }
                let link = self.classify(u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]));
                if see(cluster as u32, link).is_break() {
                    return Ok(());
                }
            }
            sector += count;
        }
        Ok(())
    }

    /// Counts the free clusters by reading the whole FAT.
    pub fn count_free<D: BlockDevice>(&mut self, device: &mut D) -> Result<u32, FsError> {
        let mut free = 0;
        self.scan(device, 2, |_, link| {
            free += u32::from(link == Link::Free);
            ControlFlow::Continue(())
        })?;
        Ok(free)
    }

    /// Finds `count` free clusters that follow one another, and returns the
    /// first of them. The first place that is long enough is taken.
    pub fn find_free_run<D: BlockDevice>(&mut self, device: &mut D, count: u32) -> Result<Option<u32>, FsError> {
        let mut run = 0;
        let mut found = None;
        self.scan(device, 2, |cluster, link| {
            run = if link == Link::Free { run + 1 } else { 0 };
            if run < count {
                return ControlFlow::Continue(());
            }
            found = Some(cluster + 1 - run);
            ControlFlow::Break(())
        })?;
        Ok(found)
    }

    /// Writes all changed FAT sectors to the disk.
    pub fn flush<D: BlockDevice>(&mut self, device: &mut D) -> Result<(), FsError> {
        for position in 0..self.cache.len() {
            if self.cache[position].dirty {
                self.write_out(device, position)?;
                self.cache[position].dirty = false;
            }
        }
        Ok(())
    }

    /// Whether another FAT copy says something else than the one that is read.
    pub fn differs<D: BlockDevice>(&mut self, device: &mut D, copy: u32) -> Result<bool, FsError> {
        self.flush(device)?;
        let mut own = zeros(SCAN_SECTORS as usize * SECTOR_SIZE)?;
        let mut other = zeros(SCAN_SECTORS as usize * SECTOR_SIZE)?;
        for sector in (0..self.sectors).step_by(SCAN_SECTORS as usize) {
            let bytes = SCAN_SECTORS.min(self.sectors - sector) as usize * SECTOR_SIZE;
            device.read(self.read_base() + sector, &mut own[..bytes])?;
            device.read(self.start + copy as u64 * self.sectors + sector, &mut other[..bytes])?;
            if own[..bytes] != other[..bytes] {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Makes every FAT copy equal to the one that is read, which an
    /// interrupted write can leave them not to be, and on a volume where only
    /// one counts nobody keeps them. Returns the number of sectors that had to
    /// be rewritten.
    ///
    /// Which of them count stays as it is: the copies are not on the medium
    /// yet. [`Self::count_all`] is for afterwards.
    pub fn mirror<D: BlockDevice>(&mut self, device: &mut D, progress: &mut Progress<'_>) -> Result<u64, FsError> {
        self.flush(device)?;
        let base = self.read_base();
        let others: Vec<u64> =
            (0..self.copies as u64).map(|copy| self.start + copy * self.sectors).filter(|&copy| copy != base).collect();
        let mut reference = zeros(SCAN_SECTORS as usize * SECTOR_SIZE)?;
        let mut other = zeros(SCAN_SECTORS as usize * SECTOR_SIZE)?;
        let mut rewritten = 0;
        let mut sector = 0;
        while sector < self.sectors {
            let count = SCAN_SECTORS.min(self.sectors - sector);
            let bytes = count as usize * SECTOR_SIZE;
            device.read(base + sector, &mut reference[..bytes])?;
            for copy in &others {
                let target = copy + sector;
                device.read(target, &mut other[..bytes])?;
                if other[..bytes] != reference[..bytes] {
                    device.write(target, &reference[..bytes])?;
                    rewritten += count;
                }
            }
            sector += count;
            progress.at(sector, self.sectors);
        }
        Ok(rewritten)
    }

    /// From now on every copy counts, and the first one is read. They have to
    /// be equal.
    pub fn count_all(&mut self) {
        self.active = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::MemoryDisk;
    use crate::fat32::bpb;

    fn setup() -> (MemoryDisk, Geometry, FatTable) {
        let sector = bpb::tests::boot_sector(20_000, 1);
        let geometry = bpb::parse(&sector, 20_000).unwrap();
        let disk = MemoryDisk::new(20_000);
        let table = FatTable::new(&geometry);
        (disk, geometry, table)
    }

    #[test]
    fn links_and_classification() {
        let (mut disk, geometry, mut fat) = setup();
        assert_eq!(fat.get(&mut disk, 2), Ok(Link::Free));
        fat.link(&mut disk, 2, 3).unwrap();
        fat.link(&mut disk, 3, 900).unwrap();
        fat.mark_end(&mut disk, 900).unwrap();
        assert_eq!(fat.get(&mut disk, 2), Ok(Link::Next(3)));
        assert_eq!(fat.get(&mut disk, 3), Ok(Link::Next(900)));
        assert_eq!(fat.get(&mut disk, 900), Ok(Link::End));
        fat.mark_free(&mut disk, 3).unwrap();
        assert_eq!(fat.get(&mut disk, 3), Ok(Link::Free));

        let limit = geometry.cluster_limit();
        assert!(fat.get(&mut disk, 0).is_err());
        assert!(fat.get(&mut disk, 1).is_err());
        assert!(fat.get(&mut disk, limit).is_err());
        assert!(fat.link(&mut disk, 2, limit).is_err());
        assert!(fat.link(&mut disk, 2, 1).is_err());
        assert_eq!(fat.classify(ENTRY_BAD), Link::Bad);
        assert_eq!(fat.classify(1), Link::Invalid);
        assert_eq!(fat.classify(limit), Link::Invalid);
        assert_eq!(fat.classify(0x0FFF_FFF8), Link::End);
        assert_eq!(fat.classify(0xF000_0000), Link::Free, "reserved bits are ignored");
    }

    #[test]
    fn reserved_bits_survive() {
        let (mut disk, geometry, mut fat) = setup();
        let offset = geometry.fat_start as usize * 512 + 5 * 4;
        disk.as_mut_slice()[offset..offset + 4].copy_from_slice(&0xA000_0000u32.to_le_bytes());
        fat.link(&mut disk, 5, 6).unwrap();
        fat.flush(&mut disk).unwrap();
        let stored = u32::from_le_bytes(disk.as_slice()[offset..offset + 4].try_into().unwrap());
        assert_eq!(stored, 0xA000_0006);
    }

    #[test]
    fn flush_writes_every_copy() {
        let (mut disk, geometry, mut fat) = setup();
        fat.link(&mut disk, 2, 3).unwrap();
        fat.mark_end(&mut disk, 3).unwrap();
        assert_eq!(disk.writes, 0, "changes stay in the cache until flushed");
        fat.flush(&mut disk).unwrap();
        assert_eq!(disk.writes, 2);
        fat.flush(&mut disk).unwrap();
        assert_eq!(disk.writes, 2, "nothing left to write");
        let first = geometry.fat_start as usize * 512;
        let second = first + geometry.fat_sectors as usize * 512;
        let length = geometry.fat_sectors as usize * 512;
        assert_eq!(disk.as_slice()[first..first + length], disk.as_slice()[second..second + length]);
    }

    #[test]
    fn only_the_active_copy_is_written_without_mirroring() {
        let (mut disk, mut geometry, _) = setup();
        geometry.active_fat = Some(1);
        let mut fat = FatTable::new(&geometry);
        fat.mark_end(&mut disk, 2).unwrap();
        fat.flush(&mut disk).unwrap();
        assert_eq!(disk.writes, 1);
        let second = (geometry.fat_start + geometry.fat_sectors) as usize * 512;
        assert_eq!(disk.as_slice()[second + 8..second + 12], ENTRY_END.to_le_bytes());
        let first = geometry.fat_start as usize * 512;
        assert_eq!(disk.as_slice()[first + 8..first + 12], [0, 0, 0, 0]);
    }

    #[test]
    fn every_copy_gets_what_the_one_that_is_read_has() {
        for active in [None, Some(0), Some(1), Some(2)] {
            let (mut disk, mut geometry, _) = setup();
            geometry.active_fat = active;
            geometry.fat_count = 3;
            let mut fat = FatTable::new(&geometry);
            let length = geometry.fat_sectors as usize * 512;
            let copy = |disk: &MemoryDisk, copy: usize| {
                disk.as_slice()[geometry.fat_start as usize * 512 + copy * length..][..length].to_vec()
            };
            for number in 0..3 {
                let noise = geometry.fat_start as usize * 512 + number * length;
                disk.as_mut_slice()[noise..noise + length].fill(number as u8 + 1);
            }
            let read = active.unwrap_or(0) as usize;
            // What is still in the cache is in all of them as well.
            fat.mark_end(&mut disk, 5).unwrap();
            assert_eq!(fat.mirror(&mut disk, &mut Progress::new(&mut |_| {})), Ok(2 * geometry.fat_sectors), "{active:?}");
            let reference = copy(&disk, read);
            assert_eq!(reference[length - 1], read as u8 + 1);
            assert_eq!(reference[20..24], (0x0FFF_FFFF | (((read as u32 + 1) << 24) & 0xF000_0000)).to_le_bytes());
            assert!((0..3).all(|number| copy(&disk, number) == reference));
            assert_eq!(fat.mirror(&mut disk, &mut Progress::new(&mut |_| {})), Ok(0));

            // Until it is said that all count, one of them is written.
            let writes = disk.writes;
            fat.mark_free(&mut disk, 5).unwrap();
            fat.flush(&mut disk).unwrap();
            assert_eq!(disk.writes - writes, if active.is_some() { 1 } else { 3 });
            fat.mirror(&mut disk, &mut Progress::new(&mut |_| {})).unwrap();
            fat.count_all();
            let writes = disk.writes;
            fat.mark_end(&mut disk, 9).unwrap();
            fat.flush(&mut disk).unwrap();
            assert_eq!(disk.writes - writes, 3);
            assert!((1..3).all(|number| copy(&disk, number) == copy(&disk, 0)));
        }
    }

    #[test]
    fn eviction_keeps_changes() {
        let (mut disk, geometry, mut fat) = setup();
        // Touch far more FAT sectors than the cache holds.
        let step = ENTRIES_PER_SECTOR;
        let touched: Vec<u32> = (0..100).map(|i| 2 + i * step).filter(|&c| c < geometry.cluster_limit()).collect();
        assert!(touched.len() > CACHE_SECTORS * 2);
        for &cluster in &touched {
            fat.mark_end(&mut disk, cluster).unwrap();
        }
        for &cluster in &touched {
            assert_eq!(fat.get(&mut disk, cluster), Ok(Link::End));
        }
        fat.flush(&mut disk).unwrap();
        let mut fresh = FatTable::new(&geometry);
        for &cluster in &touched {
            assert_eq!(fresh.get(&mut disk, cluster), Ok(Link::End));
        }
    }

    #[test]
    fn free_search_and_count() {
        let (mut disk, geometry, mut fat) = setup();
        let total = geometry.cluster_count;
        assert_eq!(fat.count_free(&mut disk), Ok(total));
        assert_eq!(fat.find_free(&mut disk, 2), Ok(Some(2)));
        assert_eq!(fat.find_free(&mut disk, 0), Ok(Some(2)), "a bad hint falls back to the start");
        for cluster in 2..10 {
            fat.mark_end(&mut disk, cluster).unwrap();
        }
        assert_eq!(fat.find_free(&mut disk, 2), Ok(Some(10)));
        assert_eq!(fat.find_free(&mut disk, 500), Ok(Some(500)));
        assert_eq!(fat.count_free(&mut disk), Ok(total - 8), "counting sees cached changes");

        // Fill everything except one cluster below the hint: the search wraps.
        for cluster in 10..geometry.cluster_limit() {
            fat.mark_end(&mut disk, cluster).unwrap();
        }
        fat.mark_free(&mut disk, 7).unwrap();
        assert_eq!(fat.find_free(&mut disk, 5000), Ok(Some(7)));
        fat.mark_end(&mut disk, 7).unwrap();
        assert_eq!(fat.find_free(&mut disk, 5000), Ok(None));
        assert_eq!(fat.count_free(&mut disk), Ok(0));
    }

    #[test]
    fn a_set_of_clusters() {
        let mut set = ClusterSet::new(100).unwrap();
        assert_eq!(set.next(0), None);
        for cluster in [2, 7, 8, 63, 99] {
            assert!(set.insert(cluster));
            assert!(!set.insert(cluster) && set.contains(cluster) && !set.contains(cluster + 1) | (cluster == 7));
        }
        let all: Vec<u32> = core::iter::successors(set.next(0), |last| set.next(last + 1)).collect();
        assert_eq!(all, [2, 7, 8, 63, 99]);
        assert_eq!((set.next(9), set.next(63), set.next(100), set.next(2000)), (Some(63), Some(63), None, None));
        set.remove(63);
        assert!(!set.contains(63));
        assert_eq!(set.next(9), Some(99));
    }

    #[test]
    fn what_is_read_ahead_has_every_change() {
        let (mut disk, geometry, mut fat) = setup();
        let limit = geometry.cluster_limit();
        for cluster in 2..limit - 1 {
            fat.link(&mut disk, cluster, cluster + 1).unwrap();
        }
        fat.flush(&mut disk).unwrap();
        let mut fat = FatTable::new(&geometry);
        let before = disk.reads;
        for cluster in 2..limit - 1 {
            assert_eq!(fat.follow(&mut disk, cluster), Ok(Link::Next(cluster + 1)));
        }
        assert_eq!(disk.reads - before, geometry.fat_sectors.div_ceil(SCAN_SECTORS));

        // In the cache, on the disk, and when the cache has forgotten it again.
        let step = ENTRIES_PER_SECTOR;
        fat.mark_end(&mut disk, 700).unwrap();
        assert_eq!(fat.follow(&mut disk, 700), Ok(Link::End));
        fat.mark_draft(&mut disk, 701).unwrap();
        assert_eq!((fat.follow(&mut disk, 701), fat.is_draft(&mut disk, 701)), (Ok(Link::End), Ok(true)));
        for sector in 10..10 + 2 * CACHE_SECTORS as u32 {
            fat.get(&mut disk, sector * step).unwrap();
        }
        assert_eq!(fat.follow(&mut disk, 700), Ok(Link::End));
        assert_eq!(fat.follow(&mut disk, 701), Ok(Link::End));
        assert_eq!(fat.follow(&mut disk, 702), Ok(Link::Next(703)));
        assert_eq!(fat.is_draft(&mut disk, 700), Ok(false));
        assert!(fat.follow(&mut disk, 1).is_err() && fat.follow(&mut disk, limit).is_err());
    }

    #[test]
    fn fat_copies_that_differ() {
        let (mut disk, geometry, mut fat) = setup();
        fat.mark_end(&mut disk, 5).unwrap();
        assert_eq!(fat.differs(&mut disk, 1), Ok(false));
        let last = (geometry.fat_start + 2 * geometry.fat_sectors) as usize * 512 - 1;
        disk.as_mut_slice()[last] = 1;
        assert_eq!(fat.differs(&mut disk, 1), Ok(true));
        assert_eq!(fat.differs(&mut disk, 0), Ok(false));
    }

    #[test]
    fn free_runs() {
        let (mut disk, geometry, mut fat) = setup();
        let limit = geometry.cluster_limit();
        assert_eq!(fat.find_free_run(&mut disk, 1), Ok(Some(2)));
        assert_eq!(fat.find_free_run(&mut disk, geometry.cluster_count), Ok(Some(2)));
        assert_eq!(fat.find_free_run(&mut disk, geometry.cluster_count + 1), Ok(None));
        // Two gaps, of 7 and of 90 clusters, and the rest, none of which
        // begins or ends with a sector of the FAT.
        for cluster in [9, 100, 101, limit - 50] {
            fat.mark_end(&mut disk, cluster).unwrap();
        }
        assert_eq!(fat.find_free_run(&mut disk, 7), Ok(Some(2)));
        assert_eq!(fat.find_free_run(&mut disk, 8), Ok(Some(10)));
        assert_eq!(fat.find_free_run(&mut disk, 90), Ok(Some(10)));
        assert_eq!(fat.find_free_run(&mut disk, 91), Ok(Some(102)));
        assert_eq!(fat.find_free_run(&mut disk, limit - 50 - 102), Ok(Some(102)));
        assert_eq!(fat.find_free_run(&mut disk, limit - 50 - 101), Ok(None));
    }
}
