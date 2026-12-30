//! Damages the volume of the system in places that there is no second copy of (`option
//! damage`): what a repair is for. One with FAT32 says that it was in use as well.
//!
//! The drivers never write such things, so this does it by itself, and knows no more of a
//! FAT32 volume than it needs for that. On DuffFS a reader finds the place that shares
//! nothing with the driver.
//!
//! The repair can be begun here as well, for the power to go in the middle of it
//! ([`cut_repair_off`]).

use std::io::Cursor;
use std::ops::Range;
use std::path::Path;

use duffos_duff_reader as reader;
use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{Timestamp, VolumeKind};

use super::{ImageFile, SYSTEM_PARTITION, partition_named, zero_sector};
use crate::Result;

const SLOT: usize = 32;
/// The first folder of the volumes that are made here.
const ROOT: u32 = 2;

/// What is wrong with the volume, with paths on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Damage {
    /// The last cluster of a file leads back to its first one.
    Circle(String),
    /// A file says that it is much larger than it is.
    Size(String),
    /// The entry of a folder leads to nothing.
    Folder(String),
    /// The first file goes on in the middle of the second one.
    Crossed(String, String),
    /// Nothing but the mark that a volume has while it is in use.
    Mark,
    /// On DuffFS: there are zeros where it says what this file or folder is.
    Lost(String),
    /// There are zeros in the middle of the names of this folder. The volume does not say that
    /// it was in use: whoever looks into the folder finds it.
    Names(String),
    /// On DuffFS: this folder is lost, and there is not one free block for making it again. This
    /// file has them all, and says that it has one more.
    Crowded(String, String),
}

impl Damage {
    /// The names a script uses for it.
    pub fn parse(words: &[&str]) -> Option<Self> {
        Some(match *words {
            ["circle", file] => Self::Circle(file.into()),
            ["size", file] => Self::Size(file.into()),
            ["folder", folder] => Self::Folder(folder.into()),
            ["crossed", file, other] => Self::Crossed(file.into(), other.into()),
            ["mark"] => Self::Mark,
            ["lost", path] => Self::Lost(path.into()),
            ["names", folder] => Self::Names(folder.into()),
            ["crowded", folder, file] => Self::Crowded(folder.into(), file.into()),
            _ => return None,
        })
    }

    /// Whether it is one that this file system can have.
    pub fn is_one_of(&self, kind: VolumeKind) -> bool {
        match self {
            Self::Names(_) | Self::Size(_) => true,
            Self::Lost(_) | Self::Crowded(..) => kind == VolumeKind::Duff,
            _ => kind == VolumeKind::Fat32,
        }
    }

    /// Does it to the volume of the system on a disk. Returns which bytes of the disk are
    /// others now.
    pub fn apply(&self, image: &Path) -> Result<Vec<Range<u64>>> {
        let partition = partition_named(image, SYSTEM_PARTITION)?;
        let mut disk = ImageFile::open_to_change(image)?;
        let sector = match self {
            Self::Lost(path) => Some(node_sector(disk.contents(&partition)?, path)?),
            Self::Names(folder) => Some(names_sector(disk.contents(&partition)?, folder)?),
            _ => None,
        };
        if let Some(sector) = sector {
            return Ok(vec![zero_sector(image, partition.first_lba + sector)?]);
        }
        let mut bytes = disk.contents(&partition)?;
        let is_changed = match self {
            Self::Crowded(folder, file) => fill_up(&mut bytes, folder, file).map(|()| true)?,
            Self::Size(file) if !is_fat32(&bytes) => enlarge(&mut bytes, file).map(|()| true)?,
            _ => false,
        };
        if is_changed {
            return disk.write_changes(partition.first_lba, &bytes);
        }
        let mut volume = Volume::new(bytes)?;
        self.change(&mut volume)?;
        disk.write_changes(partition.first_lba, &volume.bytes)
    }

    fn change(&self, volume: &mut Volume) -> Result<()> {
        match self {
            Self::Circle(file) => {
                let chain = volume.chain(volume.first(file)?);
                let (first, last) = (chain[0], chain[chain.len() - 1]);
                volume.set_link(last, first);
            }
            Self::Size(file) => {
                let entry = volume.entry(file)?;
                volume.bytes[entry + 28..entry + 32].copy_from_slice(&0x7000_0000u32.to_le_bytes());
            }
            Self::Folder(folder) => {
                let entry = volume.entry(folder)?;
                volume.bytes[entry + 20..entry + 22].fill(0);
                volume.bytes[entry + 26..entry + 28].fill(0);
            }
            Self::Crossed(file, other) => {
                let (chain, into) = (volume.chain(volume.first(file)?), volume.chain(volume.first(other)?));
                volume.set_link(chain[chain.len() / 2], into[into.len() / 2]);
            }
            Self::Mark | Self::Lost(_) | Self::Names(_) | Self::Crowded(..) => {}
        }
        // It was in use when this happened. Nobody would look otherwise.
        volume.bytes[0x41] |= 1;
        Ok(())
    }
}

