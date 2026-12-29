//! The files on a volume that is in memory, whichever file system it has: to fill
//! the volumes of the images, and to look at what a machine has left on a disk.
//!
//! FAT32 is written and read with the `fatfs` crate, which shares nothing with the
//! driver of the kernel. Nobody else has made anything for DuffFS, so the driver of
//! the kernel does it here as well. What that driver writes is held against the
//! document of the format elsewhere, by a reader that was written from it.

use std::io::{Cursor, Read, Write};

pub use duffos_fs::access::FIRST_USER;
use duffos_fs::access::on_a_new_system;
use duffos_fs::block::MemoryDisk;
use duffos_fs::duff::{self, BLOCKS_ASIDE, Duff, Format};
use duffos_fs::probe::{self, Content};
use duffos_fs::{Access, FileSystem, FsError, Timestamp, VolumeKind, WriteMode};

use crate::image::format_fat32;
use crate::{Result, fatfix};

/// When everything on a DuffFS volume of an image was made, so that two images
/// from the same files are the same.
const MADE: Timestamp = Timestamp { year: 2026, month: 1, day: 1, hour: 0, minute: 0, second: 0 };
/// The number of the DuffFS volume of an image. Those of the partitions in
/// `image.rs` look like it.
const DUFF_ID: [u8; 16] = [
    0xD0, 0xFF, 0x05, 0xDA, 0x5C, 0x20, 0x4D, 0x1F, 0x80, 0x03, 0x44, 0x55, 0x46, 0x46, 0x4F, 0x53,
];
/// What a script calls the file systems.
pub fn kind_of(name: &str) -> Result<VolumeKind> {
    match name {
        "fat32" => Ok(VolumeKind::Fat32),
        "duff" => Ok(VolumeKind::Duff),
        _ => Err(format!("the file systems are fat32 and duff, not {name:?}").into()),
    }
}

/// What the log calls them.
pub fn name_of(kind: VolumeKind) -> &'static str {
    match kind {
        VolumeKind::Fat32 => "FAT32",
        VolumeKind::Duff => "DuffFS",
    }
}

/// Something in a folder: its name, whether it is a folder, and its size in bytes.
pub type Entry = (String, bool, u64);

/// The files of a volume. The paths are those of the system, from the root on.
pub trait Files {
    /// Makes a folder, with those on its way. One that is there stays as it is.
    fn make_folder(&mut self, path: &str) -> Result<()>;

    /// Writes a file, in the place of one that is there, and makes the folders on
    /// its way.
    fn put(&mut self, path: &str, contents: &[u8]) -> Result<()>;

    fn read(&mut self, path: &str) -> Result<Vec<u8>>;

    fn list(&mut self, path: &str) -> Result<Vec<Entry>>;

    /// Whose something is and who may do what with it, as [`rights`] writes it.
    fn rights(&mut self, path: &str) -> Result<String>;

    /// Gives something to somebody, who may do no more with it than these rights say.
    fn set_rights(&mut self, path: &str, rights: Access) -> Result<()>;

    fn kind(&self) -> VolumeKind;

    /// How many bytes at the end of the volume hold nothing, on one that was just
    /// filled: there everything lies together at the start.
    fn free_at_the_end(&mut self) -> Result<u64>;
}

/// Makes an empty volume of `sectors` sectors, for a disk whose own sectors have
/// `sector_bytes` bytes.
pub fn new_volume(kind: VolumeKind, sectors: u64, sector_bytes: u32, label: &str) -> Result<Vec<u8>> {
    numbered_volume(kind, sectors, sector_bytes, label, 0)
}

/// The same with a number of its own, by which it is told from others with the same name.
pub fn numbered_volume(
    kind: VolumeKind,
    sectors: u64,
    sector_bytes: u32,
    label: &str,
    number: u8,
) -> Result<Vec<u8>> {
    match kind {
        VolumeKind::Fat32 => {
            let mut padded = [b' '; 11];
            padded[..label.len()].copy_from_slice(label.as_bytes());
            let mut volume = format_fat32(sectors, sector_bytes, &padded)?.into_inner();
            if number > 0 {
                // In the boot sector, and in its copy.
                for sector in [0, 6] {
                    let serial = 0x5D0F_0000 | u32::from(number);
                    volume[sector * sector_bytes as usize + 67..][..4].copy_from_slice(&serial.to_le_bytes());
                }
            }
            Ok(volume)
        }
        VolumeKind::Duff => {
            let mut disk = MemoryDisk::new(sectors);
            let mut id = DUFF_ID;
            id[0] ^= number;
            let format = Format { label, id, made: MADE, owner: FIRST_USER };
            duff::format(&mut disk, &format, &mut |_, _| {}).map_err(|e| e.to_string())?;
            Ok(disk.into_vec())
        }
    }
}

/// Lets `work` change the files of a volume.
pub fn change<T>(volume: &mut Vec<u8>, work: impl FnOnce(&mut dyn Files) -> Result<T>) -> Result<T> {
    let (done, kind) = open(volume, work)?;
    if kind == VolumeKind::Fat32 {
        fatfix::tidy_folders(volume)?;
    }
    Ok(done)
}

