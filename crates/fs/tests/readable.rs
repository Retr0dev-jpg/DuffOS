//! What can be read of a folder where a part of it is gone, on both file systems.
//!
//! Somebody who saves his files from a damaged disk must never take a part of a folder for
//! all of it. So one place of a small volume after the other is damaged, and what a listing
//! lacks then has to be told with it ([`FileSystem::list_readable`]); whoever asks for all
//! of a folder ([`FileSystem::list`]) gets an error.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::duff::{self, Duff};
use duffos_fs::fat32::{self, Fat32};
use duffos_fs::{FileSystem, FsError, Listing, Timestamp, WriteMode, path};

const NOW: Timestamp = Timestamp { year: 2026, month: 12, day: 27, hour: 9, minute: 30, second: 0 };

fn clock() -> Timestamp {
    NOW
}

/// A disk with places that it cannot read. It counts how often it was asked for them.
struct Worn {
    disk: MemoryDisk,
    unreadable: Rc<Cell<(u64, u64)>>,
    asked: Rc<Cell<u32>>,
}

impl BlockDevice for Worn {
    fn sector_count(&self) -> u64 {
        self.disk.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let (from, to) = self.unreadable.get();
        if lba < to && lba + (buffer.len() / SECTOR_SIZE) as u64 > from {
            self.asked.set(self.asked.get() + 1);
            return Err(BlockError::DeviceError);
        }
        self.disk.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.disk.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.disk.flush()
    }
}

/// Which places are unreadable, and how often the disk was asked for one of them.
type Knobs = (Rc<Cell<(u64, u64)>>, Rc<Cell<u32>>);

fn worn(image: Vec<u8>) -> (Worn, Knobs) {
    let (unreadable, asked) = (Rc::new(Cell::new((0, 0))), Rc::new(Cell::new(0)));
    let disk = Worn { disk: MemoryDisk::from_vec(image), unreadable: unreadable.clone(), asked: asked.clone() };
    (disk, (unreadable, asked))
}

type Mount = fn(Worn) -> Result<Box<dyn FileSystem>, FsError>;

fn mount_duff(disk: Worn) -> Result<Box<dyn FileSystem>, FsError> {
    Ok(Box::new(Duff::mount(disk, clock)?))
}

fn mount_fat32(disk: Worn) -> Result<Box<dyn FileSystem>, FsError> {
    Ok(Box::new(Fat32::mount(disk, clock)?))
}