/// Has the table of a FAT32 volume say that nothing is where a file begins, in both copies.
/// `first`: the sector of the volume the file begins in. The volume does not say that it was in
/// use: only who looks through it finds this, or loses the file to the next one that is written.
pub fn give_up_a_file(volume: Vec<u8>, first: u64) -> Result<Vec<u8>> {
    let mut volume = Volume::new(volume)?;
    let into_the_data = (first as usize * SECTOR_SIZE).checked_sub(volume.data).ok_or("no file begins there")?;
    volume.set_link((into_the_data / volume.cluster_bytes) as u32 + ROOT, 0);
    Ok(volume.bytes)
}

fn is_fat32(volume: &[u8]) -> bool {
    volume[82..].starts_with(b"FAT32")
}

/// What is on a DuffFS volume.
fn read_duff(volume: Vec<u8>) -> Result<reader::Volume> {
    let bytes = volume.len() as u64;
    Ok(reader::read(&mut reader::Part::new(Cursor::new(volume), 0, bytes))?)
}

/// The sector in the middle of the names of a folder.
fn names_sector(volume: Vec<u8>, folder: &str) -> Result<u64> {
    let too_few = || format!("{folder} has too few names for a hole in the middle of them");
    if is_fat32(&volume) {
        let volume = Volume::new(volume)?;
        let chain = volume.chain(volume.first(folder)?);
        let cluster_sectors = volume.cluster_bytes / SECTOR_SIZE;
        let place = chain.len() * cluster_sectors / 2;
        let begin = volume.data + (chain[place / cluster_sectors] as usize - 2) * volume.cluster_bytes;
        let sector = begin / SECTOR_SIZE + place % cluster_sectors;
        let is_used = |sector: usize| volume.bytes[sector * SECTOR_SIZE] != 0;
        // Zeros behind the last name would be no damage.
        return if place > 0 && is_used(sector) && is_used(sector + 1) { Ok(sector as u64) } else { Err(too_few().into()) };
    }
    let found = read_duff(volume)?;
    let node = found.find(folder).ok_or_else(|| format!("there is no {folder} on the volume"))?;
    let blocks: Vec<u32> = node.extents.iter().flat_map(|&(start, count)| start..start + count).collect();
    let middle = blocks.get(blocks.len() / 2).filter(|_| blocks.len() > 1).ok_or_else(too_few)?;
    Ok(u64::from(*middle) * (reader::BLOCK / SECTOR_SIZE) as u64)
}

/// The sector of a DuffFS volume that says what the file or folder with this path is.
fn node_sector(volume: Vec<u8>, path: &str) -> Result<u64> {
    let found = read_duff(volume)?;
    let node = found.find(path).ok_or_else(|| format!("there is no {path} on the volume"))?.number;
    // A node is as large as a sector.
    Ok(u64::from(found.superblock.node_table) * (reader::BLOCK / SECTOR_SIZE) as u64 + u64::from(node))
}

/// Where the size of a file is in its node.
const SIZE: usize = 24;

/// Has a file of a DuffFS volume say that it is larger than it is.
fn enlarge(bytes: &mut [u8], file: &str) -> Result<()> {
    let sector = node_sector(bytes.to_vec(), file)? as usize;
    let volume = read_duff(bytes.to_vec())?;
    let node = &mut bytes[sector * SECTOR_SIZE..][..SECTOR_SIZE];
    node[SIZE + 2] = 1;
    seal(&volume, node, sector as u32 - volume.superblock.node_table * (reader::BLOCK / SECTOR_SIZE) as u32);
    Ok(())
}

