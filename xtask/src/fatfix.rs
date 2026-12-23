//! Puts right what the `fatfs` crate (version 0.3.6) gets wrong when it
//! makes a folder.
//!
//! Every folder but the root folder starts with two entries: `.`, which
//! stands for the folder itself, and `..`, which stands for its parent and
//! holds the cluster number 0 if that is the root folder. `fatfs` gives each
//! of the two a long-name entry of its own, so that they end up in the second
//! and the fourth place, and it writes the real cluster number of the root
//! folder. Linux, the UEFI firmware and DuffOS read such a folder without a
//! word. `fsck.vfat` reports every one of them as damaged, and a reader that
//! goes by the book may do worse.
//!
//! [`tidy_folders`] goes through a volume that has just been written and
//! rewrites the start of each folder: `.` first, `..` second, their long-name
//! entries gone, everything behind them moved up by two places. No cluster
//! is taken or given back, so the file allocation tables stay as they are.

use crate::Result;

/// Size of a folder entry.
const ENTRY: usize = 32;
const ATTR_VOLUME_LABEL: u8 = 0x08;
const ATTR_FOLDER: u8 = 0x10;
/// Marks an entry that carries a piece of the long name of the next one.
const ATTR_LONG_NAME: u8 = 0x0F;
const NAME_DOT: &[u8; 11] = b".          ";
const NAME_DOT_DOT: &[u8; 11] = b"..         ";
/// First byte of an entry behind which a folder has no more entries.
const END_OF_FOLDER: u8 = 0x00;
/// First byte of an entry that was removed.
const REMOVED: u8 = 0xE5;

/// Where things are on a FAT32 volume, as its boot sector says.
struct Layout {
    cluster_bytes: usize,
    /// Byte offset of the first file allocation table.
    fat_offset: usize,
    /// Byte offset of cluster 2, the first one.
    data_offset: usize,
    /// One more than the highest cluster number.
    cluster_limit: u32,
    root_cluster: u32,
}