/// Puts folders on a volume that take more than one block, or more than one cluster.
fn fill(volume: &mut dyn FileSystem) {
    for folder in ["/many", "/few", "/few/deeper"] {
        volume.create_dir(folder).unwrap();
    }
    for number in 0..600 {
        volume.write(&format!("/many/photo {number:03}"), b"a photo", WriteMode::Replace).unwrap();
    }
    for number in 0..20 {
        volume.write(&format!("/few/deeper/letter {number}"), b"a letter", WriteMode::Replace).unwrap();
    }
    volume.write("/few/notes", b"notes", WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
}

fn duff_image() -> Vec<u8> {
    let mut disk = MemoryDisk::new(16 * 1024 * 1024 / SECTOR_SIZE as u64);
    let format = duff::Format { label: "Photos", id: *b"a volume id, 16!", made: NOW, owner: 1 };
    duff::format(&mut disk, &format, &mut |_, _| {}).unwrap();
    let mut volume = Duff::mount(disk, clock).unwrap();
    fill(&mut volume);
    volume.into_device().into_vec()
}

fn fat32_image() -> Vec<u8> {
    let mut disk = MemoryDisk::new(40 * 1024 * 1024 / SECTOR_SIZE as u64);
    let format = fat32::Format { label: "PHOTOS", serial: 1, hidden_sectors: 0, cluster_bytes: Some(512), made: NOW };
    fat32::format(&mut disk, &format, &mut |_, _| {}).unwrap();
    let mut volume = Fat32::mount(disk, clock).unwrap();
    fill(&mut volume);
    volume.into_device().into_vec()
}

/// What is in each folder, by its path, in the order in which it is there.
type Tree = BTreeMap<String, Vec<String>>;

fn names(listing: &Listing) -> Vec<String> {
    listing.entries.iter().map(|entry| entry.name.clone()).collect()
}

fn whole_tree(volume: &mut dyn FileSystem) -> Tree {
    let mut tree = Tree::new();
    let mut pending = vec![String::from("/")];
    while let Some(folder) = pending.pop() {
        let entries = volume.list(&folder).unwrap();
        pending.extend(entries.iter().filter(|entry| entry.is_dir).map(|entry| path::join(&folder, &entry.name)));
        tree.insert(folder, names(&Listing::whole(entries)));
    }
    tree
}

/// Whether a sector belongs to a folder of either kind, and not to a FAT.
fn is_folder(sector: &[u8]) -> bool {
    let is_name = |slot: &[u8]| slot[11] == 0x0F && slot[12] == 0 && slot[10] != 0xFF;
    &sector[4..8] == b"DFLD" || is_name(sector) && is_name(&sector[64..])
}

/// Goes through all folders and compares them with what was in them. Returns how much was
/// listed, and whether anything was said to be missing.
///
/// Where the damage `can_be_the_end` of a folder, a listing that only lacks the last entries is
/// right as well: nobody can see that there was anything.
fn look(volume: &mut dyn FileSystem, whole: &Tree, can_be_the_end: bool, what: &str) -> (usize, bool) {
    let (mut listed, mut said) = (0, false);
    for (folder, there) in whole {
        match volume.list_readable(folder) {
            Ok(listing) => {
                let found = names(&listing);
                listed += found.iter().filter(|name| there.contains(name)).count();
                let is_cut = can_be_the_end && there.starts_with(&found);
                let is_told = listing.missing.is_some() || found == *there || is_cut;
                assert!(is_told, "{what}: {folder} is not whole, and nothing says so");
                assert_eq!(volume.list(folder).err(), listing.missing, "{what}: {folder}");
                said |= listing.missing.is_some();
                // What is listed can be asked for, and what is not listed is not said not to be there.
                for name in there.iter().step_by(37) {
                    let about = volume.metadata(&path::join(folder, name));
                    if listing.missing.is_none() {
                        assert_eq!(about.is_ok(), found.contains(name), "{what}: {name} in {folder}");
                        continue;
                    }
                    assert!(about != Err(FsError::NotFound), "{what}: {name} in {folder} is said not to exist");
                    assert!(about.is_ok() || !found.contains(name), "{what}: {name} in {folder}: {about:?}");
                }
            }
            Err(error) => {
                // Nothing leads there any more if it was in front of that end.
                let is_told = error.is_of_one_place() || error == FsError::NotFound && can_be_the_end;
                assert!(is_told, "{what}: {folder}: {error:?}");
                said = true;
            }
        }
    }
    (listed, said)
}

/// Damages one piece of `bytes` bytes after the other, in each of two ways, and looks what
/// is said of it.
fn every_place(image: &[u8], mount: Mount, bytes: usize) {
    let whole = whole_tree(&mut *mount(worn(image.to_vec()).0).unwrap());
    let all: usize = whole.values().map(Vec::len).sum();
    let (mut told, mut most_lost) = (0, 0);
    // What is in the files is of no interest here, nor is what has never been written to.
    let is_of_interest = |piece: &[u8]| {
        piece.iter().any(|&byte| byte != 0) && ![&b"a photo"[..], b"a letter", b"notes"].iter().any(|of| piece.starts_with(of))
    };
    for (number, piece) in image.chunks(bytes).enumerate().filter(|(_, piece)| is_of_interest(piece)) {
        for is_unreadable in [true, false] {
            let what = format!("{} bytes at {}, {is_unreadable}", piece.len(), number * bytes);
            let mut damaged = image.to_vec();
            if !is_unreadable {
                damaged[number * bytes..][..bytes].fill(0);
            }
            // In a folder on a FAT32 volume zeros are what was never used.
            let can_be_the_end = !is_unreadable && image[510..512] == [0x55, 0xAA];
            let (disk, (unreadable, _)) = worn(damaged);
            let sectors = (bytes / SECTOR_SIZE) as u64;
            if is_unreadable {
                unreadable.set((number as u64 * sectors, (number as u64 + 1) * sectors));
            }
            // A volume that cannot be opened says that as well.
            let Ok(mut volume) = mount(disk) else { continue };
            let (listed, said) = look(&mut *volume, &whole, can_be_the_end, &what);
            told += u32::from(said);
            most_lost = most_lost.max(all - listed);
        }
    }
    assert!(told > 10 && most_lost > 0, "{told}, {most_lost}");
}

#[test]
fn a_duff_folder_never_lacks_something_without_a_word() {
    every_place(&duff_image(), mount_duff, 4096);
}

#[test]
fn a_fat32_folder_never_lacks_something_without_a_word() {
    every_place(&fat32_image(), mount_fat32, SECTOR_SIZE);
}

/// All names but those that were in the damaged block are listed, the first time and later.
#[test]
fn the_rest_of_a_damaged_duff_folder_is_listed() {
    let mut image = duff_image();
    let blocks: Vec<usize> = (0..image.len() / 4096).filter(|block| &image[block * 4096 + 4..][..4] == b"DFLD").collect();
    // The second block of the folder with six hundred names.
    let last = *blocks.iter().max_by_key(|&&block| image[block * 4096 + 12] as usize * usize::from(image[block * 4096 + 13] == 0)).unwrap();
    image[last * 4096 + 100] ^= 1;
    let mut volume = mount_duff(worn(image).0).unwrap();
    for _ in 0..2 {
        let listing = volume.list_readable("/many").unwrap();
        assert_eq!((listing.entries.len(), listing.missing), (510, Some(FsError::Corrupt("folder"))));
        assert_eq!(volume.list("/many"), Err(FsError::Corrupt("folder")));
    }
    // The volume says that it is damaged, and nothing is changed on it.
    assert!(volume.health().marked && volume.health().read_only.is_some());
    assert!(volume.write("/few/new", b"x", WriteMode::Replace).is_err());
}

/// A disk that cannot read a place is asked for it once for each listing, and not once more
/// for every file that is copied.
#[test]
fn a_disk_is_not_asked_again_for_each_file() {
    for (image, mount) in [(duff_image(), mount_duff as Mount), (fat32_image(), mount_fat32)] {
        let sectors: Vec<_> = (0..image.len() / 512).filter(|at| is_folder(&image[at * 512..][..512])).collect();
        // One of them belongs to the folder with six hundred files.
        let folder = "/many";
        let found = sectors.iter().find_map(|&place| {
            let (disk, (unreadable, asked)) = worn(image.clone());
            let mut volume = mount(disk).unwrap();
            unreadable.set((place as u64, place as u64 + 1));
            let listing = volume.list_readable(folder).ok()?;
            listing.missing.is_some().then_some((volume, unreadable, asked, listing))
        });
        let (mut volume, unreadable, asked, listing) = found.unwrap();
        assert_eq!(listing.missing, Some(FsError::Disk(BlockError::DeviceError)));
        asked.set(0);
        for entry in &listing.entries {
            let mut contents = vec![0; entry.size as usize];
            volume.read_at(&path::join(folder, &entry.name), 0, &mut contents).unwrap();
            assert!(contents.starts_with(b"a "));
        }
        assert!(asked.get() <= 20, "{} requests for {} files", asked.get(), listing.entries.len());
        // Nobody can say that there is no such file, nor make one of that name.
        assert_eq!(volume.metadata(&path::join(folder, "unknown")), Err(FsError::Disk(BlockError::DeviceError)));
        assert!(volume.create_dir(&path::join(folder, "unknown")).is_err());
        // The disk may be able to read it again.
        unreadable.set((0, 0));
        assert_eq!(volume.list_readable(folder).unwrap().missing, None);
        assert_eq!(volume.metadata(&path::join(folder, "unknown")), Err(FsError::NotFound));
    }
}

/// What is behind a hole in a FAT32 folder is there, and can be read.
#[test]
fn what_is_behind_a_hole_is_found() {
    let mut image = fat32_image();
    let sectors: Vec<_> = (0..image.len() / 512).filter(|at| is_folder(&image[at * 512..][..512])).collect();
    image[sectors[3] * 512..][..512].fill(0);
    let mut volume = mount_fat32(worn(image).0).unwrap();
    let listing = volume.list_readable("/many").unwrap();
    assert_eq!(listing.missing, Some(FsError::Corrupt("a part of a folder is gone")));
    assert!((580..600).contains(&listing.entries.len()), "{}", listing.entries.len());
    let mut contents = [0; 7];
    for entry in &listing.entries {
        assert_eq!(volume.read_at(&path::join("/many", &entry.name), 0, &mut contents), Ok(7));
        assert_eq!(&contents, b"a photo");
    }
}

/// A folder of which nobody can see all is not removed as if it were empty: what was in it
/// would be gone, and nobody would have been asked.
#[test]
fn a_folder_that_has_lost_something_is_not_removed() {
    for (image, mount, bytes) in [(duff_image(), mount_duff as Mount, 4096), (fat32_image(), mount_fat32, SECTOR_SIZE)] {
        let is_of_a_folder = |piece: &[u8]| {
            is_folder(&piece[..SECTOR_SIZE]) || piece[..11] == *b".          " || &piece[4..8] == b"DFLD"
        };
        let places: Vec<usize> = (0..image.len() / bytes).filter(|at| is_of_a_folder(&image[at * bytes..][..bytes])).collect();
        assert!(places.len() > 5, "{places:?}");
        for place in places {
            for is_unreadable in [true, false] {
                let mut damaged = image.clone();
                if !is_unreadable {
                    damaged[place * bytes..][..bytes].fill(0);
                }
                let (disk, (unreadable, _)) = worn(damaged);
                let mut volume = mount(disk).unwrap();
                if is_unreadable {
                    let sectors = (bytes / SECTOR_SIZE) as u64;
                    unreadable.set((place as u64 * sectors, (place as u64 + 1) * sectors));
                }
                for folder in ["/many", "/few/deeper", "/few"] {
                    let removed = volume.remove(folder);
                    assert!(removed.is_err(), "{bytes} bytes at {}, {is_unreadable}: {folder} is gone", place * bytes);
                }
            }
        }
    }
}

/// Whether something is a hole takes a way through all folders to find out, on a volume of any
/// size. Nobody waits for that with each file, whichever folder it is in.
#[test]
fn a_hole_is_looked_into_once() {
    let mut image = fat32_image();
    for name in [b"PHOTO", b"LETTE"] {
        // Not where the folder says what it is, for the way through all of them would end there.
        let is_file = |slot: &[u8]| slot.starts_with(name) && slot[11] & 0x08 == 0;
        let holds = |sector: &[u8]| sector[0] != b'.' && sector.chunks(32).any(is_file);
        let first = (0..image.len() / 512).find(|at| holds(&image[at * 512..][..512])).unwrap();
        image[first * 512..][..512].fill(0);
    }
    let fat = u64::from(u16::from_le_bytes([image[14], image[15]]));
    let (disk, (unreadable, asked)) = worn(image);
    let mut volume = mount_fat32(disk).unwrap();
    let folders = ["/many", "/few/deeper"];
    let found = folders.map(|folder| volume.list_readable(folder).unwrap());
    assert!(found.iter().all(|listing| listing.missing.is_some() && listing.entries.len() > 10));
    // A place of the FAT that says of no file where it is.
    unreadable.set((fat + 500, fat + 501));
    for (folder, listing) in folders.iter().zip(&found).cycle().take(8) {
        let mut contents = [0; 7];
        assert_eq!(volume.read_at(&path::join(folder, &listing.entries[5].name), 0, &mut contents), Ok(7));
    }
    assert_eq!(asked.get(), 0);
}

/// Another system can end a folder in front of names that were used before, and what they lead
/// to can be somewhere else by now. That is no damage: a check finds none, so nobody could put
/// a volume in order of which a listing said so.
#[test]
fn what_was_moved_away_is_not_missing() {
    let mut image = fat32_image();
    let mut volume = Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap();
    volume.create_dir("/from").unwrap();
    volume.create_dir("/to").unwrap();
    for name in ["a first letter", "a second letter", "a third letter"] {
        volume.write(&format!("/from/{name}"), b"a letter", WriteMode::Replace).unwrap();
    }
    volume.unmount().unwrap();
    image = volume.into_device().into_vec();
    let before = image.clone();
    let mut volume = Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap();
    for name in ["a second letter", "a third letter"] {
        volume.rename(&format!("/from/{name}"), &format!("/to/{name}")).unwrap();
    }
    volume.unmount().unwrap();
    image = volume.into_device().into_vec();
    // The names are as they were, but for the first of those that went: there the folder ends.
    let place = (0..image.len() / 512)
        .find(|at| {
            let (old, new) = (&before[at * 512..][..512], &image[at * 512..][..512]);
            old[..11] == *b".          " && old != new && new[32 * 5] == 0xE5
        })
        .unwrap();
    let sector = &mut image[place * 512..][..512];
    sector.copy_from_slice(&before[place * 512..][..512]);
    sector[32 * 5] = 0;

    let mut volume = Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap();
    for _ in 0..2 {
        let listing = volume.list_readable("/from").unwrap();
        assert_eq!((names(&listing), listing.missing), (vec!["a first letter".to_string()], None));
        volume.write("/from/a first letter", b"changed", WriteMode::Replace).unwrap();
        assert_eq!(volume.check().unwrap().damage, None);
    }
    assert_eq!(names(&volume.list_readable("/to").unwrap()).len(), 2);
}

/// Nothing goes into a folder with a hole either: whoever writes would take a name behind it for
/// one that is free, and the end of the last new entry for one that nobody needs.
#[test]
fn nothing_is_put_into_a_folder_with_a_hole() {
    let mut image = fat32_image();
    let sectors: Vec<_> = (0..image.len() / 512).filter(|at| is_folder(&image[at * 512..][..512])).collect();
    image[sectors[3] * 512..][..512].fill(0);
    let mut volume = Fat32::mount(MemoryDisk::from_vec(image), clock).unwrap();
    // Nobody has listed it.
    let refused = Err(FsError::Corrupt("a part of a folder is gone"));
    let written: Vec<_> = (0..8).map(|number| volume.write(&format!("/many/new {number}"), b"new", WriteMode::Replace)).collect();
    println!("{written:?}");
    let _ = volume.unmount();
    let mut volume = Fat32::mount(volume.into_device(), clock).unwrap();
    let damage = volume.check().unwrap().damage.unwrap();
    volume.repair(damage, &|_| String::new(), &mut |_| {}).unwrap();
    let there = names(&volume.list_readable("/many").unwrap());
    let photos = there.iter().filter(|name| name.starts_with("photo")).count();
    assert!((580..600).contains(&photos), "{photos}: {there:?}");
    assert_eq!(written, vec![refused; 8]);
    assert_eq!(volume.write("/many/photo 599", b"new", WriteMode::Replace), Ok(()));
}