/// Gives a file of a DuffFS volume every block that is free, and one that is not there, and
/// loses the folder. No writer of today leaves a volume like that: they keep some blocks aside.
fn fill_up(bytes: &mut [u8], folder: &str, file: &str) -> Result<()> {
    /// Where the extents are in a node, and how many one has.
    const COUNT: usize = 52;
    const COUNT_HERE: usize = 56;
    const EXTENTS: usize = 64;
    const MOST: usize = 14;

    let volume = read_duff(bytes.to_vec())?;
    let node_of = |path: &str| volume.find(path).ok_or_else(|| format!("there is no {path} on the volume"));
    let node_at = |number: u32| volume.superblock.node_table as usize * reader::BLOCK + number as usize * SECTOR_SIZE;
    let (lost, file) = (node_of(folder)?.number, node_of(file)?);
    let mut extents = file.extents.clone();
    for index in 0..volume.superblock.block_map_blocks {
        let block = volume.superblock.block_map + index;
        let map = &mut bytes[block as usize * reader::BLOCK..][..reader::BLOCK];
        for bit in 0..reader::BITS {
            let byte = &mut map[16 + bit as usize / 8];
            if *byte >> (bit % 8) & 1 != 0 {
                continue;
            }
            *byte |= 1 << (bit % 8);
            let number = index * reader::BITS + bit;
            match extents.last_mut() {
                Some((start, count)) if *start + *count == number => *count += 1,
                _ => extents.push((number, 1)),
            }
        }
        seal(&volume, map, block);
    }
    if extents.len() > MOST {
        return Err("what is free on the volume is in too many pieces".into());
    }
    let blocks: u32 = extents.iter().map(|(_, count)| count).sum();
    let node = &mut bytes[node_at(file.number)..][..SECTOR_SIZE];
    node[SIZE..SIZE + 8].copy_from_slice(&((u64::from(blocks) + 1) * reader::BLOCK as u64).to_le_bytes());
    node[COUNT..COUNT + 4].copy_from_slice(&(extents.len() as u32).to_le_bytes());
    node[COUNT_HERE] = extents.len() as u8;
    for (place, (start, count)) in node[EXTENTS..].as_chunks_mut::<8>().0.iter_mut().zip(&extents) {
        place[..4].copy_from_slice(&start.to_le_bytes());
        place[4..].copy_from_slice(&count.to_le_bytes());
    }
    seal(&volume, node, file.number);
    bytes[node_at(lost)..][..SECTOR_SIZE].fill(0);
    Ok(())
}

/// Puts the sum in front of a block or a node that was changed.
fn seal(volume: &reader::Volume, structure: &mut [u8], number: u32) {
    let sum = reader::sum::sum(&volume.superblock.id, number, structure);
    structure[..4].copy_from_slice(&sum.to_le_bytes());
}

/// Begins to repair the volume of the system on a disk, and lets the power go when half of
/// it is written. Returns which bytes of the disk are others now.
pub fn cut_repair_off(image: &Path) -> Result<Vec<Range<u64>>> {
    let partition = partition_named(image, SYSTEM_PARTITION)?;
    let mut disk = ImageFile::open_to_change(image)?;
    let mut volume = disk.contents(&partition)?;
    volume.truncate(partition.sectors() as usize * SECTOR_SIZE);
    let all = begin_repair(volume.clone(), usize::MAX)?.writes;
    let begun = begin_repair(volume, all / 2)?;
    disk.write_changes(partition.first_lba, &begun.disk.into_vec())
}

/// Repairs a volume whose power goes after `most` writes.
fn begin_repair(volume: Vec<u8>, most: usize) -> Result<Mortal> {
    let disk = Mortal { disk: MemoryDisk::from_vec(volume), writes: 0, most };
    let mut volume = Fat32::open(disk, || Timestamp::EPOCH).map_err(|e| e.to_string())?.0;
    let report = volume.check().map_err(|e| e.to_string())?;
    let damage = report.damage.ok_or("there is nothing to repair on the volume")?;
    // Without power nobody hears what has become of it.
    let _ = volume.repair(damage, &|_| "This was written before the power went.\n".into(), &mut |_| {});
    Ok(volume.into_device())
}

/// A disk to which nothing is written any more from some moment on.
struct Mortal {
    disk: MemoryDisk,
    writes: usize,
    most: usize,
}

impl BlockDevice for Mortal {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> std::result::Result<(), BlockError> {
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> std::result::Result<(), BlockError> {
        self.writes += 1;
        if self.writes > self.most { Ok(()) } else { self.disk.write(lba, data) }
    }

    fn flush(&mut self) -> std::result::Result<(), BlockError> {
        self.disk.flush()
    }
}

struct Volume {
    bytes: Vec<u8>,
    /// Where the two FATs are, and where the first cluster is.
    fats: [usize; 2],
    data: usize,
    cluster_bytes: usize,
}

impl Volume {
    fn new(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() < SECTOR_SIZE || !bytes[82..].starts_with(b"FAT32") {
            return Err("option damage is about a FAT32 volume (option file-system fat32)".into());
        }
        let number = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        let sector = number(11);
        let (first, length) = (number(14) * sector, number(36) * sector);
        let (data, cluster_bytes) = (first + 2 * length, bytes[13] as usize * sector);
        Ok(Self { bytes, fats: [first, first + length], data, cluster_bytes })
    }