/// Lets `work` look at the files of a volume. It is a copy in memory: what a
/// journal still has to do is done there.
pub fn look_at<T>(mut volume: Vec<u8>, work: impl FnOnce(&mut dyn Files) -> Result<T>) -> Result<T> {
    open(&mut volume, work).map(|(done, _)| done)
}

fn open<T>(volume: &mut Vec<u8>, work: impl FnOnce(&mut dyn Files) -> Result<T>) -> Result<(T, VolumeKind)> {
    let mut disk = MemoryDisk::from_vec(std::mem::take(volume));
    let kind = match probe::look(&mut disk).map_err(|e| e.to_string())? {
        Content::Duff => VolumeKind::Duff,
        // If it is something else, `fatfs` says so.
        _ => VolumeKind::Fat32,
    };
    let done = match kind {
        VolumeKind::Fat32 => {
            *volume = disk.into_vec();
            let fs = fatfs::FileSystem::new(Cursor::new(&mut volume[..]), fatfs::FsOptions::new())?;
            let done = work(&mut Fat(&fs))?;
            fs.unmount()?;
            done
        }
        VolumeKind::Duff => {
            let mut duff = Duff::mount(disk, || MADE).map_err(|e| e.to_string())?;
            let done = work(&mut Driven(&mut duff))?;
            duff.unmount().map_err(|e| e.to_string())?;
            *volume = duff.into_device().into_vec();
            done
        }
    };
    Ok((done, kind))
}

/// What `fatfs` makes of a volume.
struct Fat<'a, 'v>(&'a fatfs::FileSystem<Cursor<&'v mut [u8]>>);

impl<'a, 'v> Fat<'a, 'v> {
    /// The folder at `path`, made with the folders on its way if it is not there.
    fn folder(&self, path: &str) -> Result<fatfs::Dir<'a, Cursor<&'v mut [u8]>>> {
        let mut folder = self.0.root_dir();
        for name in path.split('/').filter(|name| !name.is_empty()) {
            // Opens the folder if it is there already.
            folder = folder.create_dir(name)?;
        }
        Ok(folder)
    }
}

impl Files for Fat<'_, '_> {
    fn kind(&self) -> VolumeKind {
        VolumeKind::Fat32
    }

    fn make_folder(&mut self, path: &str) -> Result<()> {
        self.folder(path).map(drop)
    }

    fn put(&mut self, path: &str, contents: &[u8]) -> Result<()> {
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut file = self.folder(folders)?.create_file(name)?;
        file.truncate()?;
        file.write_all(contents)?;
        file.flush()?;
        Ok(())
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        let mut file = self.0.root_dir().open_file(path.trim_start_matches('/'))?;
        let mut contents = Vec::new();
        file.read_to_end(&mut contents)?;
        Ok(contents)
    }

    fn rights(&mut self, path: &str) -> Result<String> {
        Err(format!("{path}: FAT32 has no place for rights").into())
    }

    fn set_rights(&mut self, path: &str, _: Access) -> Result<()> {
        self.rights(path).map(drop)
    }

    fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        let path = path.trim_matches('/');
        let root = self.0.root_dir();
        let folder = if path.is_empty() { root } else { root.open_dir(path)? };
        let mut entries = Vec::new();
        for entry in folder.iter() {
            let entry = entry?;
            let name = entry.file_name();
            if name != "." && name != ".." {
                entries.push((name, entry.is_dir(), entry.len()));
            }
        }
        Ok(entries)
    }

    fn free_at_the_end(&mut self) -> Result<u64> {
        let room = self.0.stats()?;
        Ok(u64::from(room.free_clusters()) * u64::from(room.cluster_size()))
    }
}

/// What a driver of the kernel makes of a volume.
pub struct Driven<'a>(pub &'a mut dyn FileSystem);

/// What the owner can do, what all others can, and the number of the owner: "rw r- 2".
pub fn rights(access: Access) -> String {
    let can = |right, letter| if access.mode & right != 0 { letter } else { '-' };
    let letters = [
        can(Access::OWNER_READS, 'r'),
        can(Access::OWNER_WRITES, 'w'),
        ' ',
        can(Access::OTHERS_READ, 'r'),
        can(Access::OTHERS_WRITE, 'w'),
    ];
    format!("{} {}", letters.iter().collect::<String>(), access.owner)
}