fn u16_at(bytes: &[u8], offset: usize) -> usize {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

impl Layout {
    fn read(volume: &[u8]) -> Result<Self> {
        if volume.len() < 512 || volume[510..512] != [0x55, 0xAA] {
            return Err("the volume has no boot sector".into());
        }
        let sector_bytes = u16_at(volume, 11);
        let cluster_bytes = volume[13] as usize * sector_bytes;
        let fat_bytes = u32_at(volume, 36) as usize * sector_bytes;
        let fat_offset = u16_at(volume, 14) * sector_bytes;
        let data_offset = fat_offset + volume[16] as usize * fat_bytes;
        let volume_bytes = u32_at(volume, 32) as usize * sector_bytes;
        if cluster_bytes == 0 || fat_bytes == 0 || data_offset >= volume_bytes || volume_bytes > volume.len() {
            return Err("the boot sector of the volume does not describe a FAT32 volume".into());
        }
        let clusters = (volume_bytes - data_offset) / cluster_bytes;
        if fat_bytes / 4 < clusters + 2 {
            return Err("the file allocation table of the volume is too small for it".into());
        }
        Ok(Self {
            cluster_bytes,
            fat_offset,
            data_offset,
            cluster_limit: clusters as u32 + 2,
            root_cluster: u32_at(volume, 44),
        })
    }

    /// The clusters of the folder or file that starts at `first`, in order.
    fn chain(&self, volume: &[u8], first: u32) -> Result<Vec<u32>> {
        let mut clusters = Vec::new();
        let mut cluster = first;
        loop {
            if cluster < 2 || cluster >= self.cluster_limit || clusters.len() as u32 >= self.cluster_limit {
                return Err(format!("the chain of clusters from {first} does not end").into());
            }
            clusters.push(cluster);
            let next = u32_at(volume, self.fat_offset + cluster as usize * 4) & 0x0FFF_FFFF;
            if next >= 0x0FFF_FFF8 {
                return Ok(clusters);
            }
            cluster = next;
        }
    }

    fn cluster_range(&self, cluster: u32) -> std::ops::Range<usize> {
        let start = self.data_offset + (cluster as usize - 2) * self.cluster_bytes;
        start..start + self.cluster_bytes
    }
}

/// The cluster a folder entry points to.
fn first_cluster(entry: &[u8]) -> u32 {
    (u16_at(entry, 20) as u32) << 16 | u16_at(entry, 26) as u32
}

fn set_first_cluster(entry: &mut [u8], cluster: u32) {
    entry[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
    entry[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
}

/// Finds the entry named `name` at the start of a folder, behind nothing but
/// the pieces of a long name, and returns its place. `from` is the place the
/// search starts at.
fn find_behind_long_name(folder: &[u8], from: usize, name: &[u8; 11]) -> Option<usize> {
    let mut place = from;
    loop {
        let entry = folder.get(place * ENTRY..(place + 1) * ENTRY)?;
        if entry[11] == ATTR_LONG_NAME && entry[0] != END_OF_FOLDER && entry[0] != REMOVED {
            place += 1;
        } else if &entry[..11] == name && entry[11] & ATTR_FOLDER != 0 {
            return Some(place);
        } else {
            return None;
        }
    }
}

/// Rewrites the start of a folder, given as the contents of all its
/// clusters: `.` and `..` come first and point to `own` and `parent_link`.
/// Returns whether anything had to change.
fn tidy_start(folder: &mut [u8], own: u32, parent_link: u32) -> Result<bool> {
    let wrong = || format!("the folder at cluster {own} does not start with the entries . and ..");
    let dot = find_behind_long_name(folder, 0, NAME_DOT).ok_or_else(wrong)?;
    let dot_dot = find_behind_long_name(folder, dot + 1, NAME_DOT_DOT).ok_or_else(wrong)?;
    if first_cluster(&folder[dot * ENTRY..]) != own {
        return Err(format!("the entry . of the folder at cluster {own} points somewhere else").into());
    }

    let mut start = [0u8; 2 * ENTRY];
    start[..ENTRY].copy_from_slice(&folder[dot * ENTRY..(dot + 1) * ENTRY]);
    start[ENTRY..].copy_from_slice(&folder[dot_dot * ENTRY..(dot_dot + 1) * ENTRY]);
    set_first_cluster(&mut start[ENTRY..], parent_link);
    if dot == 0 && dot_dot == 1 && folder[..2 * ENTRY] == start {
        return Ok(false);
    }

    // What follows `..` moves up to the third place. The places this leaves
    // at the end hold nothing, which is also how a folder ends.
    let rest = (dot_dot + 1) * ENTRY;
    let kept = folder.len() - rest;
    folder.copy_within(rest.., 2 * ENTRY);
    folder[2 * ENTRY + kept..].fill(0);
    folder[..2 * ENTRY].copy_from_slice(&start);
    Ok(true)
}

/// The folders a folder contains, as the clusters they start at.
fn subfolders(folder: &[u8]) -> Vec<u32> {
    let mut found = Vec::new();
    for entry in folder.as_chunks::<ENTRY>().0 {
        if entry[0] == END_OF_FOLDER {
            break;
        }
        let name = &entry[..11];
        let attributes = entry[11];
        let is_folder =
            attributes != ATTR_LONG_NAME && attributes & ATTR_VOLUME_LABEL == 0 && attributes & ATTR_FOLDER != 0;
        if entry[0] != REMOVED && is_folder && name != NAME_DOT && name != NAME_DOT_DOT {
            found.push(first_cluster(entry));
        }
    }
    found
}

/// Puts the start of every folder of a FAT32 volume right, as described at
/// the top of this file, and returns how many folders had to be changed.
pub fn tidy_folders(volume: &mut [u8]) -> Result<usize> {
    let layout = Layout::read(volume)?;
    let mut changed = 0;
    let mut visited = 0u32;
    // (first cluster, what its `..` has to hold; nothing for the root folder)
    let mut pending: Vec<(u32, Option<u32>)> = vec![(layout.root_cluster, None)];
    while let Some((first, parent_link)) = pending.pop() {
        visited += 1;
        if visited > layout.cluster_limit {
            return Err("the folders of the volume contain each other".into());
        }
        let clusters = layout.chain(volume, first)?;
        let mut folder = Vec::with_capacity(clusters.len() * layout.cluster_bytes);
        for &cluster in &clusters {
            folder.extend_from_slice(&volume[layout.cluster_range(cluster)]);
        }
        if let Some(parent_link) = parent_link
            && tidy_start(&mut folder, first, parent_link)?
        {
            changed += 1;
            for (&cluster, contents) in clusters.iter().zip(folder.chunks_exact(layout.cluster_bytes)) {
                volume[layout.cluster_range(cluster)].copy_from_slice(contents);
            }
        }
        // In a `..` entry the root folder is cluster 0, whatever its number.
        let link = if first == layout.root_cluster { 0 } else { first };
        pending.extend(subfolders(&folder).into_iter().map(|child| (child, Some(link))));
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::{Cursor, Read, Write};

    use super::*;
    use crate::image::{USUAL_SECTOR_BYTES, format_fat32};

    /// Every file and folder of a volume as `fatfs` reads it: the path, and
    /// the contents of a file.
    type Tree = BTreeMap<String, Option<Vec<u8>>>;

    fn tree(volume: &mut [u8]) -> Tree {
        fn walk(dir: &fatfs::Dir<'_, Cursor<&mut [u8]>>, prefix: &str, tree: &mut Tree) {
            for entry in dir.iter() {
                let entry = entry.unwrap();
                let name = entry.file_name();
                if name == "." || name == ".." {
                    continue;
                }
                let path = format!("{prefix}/{name}");
                if entry.is_dir() {
                    tree.insert(path.clone(), None);
                    walk(&entry.to_dir(), &path, tree);
                } else {
                    let mut contents = Vec::new();
                    entry.to_file().read_to_end(&mut contents).unwrap();
                    tree.insert(path, Some(contents));
                }
            }
        }
        let fs = fatfs::FileSystem::new(Cursor::new(volume), fatfs::FsOptions::new()).unwrap();
        let mut tree = Tree::new();
        walk(&fs.root_dir(), "", &mut tree);
        tree
    }

    /// Folders below the root folder of [`volume`].
    const FOLDERS: usize = 7;
    /// Files of [`volume`].
    const FILES: usize = 1 + 1 + 1 + 6 + 40 + 1;

    /// A volume as the build tool makes it, with folders of every kind:
    /// in the root folder and deeper, empty, exactly full, and longer than
    /// one cluster.
    fn volume() -> Vec<u8> {
        let mut volume = format_fat32(72_000, USUAL_SECTOR_BYTES, b"TIDY TEST  ").unwrap();
        {
            let fs = fatfs::FileSystem::new(&mut volume, fatfs::FsOptions::new()).unwrap();
            fill(&fs.root_dir());
            fs.unmount().unwrap();
        }
        volume.into_inner()
    }

    fn fill<T: fatfs::ReadWriteSeek>(root: &fatfs::Dir<'_, T>) {
        fn write<T: fatfs::ReadWriteSeek>(dir: &fatfs::Dir<'_, T>, name: &str, contents: &[u8]) {
            let mut file = dir.create_file(name).unwrap();
            file.write_all(contents).unwrap();
        }
        write(root, "at the top.txt", b"top");
        root.create_dir("empty").unwrap();
        let one = root.create_dir("one").unwrap();
        write(&one, "a file with quite a long name.txt", b"long");
        let two = one.create_dir("two").unwrap();
        let three = two.create_dir("three and a long name for a folder").unwrap();
        write(&three, "DEEP.TXT", &[7u8; 3000]);
        // Four entries for `.` and `..` and two for each file: 16 in all,
        // which is a cluster of 512 bytes to the last place.
        let full = root.create_dir("full").unwrap();
        for number in 0..6 {
            write(&full, &format!("f{number}.txt"), format!("file {number}").as_bytes());
        }
        let large = root.create_dir("large").unwrap();
        for number in 0..40 {
            write(&large, &format!("file number {number}.txt"), format!("contents {number}").as_bytes());
        }
        write(&large.create_dir("inside").unwrap(), "x", b"x");
    }

    /// Checks every folder of a volume, without the code above: `.` comes
    /// first and points to the folder, `..` comes second and points to its
    /// parent, and neither name appears anywhere else. Returns the number of
    /// folders below the root folder.
    fn check_starts(volume: &[u8]) -> usize {
        let sector = u16::from_le_bytes([volume[11], volume[12]]) as usize;
        let cluster_bytes = volume[13] as usize * sector;
        let fat = u16::from_le_bytes([volume[14], volume[15]]) as usize * sector;
        let fat_bytes = u32::from_le_bytes(volume[36..40].try_into().unwrap()) as usize * sector;
        let data = fat + volume[16] as usize * fat_bytes;
        let root = u32::from_le_bytes(volume[44..48].try_into().unwrap());
        let cluster_of = |slot: &[u8]| {
            (u16::from_le_bytes([slot[20], slot[21]]) as u32) << 16 | u16::from_le_bytes([slot[26], slot[27]]) as u32
        };

        let mut folders = 0;
        let mut pending = vec![(root, None::<u32>)];
        while let Some((first, parent)) = pending.pop() {
            let mut slots: Vec<&[u8]> = Vec::new();
            let mut cluster = first;
            while cluster < 0x0FFF_FFF8 {
                let start = data + (cluster as usize - 2) * cluster_bytes;
                slots.extend(volume[start..start + cluster_bytes].as_chunks::<32>().0.iter().map(|slot| &slot[..]));
                let entry = fat + cluster as usize * 4;
                cluster = u32::from_le_bytes(volume[entry..entry + 4].try_into().unwrap()) & 0x0FFF_FFFF;
            }
            let used = slots.iter().position(|slot| slot[0] == 0).unwrap_or(slots.len());
            assert!(slots[used..].iter().all(|slot| slot.iter().all(|&byte| byte == 0)), "something follows the end");
            let mut names = slots[..used].iter().filter(|slot| slot[11] != 0x0F);
            if let Some(parent) = parent {
                folders += 1;
                assert_eq!(&slots[0][..11], b".          ", "first entry of the folder at {first}");
                assert_eq!(cluster_of(slots[0]), first);
                assert_eq!(&slots[1][..11], b"..         ", "second entry of the folder at {first}");
                assert_eq!(cluster_of(slots[1]), if parent == root { 0 } else { parent });
                assert_eq!(slots[0][11] & 0x10, 0x10);
                assert_eq!(slots[1][11] & 0x10, 0x10);
                names.next();
                names.next();
            }
            for slot in names {
                assert_ne!(slot[0], b'.', "a further entry . or .. in the folder at {first}");
                if slot[11] & 0x18 == 0x10 {
                    pending.push((cluster_of(slot), Some(first)));
                }
            }
        }
        folders
    }

    #[test]
    fn fatfs_makes_folders_that_need_it() {
        // If this fails, `fatfs` has changed and this file may go.
        let volume = volume();
        let layout = Layout::read(&volume).unwrap();
        let root = &volume[layout.cluster_range(layout.root_cluster)];
        let child = &volume[layout.cluster_range(subfolders(root)[0])];
        assert_eq!(child[11], ATTR_LONG_NAME);
        assert_eq!(&child[ENTRY..ENTRY + 11], NAME_DOT);
        assert_eq!(child[2 * ENTRY + 11], ATTR_LONG_NAME);
        assert_eq!(&child[3 * ENTRY..3 * ENTRY + 11], NAME_DOT_DOT);
        assert_eq!(first_cluster(&child[3 * ENTRY..]), layout.root_cluster);
    }

    #[test]
    fn every_folder_starts_with_dot_and_dot_dot_afterwards() {
        let mut volume = volume();
        assert_eq!(tidy_folders(&mut volume).unwrap(), FOLDERS);
        assert_eq!(check_starts(&volume), FOLDERS);
    }

    #[test]
    fn files_and_folders_are_what_they_were() {
        let mut volume = volume();
        let before = tree(&mut volume);
        assert_eq!(before.len(), FOLDERS + FILES);
        assert_eq!(before["/one/two/three and a long name for a folder/DEEP.TXT"], Some(vec![7u8; 3000]));
        let tables = {
            let layout = Layout::read(&volume).unwrap();
            volume[..layout.data_offset].to_vec()
        };
        tidy_folders(&mut volume).unwrap();
        assert!(tree(&mut volume) == before, "a file or a folder is not what it was");
        assert!(volume[..tables.len()] == tables[..], "the boot sector or a table has changed");
    }

    #[test]
    fn a_full_folder_gets_its_end_back() {
        let mut volume = volume();
        let layout = Layout::read(&volume).unwrap();
        let root = volume[layout.cluster_range(layout.root_cluster)].to_vec();
        let full = subfolders(&root)
            .into_iter()
            .find(|&cluster| {
                let contents = &volume[layout.cluster_range(cluster)];
                layout.chain(&volume, cluster).unwrap().len() == 1 && contents[contents.len() - ENTRY] != 0
            })
            .expect("no folder fills its cluster to the last place");
        tidy_folders(&mut volume).unwrap();
        let contents = &volume[layout.cluster_range(full)];
        assert_ne!(contents[contents.len() - 3 * ENTRY], 0);
        assert!(contents[contents.len() - 2 * ENTRY..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn a_tidy_volume_is_left_alone() {
        let mut volume = volume();
        tidy_folders(&mut volume).unwrap();
        let once = volume.clone();
        assert_eq!(tidy_folders(&mut volume).unwrap(), 0);
        assert!(volume == once);
    }

    #[test]
    fn a_folder_that_starts_with_something_else_is_reported() {
        let mut volume = volume();
        let layout = Layout::read(&volume).unwrap();
        let root = volume[layout.cluster_range(layout.root_cluster)].to_vec();
        let child = layout.cluster_range(subfolders(&root)[0]);
        // The entry `.` gets another name.
        volume[child.start + ENTRY] = b'X';
        let error = tidy_folders(&mut volume).unwrap_err().to_string();
        assert!(error.contains("does not start with the entries . and .."), "{error}");
    }
}