    fn link(&self, cluster: u32) -> u32 {
        let at = self.fats[0] + cluster as usize * 4;
        u32::from_le_bytes([self.bytes[at], self.bytes[at + 1], self.bytes[at + 2], self.bytes[at + 3]]) & 0x0FFF_FFFF
    }

    fn set_link(&mut self, cluster: u32, next: u32) {
        for fat in self.fats {
            let at = fat + cluster as usize * 4;
            self.bytes[at..at + 4].copy_from_slice(&next.to_le_bytes());
        }
    }

    fn chain(&self, first: u32) -> Vec<u32> {
        let mut clusters = vec![first];
        loop {
            match self.link(clusters[clusters.len() - 1]) {
                0..2 | 0x0FFF_FFF7.. => return clusters,
                // It goes in a circle already.
                _ if clusters.len() * 4 > self.fats[1] - self.fats[0] => return clusters,
                next => clusters.push(next),
            }
        }
    }

    fn first(&self, path: &str) -> Result<u32> {
        let entry = self.entry(path)?;
        let half = |at: usize| u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]]) as u32;
        match half(entry + 20) << 16 | half(entry + 26) {
            0 => Err(format!("{path} has nothing in it").into()),
            first => Ok(first),
        }
    }

    /// Where the short entry of a path is. Every name in it has to be one of eight letters
    /// at the most, and three behind a dot.
    fn entry(&self, path: &str) -> Result<usize> {
        let mut folder = ROOT;
        let mut found = None;
        for name in path.split('/').filter(|name| !name.is_empty()) {
            let (stem, ending) = name.split_once('.').unwrap_or((name, ""));
            let short = format!("{stem:8}{ending:3}").to_ascii_uppercase();
            let slots = self.chain(folder).into_iter().flat_map(|cluster| {
                let begin = self.data + (cluster as usize - 2) * self.cluster_bytes;
                (begin..begin + self.cluster_bytes).step_by(SLOT)
            });
            let entry = slots.filter(|&slot| self.bytes[slot + 11] & 0x08 == 0).find(|&slot| self.bytes[slot..].starts_with(short.as_bytes()));
            let entry = entry.ok_or_else(|| format!("there is no {path} with a short name on the volume"))?;
            let half = |at: usize| u16::from_le_bytes([self.bytes[entry + at], self.bytes[entry + at + 1]]) as u32;
            folder = half(20) << 16 | half(26);
            found = Some(entry);
        }
        found.ok_or_else(|| "the root folder has no entry".into())
    }
}

#[cfg(test)]
mod tests {
    use duffos_fs::duff::Duff;
    use duffos_fs::{FileSystem, FsError};

    use super::*;
    use crate::disks::files::{change, new_volume};

    #[test]
    fn every_damage_is_one_for_the_check() {
        let mut sound = new_volume(VolumeKind::Fat32, 80 * 2048, 512, "TEST").unwrap();
        change(&mut sound, |files| {
            files.make_folder("/Home")?;
            files.put("/Home/one.txt", &[1; 9000])?;
            files.put("/Home/two.txt", &[2; 9000])
        })
        .unwrap();
        let damages = [
            (&["circle", "/Home/one.txt"][..], "two chains share a cluster"),
            (&["size", "/home/two.txt"], "file is shorter than its size"),
            (&["folder", "/Home"], "folder has no valid first cluster"),
            (&["crossed", "/Home/one.txt", "/Home/two.txt"], "two chains share a cluster"),
        ];
        for (words, damage) in damages {
            let mut volume = Volume::new(sound.clone()).unwrap();
            Damage::parse(words).unwrap().change(&mut volume).unwrap();
            let clock = || duffos_fs::Timestamp::EPOCH;
            let mut opened = Fat32::open(MemoryDisk::from_vec(volume.bytes), clock).unwrap().0;
            assert!(opened.was_dirty());
            assert_eq!(opened.check().unwrap().damage, Some(damage), "{words:?}");

            let volume = opened.into_device().into_vec();
            let all = begin_repair(volume.clone(), usize::MAX).unwrap();
            let half = begin_repair(volume, all.writes / 2).unwrap();
            let is_in_repair = |disk| Fat32::open(disk, clock).unwrap().0.is_in_repair();
            assert_eq!((is_in_repair(all.disk), is_in_repair(half.disk)), (false, true), "{words:?}");
        }
        let mut volume = Volume::new(sound.clone()).unwrap();
        Damage::parse(&["mark"]).unwrap().change(&mut volume).unwrap();
        let mut opened = Fat32::open(MemoryDisk::from_vec(volume.bytes), || duffos_fs::Timestamp::EPOCH).unwrap().0;
        assert_eq!((opened.was_dirty(), opened.check().unwrap().damage), (true, None));
        assert_eq!(Damage::parse(&["crossed", "/one"]), None);
        assert!(begin_repair(sound.clone(), 9).is_err());
        assert!(Volume::new(sound).unwrap().entry("/Home/three.txt").is_err());
    }