impl Files for Driven<'_> {
    fn kind(&self) -> VolumeKind {
        self.0.kind()
    }

    fn make_folder(&mut self, path: &str) -> Result<()> {
        let mut whole = String::new();
        for name in path.split('/').filter(|name| !name.is_empty()) {
            whole.push('/');
            whole.push_str(name);
            match self.0.metadata(&whole) {
                Ok(found) if found.is_dir => {}
                Ok(_) => return Err(format!("{whole}: {}", FsError::NotAFolder).into()),
                Err(FsError::NotFound) => {
                    self.0.create_dir(&whole).map_err(|e| format!("{whole}: {e}"))?;
                    // What is made in them has the same from the folder.
                    if let Some(access) = on_a_new_system(&whole).filter(|_| self.kind() == VolumeKind::Duff) {
                        self.0.set_access(&whole, access).map_err(|e| format!("{whole}: {e}"))?;
                    }
                }
                Err(error) => return Err(format!("{whole}: {error}").into()),
            }
        }
        Ok(())
    }

    fn put(&mut self, path: &str, contents: &[u8]) -> Result<()> {
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        self.make_folder(folders)?;
        let path = format!("{folders}/{name}");
        Ok(self.0.write(&path, contents, WriteMode::Replace).map_err(|e| format!("{path}: {e}"))?)
    }

    fn rights(&mut self, path: &str) -> Result<String> {
        self.0.access(path).map(rights).map_err(|error| format!("{path}: {error}").into())
    }

    fn set_rights(&mut self, path: &str, rights: Access) -> Result<()> {
        self.0.set_access(path, rights).map_err(|error| format!("{path}: {error}").into())
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        let said = |error: FsError| format!("{path}: {error}");
        let found = self.0.metadata(path).map_err(said)?;
        if found.is_dir {
            return Err(said(FsError::IsAFolder).into());
        }
        // On a damaged volume a file can say that it is longer than any can be.
        let room = self.0.info().map_err(said)?.total_bytes;
        if found.size > room {
            return Err(format!("{path} has {} bytes, and the volume only {room}", found.size).into());
        }
        let mut contents = vec![0; usize::try_from(found.size)?];
        let mut length = 0;
        while length < contents.len() {
            match self.0.read_at(path, length as u64, &mut contents[length..]).map_err(said)? {
                0 => return Err(format!("{path} ends after {length} of its {} bytes", contents.len()).into()),
                count => length += count,
            }
        }
        Ok(contents)
    }

    fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        let entries = self.0.list(path).map_err(|e| format!("{path}: {e}"))?;
        Ok(entries.into_iter().map(|entry| (entry.name, entry.is_dir, entry.size)).collect())
    }

    fn free_at_the_end(&mut self) -> Result<u64> {
        let info = self.0.info().map_err(|e| e.to_string())?;
        // The last block of a DuffFS volume is the copy of its superblock, and some that are free do
        // not count as room for files.
        let behind = if self.0.kind() == VolumeKind::Duff { 1 + BLOCKS_ASIDE } else { 0 };
        Ok(info.free_bytes + u64::from(behind) * u64::from(info.cluster_bytes))
    }
}

#[cfg(test)]
mod tests {
    use duffos_fs::block::SECTOR_SIZE;

    use super::*;

    const SECTORS: u64 = 40 * 1024 * 1024 / SECTOR_SIZE as u64;

    #[test]
    fn both_file_systems_take_and_give_the_same_files() {
        for kind in [VolumeKind::Fat32, VolumeKind::Duff] {
            let mut volume = new_volume(kind, SECTORS, 512, "TRIED").unwrap();
            let large = vec![7; 100_000];
            change(&mut volume, |files| {
                files.make_folder("/Home/Empty")?;
                files.put("Old Programs/2026/a file with a long name.txt", b"first")?;
                files.put("/old programs/2026/A FILE with a long name.txt", b"second")?;
                files.put("/large.bin", &large)
            })
            .unwrap();
            // Neither has room for a file in the place of a folder, or below a file.
            for path in ["/Home/Empty", "/large.bin/more"] {
                assert!(change(&mut volume.clone(), |files| files.put(path, b"x")).is_err(), "{kind:?} {path}");
            }
            assert_eq!(probe::kind_to_open(&mut MemoryDisk::from_vec(volume.clone()), kind), kind);
            look_at(volume, |files| {
                assert_eq!(files.read("/OLD programs/2026/a file with a long name.txt")?, b"second");
                assert_eq!(files.read("large.bin")?, large);
                assert!(files.read("/nothing").is_err() && files.read("/Home").is_err());
                let mut names = files.list("/")?;
                names.sort();
                let entry = |name: &str, is_dir, size| (String::from(name), is_dir, size);
                assert_eq!(
                    names,
                    [entry("Home", true, 0), entry("Old Programs", true, 0), entry("large.bin", false, 100_000)]
                );
                assert_eq!(files.list("/Home/Empty/")?, []);
                assert!(files.list("/large.bin").is_err());
                Ok(())
            })
            .unwrap();
        }
    }

    #[test]
    fn two_duff_volumes_with_the_same_files_are_the_same() {
        let make = || {
            let mut volume = new_volume(VolumeKind::Duff, SECTORS, 512, "DUFFOS").unwrap();
            change(&mut volume, |files| files.put("/Home/Documents/plan.txt", b"to do")).unwrap();
            volume
        };
        assert!(make() == make());
    }

    #[test]
    fn the_file_systems_have_names() {
        assert_eq!((kind_of("fat32").unwrap(), kind_of("duff").unwrap()), (VolumeKind::Fat32, VolumeKind::Duff));
        assert!(kind_of("ntfs").is_err());
    }
}