    #[test]
    fn a_hole_in_the_names_of_a_folder_is_met_by_whoever_lists_it() {
        for kind in [VolumeKind::Fat32, VolumeKind::Duff] {
            let mut volume = new_volume(kind, 80 * 2048, 512, "TEST").unwrap();
            change(&mut volume, |files| {
                files.put("/Few/one.txt", b"one")?;
                (1..=600).try_for_each(|number| files.put(&format!("/Many/{number:03}.txt"), b"one"))
            })
            .unwrap();
            assert!(names_sector(volume.clone(), "/Few").is_err());
            let sector = names_sector(volume.clone(), "/Many").unwrap() as usize;
            volume[sector * SECTOR_SIZE..][..SECTOR_SIZE].fill(0);
            let listing = match kind {
                VolumeKind::Fat32 => {
                    Fat32::mount(MemoryDisk::from_vec(volume), || Timestamp::EPOCH).unwrap().list_readable("/Many")
                }
                VolumeKind::Duff => {
                    Duff::mount(MemoryDisk::from_vec(volume), || Timestamp::EPOCH).unwrap().list_readable("/Many")
                }
            };
            let listing = listing.unwrap();
            assert!(matches!(listing.missing, Some(FsError::Corrupt(_))));
            assert!((300..600).contains(&listing.entries.len()), "{}", listing.entries.len());
        }
    }

    #[test]
    fn a_file_can_be_shorter_than_it_says_on_duff() {
        let mut volume = new_volume(VolumeKind::Duff, 80 * 2048, 512, "TEST").unwrap();
        change(&mut volume, |files| files.put("/Post/one.txt", b"one")).unwrap();
        enlarge(&mut volume, "/Post/one.txt").unwrap();
        let mut volume = Duff::mount(MemoryDisk::from_vec(volume), || Timestamp::EPOCH).unwrap();
        assert_eq!(volume.check(false, &mut |_| {}).unwrap().shortened.first, ["/Post/one.txt"]);
    }

    #[test]
    fn a_crowded_volume_can_only_be_repaired_without_the_file() {
        let mut volume = new_volume(VolumeKind::Duff, 80 * 2048, 512, "TEST").unwrap();
        change(&mut volume, |files| {
            files.put("/Post/one.txt", b"one")?;
            files.put("/film.avi", b"much")
        })
        .unwrap();
        fill_up(&mut volume, "/Post", "/film.avi").unwrap();
        let mut volume = Duff::mount(MemoryDisk::from_vec(volume), || Timestamp::EPOCH).unwrap();
        assert_eq!(volume.info().unwrap().free_bytes, 0);
        let report = volume.check(false, &mut |_| {}).unwrap();
        assert_eq!((report.left_out.first, report.has_no_room), (vec!["/film.avi".into()], false));
        assert_eq!(volume.check(true, &mut |_| {}), Err(FsError::NoSpace));
        volume.may_leave_out();
        assert_eq!(volume.check(true, &mut |_| {}).unwrap().recovered.count, 1);
    }

    #[test]
    fn what_is_lost_on_duff_is_what_the_path_says() {
        let mut volume = new_volume(VolumeKind::Duff, 80 * 2048, 512, "TEST").unwrap();
        change(&mut volume, |files| {
            files.put("/Home/one.txt", b"one")?;
            files.put("/Home/two.txt", b"two")
        })
        .unwrap();
        let sector = node_sector(volume.clone(), "/Home/two.txt").unwrap() as usize;
        assert!(node_sector(volume.clone(), "/Home/three.txt").is_err());
        volume[sector * SECTOR_SIZE..][..SECTOR_SIZE].fill(0);
        let mut volume = Duff::mount(MemoryDisk::from_vec(volume), || Timestamp::EPOCH).unwrap();
        assert!(volume.metadata("/Home/one.txt").is_ok());
        assert!(matches!(volume.metadata("/Home/two.txt"), Err(FsError::Corrupt(_))));
        assert_eq!(volume.check(false, &mut |_| {}).unwrap().lost.count, 1);
    }
}
