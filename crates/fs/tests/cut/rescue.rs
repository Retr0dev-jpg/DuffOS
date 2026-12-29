//! Volumes whose boot sector or first FAT is damaged, and what the second
//! copies are good for.
//!
//! Two things have to hold. A volume that has a good copy of everything comes
//! back as it was, whatever moment of that the power is cut at, on a disk that
//! brings its writes to the medium in any order. And a volume that has not is
//! left exactly as it is.

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE, Whole};
use duffos_fs::fat32::{Fat32, Rescue};
use duffos_fs::{FileSystem, FsError, WriteMode};

use super::cut::Rng;
use super::cut::disk::{Contents, CutDisk, Event, Order, each_cut};
use super::cut::model::{Tree, difference, driver_tree, try_driver_tree};
use super::cut::restart;
use super::power_cuts::{start_damaged, start_with_second_copies, volume_with_a_history};
use super::{Strictness, check, clock, format_small, format_small_with, mount, unmount};

const BOOT: Rescue = Rescue { boot_sector: true, fat: false, not_put_back: None };
const FAT: Rescue = Rescue { boot_sector: false, fat: true, not_put_back: None };
const BOTH: Rescue = Rescue { boot_sector: true, fat: true, not_put_back: None };

/// A volume, and where everything is on it. Its sectors have 512 bytes, and so
/// have its clusters.
#[derive(Clone)]
struct Volume {
    image: Vec<u8>,
    /// First sector and number of sectors of a FAT.
    fat: usize,
    fat_sectors: usize,
}

impl Volume {
    fn new(image: Vec<u8>) -> Self {
        let number = |at: usize| u16::from_le_bytes([image[at], image[at + 1]]) as usize;
        Self { fat: number(14), fat_sectors: number(36), image }
    }

    /// One with a history, that was unmounted.
    fn sound() -> Self {
        Self::new(volume_with_a_history())
    }

    /// The same, said to be in use when the power went.
    fn marked(&self) -> Self {
        self.with(|image| image[0x41] |= 1)
    }

    fn with(&self, change: impl FnOnce(&mut Vec<u8>)) -> Self {
        let mut image = self.image.clone();
        change(&mut image);
        Self { image, ..self.clone() }
    }

    fn with_sector(&self, sector: usize, contents: &[u8]) -> Self {
        self.with(|image| image[sector * SECTOR_SIZE..][..contents.len()].copy_from_slice(contents))
    }

    /// A sector of the volume full of noise.
    fn with_noise(&self, sector: usize) -> Self {
        self.with_sector(sector, &Rng::new(sector as u64).bytes(SECTOR_SIZE))
    }

    /// With something else in the first FAT behind a cluster.
    fn with_link(&self, cluster: u32, next: u32) -> Self {
        self.with(|image| {
            let at = self.fat * SECTOR_SIZE + cluster as usize * 4;
            image[at..at + 4].copy_from_slice(&next.to_le_bytes());
        })
    }

    fn link(&self, cluster: u32) -> u32 {
        let at = self.fat * SECTOR_SIZE + cluster as usize * 4;
        u32::from_le_bytes(self.image[at..at + 4].try_into().unwrap())
    }

    /// The clusters of a file, by the first FAT.
    fn chain(&self, path: &str) -> Vec<u32> {
        let mut volume = mount(self.image.clone());
        let runs = volume.runs(path).unwrap();
        let data = self.fat + 2 * self.fat_sectors;
        runs.iter().flat_map(|&(first, count)| (0..count).map(move |index| (first as usize - data + 2) as u32 + index)).collect()
    }

    fn tree(&self) -> Tree {
        driver_tree(&mut mount(self.image.clone()))
    }
}

/// Opens a volume, checks it if that is due and unmounts it. Returns what was
/// taken from second copies, by the opening and by the check, and the volume.
fn put_right(image: Vec<u8>) -> (Option<Rescue>, Option<Rescue>, Vec<u8>) {
    let (mut volume, opening) = Fat32::open(MemoryDisk::from_vec(image), clock).unwrap();
    assert_eq!(volume.was_dirty() && volume.is_marked_dirty(), volume.was_dirty());
    let mut checking = None;
    if volume.was_dirty() {
        let report = volume.check().unwrap();
        assert_eq!(report.damage, None);
        checking = report.rescue;
    }
    (opening, checking, unmount(volume))
}

/// The volume with something wrong with it that the second copies are good for,
/// and which of them.
fn damaged(sound: &Volume) -> Vec<(&'static str, Volume, Rescue)> {
    let boot = &sound.image[..SECTOR_SIZE];
    let other_volume = format_small(500);
    let fat = sound.fat;
    let all_of_fat = |byte: u8| {
        let place = fat * SECTOR_SIZE..(fat + sound.fat_sectors) * SECTOR_SIZE;
        sound.with(|image| image[place].fill(byte))
    };
    let with_boot = |change: &dyn Fn(&mut [u8])| {
        let mut sector = boot.to_vec();
        change(&mut sector);
        sound.with_sector(0, &sector)
    };
    let marked = sound.marked();
    let folder = marked.chain("/pieces.bin")[0];
    vec![
        ("no boot sector", sound.with_sector(0, &[0; SECTOR_SIZE]), BOOT),
        ("noise for a boot sector", sound.with_noise(0), BOOT),
        ("a boot sector without its end", with_boot(&|sector| sector[256..].fill(0)), BOOT),
        ("no sectors in a cluster", with_boot(&|sector| sector[13] = 0), BOOT),
        ("a volume larger than its partition", with_boot(&|sector| sector[33] = 0xFF), BOOT),
        ("a FAT of another size", with_boot(&|sector| sector[36] += 1), BOOT),
        ("the boot sector of another volume", sound.with_sector(0, &other_volume[..SECTOR_SIZE]), BOOT),
        ("no beginning of the FAT", sound.with_sector(fat, &[0; SECTOR_SIZE]), FAT),
        ("noise for the beginning of the FAT", sound.with_noise(fat), FAT),
        ("no FAT", all_of_fat(0), FAT),
        ("ones for a FAT", all_of_fat(0xFF), FAT),
        ("neither boot sector nor FAT", all_of_fat(0).with_sector(0, &[0; SECTOR_SIZE]), BOTH),
        ("noise for both", all_of_fat(0).with_noise(0).with_noise(fat), BOTH),
        ("neither boot sector nor second FAT", sound.with_noise(0).with_noise(fat + sound.fat_sectors), BOOT),
        // The rest shows only when everything is looked at.
        ("a hole in the FAT", marked.with(|image| image[fat * SECTOR_SIZE..][100..].iter_mut().take(200).for_each(|byte| *byte = 0)), FAT),
        ("noise where nothing is", marked.with_noise(fat + sound.fat_sectors - 1), FAT),
        ("a chain that ends in the middle", marked.with_link(folder, 0x0FFF_FFFF), FAT),
        ("a chain that runs in a circle", marked.with_link(folder, folder), FAT),
    ]
}

#[test]
fn a_volume_comes_back_from_its_second_copies() {
    let sound = Volume::sound();
    let tree = sound.tree();
    for (what, volume, needed) in damaged(&sound) {
        let (opening, checking, image) = put_right(volume.image.clone());
        assert_eq!(opening.or(checking), Some(needed), "{what}");
        assert!(opening.is_none() || checking.is_none(), "{what}");
        check(&image, Strictness::Clean);
        assert!(driver_tree(&mut mount(image.clone())) == tree, "{what}");
        // Everything is as before, but for the hint where there is room.
        let mut same = image.clone();
        let hint = SECTOR_SIZE + 492..SECTOR_SIZE + 496;
        same[hint.clone()].copy_from_slice(&sound.image[hint]);
        assert!(same == sound.image, "{what}: something else was changed");
        // The next start has nothing to do.
        let (volume, rescue) = Fat32::open(MemoryDisk::from_vec(image), clock).unwrap();
        assert!(rescue.is_none() && !volume.was_dirty(), "{what}");
    }
}

#[test]
fn the_boot_sector_comes_back_where_the_second_fat_does_not_help() {
    let sound = Volume::sound();
    let tree = sound.tree();
    let no_boot = sound.with_sector(0, &[0; SECTOR_SIZE]);
    let second = sound.fat + sound.fat_sectors;
    for (what, volume) in [
        ("its beginning is lost", no_boot.with_noise(second)),
        // The first sectors of the two are not the same then.
        ("it is damaged further on", no_boot.with_noise(second + 1).with(|image| image[second * SECTOR_SIZE + 9] ^= 1)),
        ("it is lost", no_boot.with(|image| image[second * SECTOR_SIZE..][..sound.fat_sectors * SECTOR_SIZE].fill(0))),
    ] {
        let (opening, checking, image) = put_right(volume.image);
        assert_eq!((opening, checking), (Some(BOOT), None), "{what}");
        check(&image, Strictness::Clean);
        assert!(driver_tree(&mut mount(image)) == tree, "{what}");
    }

    // A volume that has one FAT from the beginning: the second one is a part of
    // the reserved sectors here, in front of it.
    let single = sound.with(|image| {
        for boot in [0, 6 * SECTOR_SIZE] {
            image[boot + 14..boot + 16].copy_from_slice(&(second as u16).to_le_bytes());
            image[boot + 16] = 1;
        }
    });
    let image = single.with_sector(0, &[0; SECTOR_SIZE]).image;
    let (opening, checking, image) = put_right(image);
    assert_eq!((opening, checking), (Some(BOOT), None));
    assert!(image[..SECTOR_SIZE] == single.image[..SECTOR_SIZE]);
    assert!(driver_tree(&mut mount(image)) == tree);
}

#[test]
fn a_volume_that_is_in_order_is_opened_and_not_written_to() {
    let sound = Volume::sound();
    let one_fat = sound.with(|image| {
        // Only the second one counts, and the first is not kept.
        image[40] = 0x81;
        image[sound.fat * SECTOR_SIZE..][..SECTOR_SIZE].fill(0);
    });
    let without_copies = sound.with(|image| image[6 * SECTOR_SIZE..8 * SECTOR_SIZE].fill(0));
    // Nothing that is looked at says that the second FAT is damaged; it stays
    // the affair of the first check.
    let bad_second = sound.with_noise(sound.fat + sound.fat_sectors);
    for volume in [&sound, &one_fat, &without_copies, &bad_second] {
        let (mut opened, rescue) = Fat32::open(MemoryDisk::from_vec(volume.image.clone()), clock).unwrap();
        assert_eq!(rescue, None);
        assert!(!opened.was_dirty());
        assert!(driver_tree(&mut opened) == sound.tree());
        assert_eq!(opened.into_device().writes, 0);
    }
}

#[test]
fn a_folder_that_has_lost_its_end_is_missed() {
    // The first FAT says that a folder ends where its second cluster begins.
    // That is no damage by itself: the folder is full, and some clusters belong
    // to nothing. The second FAT knows more.
    let mut volume = mount(format_small(4096));
    volume.create_dir("/crowd").unwrap();
    for index in 0..40 {
        volume.write(&format!("/crowd/{index}"), &[index; 700], WriteMode::Replace).unwrap();
    }
    let sound = Volume::new(unmount(volume));
    let first = (2..).find(|&cluster| sound.link(cluster) & 0x0FFF_FFFF != 0x0FFF_FFFF).unwrap();
    let cut = sound.marked().with_link(first, 0x0FFF_FFFF);
    let mut damaged = mount(cut.image.clone());
    let end = FsError::Corrupt("a folder does not end where its chain does");
    assert_eq!(damaged.list("/crowd"), Err(end));
    let left = damaged.list_readable("/crowd").unwrap();
    assert!(left.entries.len() < 40 && left.missing == Some(end));
    let (opening, checking, image) = put_right(cut.image.clone());
    assert_eq!((opening, checking), (None, Some(FAT)));
    check(&image, Strictness::Clean);
    assert!(driver_tree(&mut mount(image)) == sound.tree());

    // The same when a power cut has left it so in both, before the folder was
    // to grow. Then it is nothing but a lost cluster.
    let mut volume = mount(format_small(4096));
    volume.create_dir("/full").unwrap();
    (0..14).for_each(|index| volume.write(&format!("/full/{index}"), b"", WriteMode::Replace).unwrap());
    let full = Volume::new(unmount(volume));
    let lost = full.marked().with_link(900, 0x0FFF_FFFF);
    assert_eq!(put_right(lost.image.clone()).1, None, "only the first FAT was written by then");
    let both = lost.with(|image| {
        let fat = lost.fat * SECTOR_SIZE..(lost.fat + lost.fat_sectors) * SECTOR_SIZE;
        image.copy_within(fat.clone(), fat.end);
    });
    let (_, checking, image) = put_right(both.image);
    assert_eq!(checking, None);
    assert_eq!(check(&image, Strictness::Clean).lost_clusters, 0);
}

#[test]
fn a_fat_full_of_lost_chains_does_not_take_forever() {
    // A folder that says nothing of its end, and thousands of clusters that
    // could be the rest of it, by the first FAT or by both.
    let mut volume = mount(format_small(20_000));
    volume.create_dir("/full").unwrap();
    (0..14).for_each(|index| volume.write(&format!("/full/{index}"), b"", WriteMode::Replace).unwrap());
    let sound = Volume::new(unmount(volume));
    let first = sound.marked().with(|image| {
        let fat = &mut image[sound.fat * SECTOR_SIZE..][..sound.fat_sectors * SECTOR_SIZE];
        fat[1000 * 4..16_000 * 4].fill(0xFF);
    });
    let both = first.with(|image| {
        let fat = sound.fat * SECTOR_SIZE..(sound.fat + sound.fat_sectors) * SECTOR_SIZE;
        image.copy_within(fat.clone(), fat.end);
    });
    for (what, volume) in [("the first", &first), ("both", &both)] {
        let disk = Counting { inner: MemoryDisk::from_vec(volume.image.clone()), reads: 0 };
        let (mut opened, _) = Fat32::open(disk, clock).unwrap();
        let report = opened.check().unwrap();
        assert_eq!((report.damage, report.rescue, report.reclaimed_clusters), (None, None, 15_000), "{what}");
        opened.unmount().unwrap();
        let disk = opened.into_device();
        assert!(disk.reads < 1000, "{what}: {}", disk.reads);
        check(disk.inner.as_slice(), Strictness::Clean);
    }
}

/// A disk that counts how often something is read from it.
struct Counting {
    inner: MemoryDisk,
    reads: usize,
}

impl BlockDevice for Counting {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.reads += 1;
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}

/// Every volume here has something wrong with it that nobody can put right
/// without a guess.
#[test]
fn what_is_not_understood_is_left_alone() {
    let sound = Volume::sound();
    let no_boot = sound.with_sector(0, &[0; SECTOR_SIZE]);
    let second = sound.fat + sound.fat_sectors;
    let no_fat = sound.with_sector(sound.fat, &[0; SECTOR_SIZE]);
    let elsewhere = Volume::new(format_small(500));
    let marks = |volume: &Volume, marks: &[(usize, &[u8])]| {
        volume.with(|image| marks.iter().for_each(|&(at, mark)| image[at..at + mark.len()].copy_from_slice(mark)))
    };
    let refused = [
        ("both boot sectors", no_boot.with_noise(6)),
        ("both FATs", no_fat.with_sector(second, &[0; SECTOR_SIZE])),
        ("the first FAT, and something in the second", no_fat.with_noise(second + 1)),
        ("all of it", no_boot.with_noise(sound.fat).with_noise(second)),
        // The volume has been made anew without its copies.
        ("the copy of an older volume", no_boot.with_sector(6, &elsewhere.image[..SECTOR_SIZE])),
        ("a copy that belongs elsewhere", no_boot.with_sector(6, &[0; SECTOR_SIZE]).with_sector(12, &sound.image[..SECTOR_SIZE])),
        // Something else is on the partition now, and the copy is still there.
        ("ext4", marks(&no_boot, &[(1080, &[0x53, 0xEF])])),
        ("NTFS", marks(&no_boot, &[(3, b"NTFS    "), (510, &[0x55, 0xAA])])),
        ("a volume of its own kind", marks(&no_boot, &[(SECTOR_SIZE, &[0; SECTOR_SIZE])])),
        // Only one FAT, and the boot sector says so, or that only one counts.
        ("one FAT", no_boot.with(|image| image[6 * SECTOR_SIZE + 16] = 1)),
        ("a FAT that nobody has kept", no_fat.with(|image| image[40] = 0x80)),
    ];
    for (what, volume) in refused {
        let mut disk = MemoryDisk::from_vec(volume.image.clone());
        let expected = Fat32::mount(&mut disk, clock).err().unwrap();
        assert_eq!(Fat32::open(&mut disk, clock).err(), Some(expected), "{what}");
        assert_eq!(disk.writes, 0, "{what}");
        assert!(disk.as_slice() == volume.image, "{what}");
    }

    // The damage is deeper, or in a place that has no second copy. The check
    // says so and touches nothing.
    let chain = sound.chain("/pieces.bin");
    let old_second = |change: &dyn Fn(&Volume) -> Volume| {
        // What the change makes of the first FAT goes to the second one.
        let other = change(&sound);
        let fat = |image: &[u8]| image[sound.fat * SECTOR_SIZE..second * SECTOR_SIZE].to_vec();
        sound.marked().with_sector(second, &fat(&other.image)).with_link(chain[1], 0)
    };
    let stay_damaged = [
        ("both", old_second(&|sound| sound.with_link(chain[1], 0))),
        ("a second FAT where a file was longer", old_second(&|sound| {
            sound.with_link(*chain.last().unwrap(), 500).with_link(500, 0x0FFF_FFFF)
        })),
        ("a second FAT with nonsense in it", old_second(&|sound| sound.with_link(500, 1))),
        ("a second FAT where a cluster of a file is free", old_second(&|sound| sound.with_link(chain[2], 0))),
    ];
    for (what, volume) in stay_damaged {
        let (mut opened, rescue) = Fat32::open(MemoryDisk::from_vec(volume.image.clone()), clock).unwrap();
        assert_eq!(rescue, None, "{what}");
        let report = opened.check().unwrap();
        assert_eq!((report.damage, report.rescue), (Some("cluster chain runs into free space"), None), "{what}");
        opened.unmount().unwrap();
        let disk = opened.into_device();
        assert_eq!(disk.writes, 0, "{what}");
        assert!(disk.as_slice() == volume.image, "{what}");
    }
}

#[test]
fn sectors_of_any_size() {
    for sector_bytes in [512, 1024, 2048, 4096] {
        let mut volume = Fat32::mount(MemoryDisk::from_vec(format_small_with(1024, sector_bytes)), clock).unwrap();
        volume.create_dir("/dir").unwrap();
        volume.write("/dir/file.bin", &[7u8; 50_000], WriteMode::Replace).unwrap();
        let sound = unmount(volume);
        let tree = driver_tree(&mut mount(sound.clone()));
        let fat = 32 * sector_bytes;
        for (damage, needed) in [(vec![0], BOOT), (vec![fat], FAT), (vec![0, fat], BOTH)] {
            let mut image = sound.clone();
            damage.iter().for_each(|&at| image[at..at + sector_bytes].fill(0xA5));
            // On a disk that writes nothing but whole sectors of its own.
            let disk = MemoryDisk::from_vec(image).with_sectors_of(sector_bytes as u32);
            let (mut volume, rescue) = Fat32::open(Whole::new(disk).unwrap(), clock).unwrap();
            assert_eq!(rescue, Some(needed), "{sector_bytes}");
            assert_eq!(volume.check().unwrap().damage, None);
            volume.unmount().unwrap();
            let image = volume.into_device().into_inner().into_vec();
            check(&image, Strictness::Clean);
            assert!(image[..sector_bytes] == sound[..sector_bytes], "{sector_bytes}: all of the boot sector");
            assert!(driver_tree(&mut mount(image)) == tree, "{sector_bytes}");
        }
    }
}

/// Damage that does not show: two files of the same length whose ends have
/// changed places.
fn hidden(sound: &Volume) -> Volume {
    let (one, other) = (sound.chain("/hidden/one"), sound.chain("/hidden/other"));
    assert_eq!(one.len(), other.len());
    assert!(one[0] >= 256 && other[0] >= 256, "not in the first sectors of the FAT: {one:?}, {other:?}");
    sound.with_link(one[0], other[1]).with_link(other[0], one[1])
}

/// The same together with some that shows. Whoever puts the FAT right has to
/// get to the end of it, or nobody will know that there is more.
fn half_hidden(sound: &Volume) -> Volume {
    hidden(sound).with_sector(sound.fat, &[0; SECTOR_SIZE])
}

fn volume_for_half_hidden() -> Volume {
    let mut volume = mount(volume_with_a_history());
    volume.write("/filler", &[1; 110_000], WriteMode::Replace).unwrap();
    volume.create_dir("/hidden").unwrap();
    volume.write("/hidden/one", &[2; 1000], WriteMode::Replace).unwrap();
    volume.write("/hidden/other", &[3; 1000], WriteMode::Replace).unwrap();
    Volume::new(unmount(volume))
}

/// Whether the volume holds `tree` and is in order, whatever happens at the
/// start.
fn starts_with(tree: &Tree, left: &Contents, again: usize) -> Result<(), String> {
    restart(start_with_second_copies, left, Order::Any, again, &mut |volume, medium| {
        let found = try_driver_tree(volume).map_err(|error| error.to_string())?;
        if found != *tree {
            return Err(difference(tree, &found));
        }
        check(&medium.image(), Strictness::Clean);
        Ok(())
    })
}

#[test]
fn the_power_may_go_while_a_volume_is_put_right() {
    let sound = Volume::sound();
    let tree = sound.tree();
    for (what, volume, _) in damaged(&sound) {
        starts_with(&tree, &Contents::new(volume.image), 1).unwrap_or_else(|error| panic!("{what}: {error}"));
    }
    let sound = volume_for_half_hidden();
    let (_, checking, image) = put_right(hidden(&sound).marked().image);
    assert_eq!(checking, None);
    assert!(driver_tree(&mut mount(image)) != sound.tree(), "that was to be hidden");
    // This one three deep.
    starts_with(&sound.tree(), &Contents::new(half_hidden(&sound).image), 2).unwrap();
}

#[test]
fn the_order_in_which_the_fat_is_put_right_is_needed() {
    let sound = volume_for_half_hidden();
    let (tree, before) = (sound.tree(), Contents::new(half_hidden(&sound).image));
    let disk = CutDisk::new(before.clone());
    let (volume, needed) = start_damaged(disk.clone()).unwrap();
    drop(volume);
    assert_eq!(needed, 1);
    let events = disk.events();
    let flushes: Vec<usize> = (0..events.len()).filter(|&index| matches!(events[index], Event::Flush)).collect();
    let is_wrong = |events: &[Event]| {
        each_cut(&before, events, Order::Any, &mut |cut, left| {
            starts_with(&tree, &left, 0).map_err(|error| format!("{cut}: {error}"))
        })
        .is_err()
    };
    assert!(!is_wrong(&events));
    // After the boot sector that says which FAT counts, and after the FATs. The
    // third is between that and the first change that somebody makes.
    assert!(flushes.len() > 3);
    for &flush in &flushes[..2] {
        let without: Vec<Event> = events[..flush].iter().chain(&events[flush + 1..]).cloned().collect();
        assert!(is_wrong(&without), "nothing is wrong without the flush {flush}");
    }
    // Nor may the FATs be written before the boot sector says which counts.
    let (boot_sector, fats, rest) =
        (&events[..=flushes[0]], &events[flushes[0] + 1..=flushes[1]], &events[flushes[1] + 1..]);
    assert!(is_wrong(&[fats, boot_sector, rest].concat()));
}

#[test]
fn any_damage_to_the_first_copies_is_put_right() {
    let sound = Volume::sound();
    let tree = sound.tree();
    let mut dice = Rng::new(0x29);
    let (mut boot, mut fat) = (0, 0);
    for round in 0..3000 {
        // It has to be marked, or nobody looks at more than the beginning.
        let mut volume = sound.marked();
        for _ in 0..dice.below(4) + 1 {
            let sector = if dice.chance(25) { 0 } else { sound.fat + dice.below(sound.fat_sectors) };
            let contents = match dice.below(4) {
                0 => vec![0; SECTOR_SIZE],
                1 => vec![0xFF; SECTOR_SIZE],
                // What the disk was to write elsewhere. Not another sector of
                // the FAT, which can look right.
                2 => sound.image[(sound.fat + 2 * sound.fat_sectors + dice.below(40)) * SECTOR_SIZE..][..SECTOR_SIZE].to_vec(),
                _ => dice.bytes(SECTOR_SIZE),
            };
            volume = volume.with_sector(sector, &contents);
        }
        let (opening, checking, image) = put_right(volume.image);
        for rescue in opening.into_iter().chain(checking) {
            boot += usize::from(rescue.boot_sector);
            fat += usize::from(rescue.fat);
        }
        check(&image, Strictness::Clean);
        let found = driver_tree(&mut mount(image));
        assert!(found == tree, "round {round}: {}", difference(&tree, &found));
    }
    assert!(boot > 500 && fat > 1500, "{boot}, {fat}");
}

/// A disk that has gone bad.
struct Failing {
    inner: MemoryDisk,
    /// A sector that cannot be read.
    bad: Option<u64>,
    /// How many writes still succeed. What fails is not written.
    writes_left: usize,
    /// Whether it has failed to read something, and was written to after that.
    failed_to_read: bool,
    written_after: bool,
}

impl Failing {
    fn new(volume: &Volume, bad: Option<u64>, writes_left: usize) -> Self {
        let inner = MemoryDisk::from_vec(volume.image.clone());
        Self { inner, bad, writes_left, failed_to_read: false, written_after: false }
    }
}

impl BlockDevice for Failing {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let end = lba + (buffer.len() / SECTOR_SIZE) as u64;
        if self.bad.is_some_and(|bad| (lba..end).contains(&bad)) {
            self.failed_to_read = true;
            return Err(BlockError::DeviceError);
        }
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.written_after |= self.failed_to_read;
        self.writes_left = self.writes_left.checked_sub(1).ok_or(BlockError::DeviceError)?;
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.flush()
    }
}

#[test]
fn a_disk_that_does_not_take_the_copies_can_be_read() {
    let sound = Volume::sound();
    let tree = sound.tree();
    for (what, volume, needed) in damaged(&sound) {
        for budget in 0..12 {
            // Every write fails from some moment on.
            let disk = Failing::new(&volume, None, budget);
            let (mut opened, opening) = Fat32::open(disk, clock).unwrap();
            let checking = if opened.was_dirty() { opened.check().map_or(None, |report| report.rescue) } else { None };
            if let Some(rescue) = opening.or(checking) {
                let expected = Rescue { not_put_back: rescue.not_put_back, ..needed };
                assert_eq!(rescue, expected, "{what}, {budget}");
                assert!(matches!(rescue.not_put_back, None | Some(FsError::Disk(BlockError::DeviceError))), "{what}");
                assert!(rescue.not_put_back.is_some() || budget > 0, "{what}");
            }
            assert!(driver_tree(&mut opened) == tree, "{what}, {budget}");
            // Nothing can be changed, and nobody is told that it was.
            if opening.is_some_and(|rescue| rescue.not_put_back.is_some()) {
                assert!(opened.write("/new", b"new", WriteMode::Replace).is_err(), "{what}, {budget}");
                assert!(opened.is_marked_dirty(), "{what}, {budget}");
            }
            // A start with a disk that works again gets to the end of it.
            let (_, _, image) = put_right(opened.into_device().inner.into_vec());
            check(&image, Strictness::Clean);
            let found = driver_tree(&mut mount(image));
            assert!(found == tree, "{what}, {budget}: {}", difference(&tree, &found));
        }
    }
}

/// A disk that fails single requests to write something or to empty its cache,
/// by their numbers, and every one to write a certain sector.
struct Stumbling {
    inner: CutDisk,
    fails: [usize; 2],
    told: usize,
    refused: Option<u64>,
}

impl Stumbling {
    fn is_to_fail(&mut self) -> Result<(), BlockError> {
        self.told += 1;
        if self.fails.contains(&(self.told - 1)) { Err(BlockError::DeviceError) } else { Ok(()) }
    }
}

impl BlockDevice for Stumbling {
    fn sector_count(&self) -> u64 {
        self.inner.sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.inner.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.is_to_fail()?;
        let end = lba + (data.len() / SECTOR_SIZE) as u64;
        if self.refused.is_some_and(|refused| (lba..end).contains(&refused)) {
            return Err(BlockError::DeviceError);
        }
        self.inner.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.is_to_fail()?;
        self.inner.flush()
    }
}

#[test]
fn a_disk_that_stumbles_may_lose_its_power_as_well() {
    // What failed once and is done later is done in the same order.
    let sound = volume_for_half_hidden();
    let tree = sound.tree();
    let folder = sound.chain("/hidden/one")[0];
    for (what, volume) in [
        ("at the opening", half_hidden(&sound)),
        ("by the check", hidden(&sound).marked().with_link(folder, 0)),
    ] {
        let before = Contents::new(volume.image);
        for (first, second) in (0..12).flat_map(|first| (first..12).map(move |second| (first, second))) {
            let disk = CutDisk::new(before.clone());
            let stumbling = Stumbling { inner: disk.clone(), fails: [first, second], told: 0, refused: None };
            let (mut volume, _) = Fat32::open(stumbling, clock).unwrap();
            let _ = volume.check();
            // The system goes on trying, and somebody changes something.
            for _ in 0..3 {
                let _ = volume.settle();
            }
            assert!(driver_tree(&mut volume) == tree, "{what}, {first}, {second}");
            each_cut(&before, &disk.events(), Order::Any, &mut |cut, left| {
                starts_with(&tree, &left, 0).map_err(|error| format!("{cut}: {error}"))
            })
            .unwrap_or_else(|error| panic!("{what}, without {first} and {second}: {error}"));
        }
    }
}

#[test]
fn the_mark_is_on_the_disk_when_the_volume_says_so() {
    // The disk may take the mark away, say that it failed, and not take it back
    // either. It is put back as soon as the disk works again.
    let sound = Volume::sound();
    let mut marked = 0;
    for first in 0..24 {
        let disk = CutDisk::new(Contents::new(sound.image.clone()));
        let stumbling = Stumbling { inner: disk.clone(), fails: [first, first + 1], told: 0, refused: None };
        let mut volume = Fat32::mount(stumbling, clock).unwrap();
        let _ = volume.write("/new", b"new", WriteMode::Replace);
        for _ in 0..3 {
            let _ = volume.settle();
        }
        let on_the_disk = disk.contents().sector(0)[0x41] & 1 == 1;
        assert_eq!(volume.is_marked_dirty(), on_the_disk, "without {first} and the next");
        marked += usize::from(on_the_disk);
    }
    assert!(marked > 5, "{marked}");
}

#[test]
fn a_fat_that_cannot_be_written_is_tried_twice() {
    let sound = Volume::sound();
    let tree = sound.tree();
    let damaged = sound.with_noise(sound.fat);
    let disk = CutDisk::new(Contents::new(damaged.image));
    let bad = Stumbling { inner: disk.clone(), fails: [usize::MAX; 2], told: 0, refused: Some(sound.fat as u64) };
    let (mut volume, rescue) = Fat32::open(bad, clock).unwrap();
    let error = Some(FsError::Disk(BlockError::DeviceError));
    assert_eq!(rescue, Some(Rescue { not_put_back: error, ..FAT }));
    // Another system reads the first one, whatever the boot sector says: the
    // mark tells it that something is wrong, and the next check tries again.
    assert_eq!(volume.check().unwrap().damage, None);
    volume.write("/new", b"new", WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
    let left = disk.contents().image();
    assert_eq!((left[0x41] & 1, left[40]), (1, 0x81));

    // Where the disk writes it in the meantime, everything is as before.
    let (opening, checking, image) = put_right(left.clone());
    assert_eq!((opening, checking, image[40]), (None, None, 0));
    check(&image, Strictness::Clean);
    let mut found = driver_tree(&mut mount(image));
    assert!(found.remove("/new").is_some());
    assert!(found == tree);

    // Where it does not, the volume goes on with the FAT it has.
    let disk = CutDisk::new(Contents::new(left));
    let bad = Stumbling { inner: disk.clone(), fails: [usize::MAX; 2], told: 0, refused: Some(sound.fat as u64) };
    let (mut volume, rescue) = Fat32::open(bad, clock).unwrap();
    assert!(rescue.is_none() && volume.was_dirty());
    assert_eq!(volume.check().unwrap().damage, None);
    volume.unmount().unwrap();
    let left = disk.contents().image();
    assert_eq!((left[0x41] & 1, left[40]), (0, 0x81));
    assert!(driver_tree(&mut mount(left)).contains_key("/new"));
}

#[test]
fn what_only_the_second_fat_knows_is_not_given_up() {
    // The first FAT has lost the end of a folder, and the second one is not
    // without doubt, for the power went while a file grew. Neither is to be
    // written over the other, and what they do not agree about is not free.
    let mut volume = mount(format_small(4096));
    volume.create_dir("/crowd").unwrap();
    (0..40).for_each(|index| volume.write(&format!("/crowd/{index}"), &[index; 700], WriteMode::Replace).unwrap());
    volume.write("/grows", &[1; 700], WriteMode::Replace).unwrap();
    let sound = Volume::new(unmount(volume));
    let last = *sound.chain("/grows").last().unwrap();
    let grown = sound.marked().with_link(last, 900).with_link(900, 0x0FFF_FFFF);
    let both = grown.with(|image| {
        let fat = grown.fat * SECTOR_SIZE..(grown.fat + grown.fat_sectors) * SECTOR_SIZE;
        image.copy_within(fat.clone(), fat.end);
    });
    let first = (2..).find(|&cluster| sound.link(cluster) & 0x0FFF_FFFF != 0x0FFF_FFFF).unwrap();
    let cut = both.with_link(first, 0x0FFF_FFFF);
    let (mut volume, _) = Fat32::open(MemoryDisk::from_vec(cut.image.clone()), clock).unwrap();
    let report = volume.check().unwrap();
    assert_eq!((report.damage.is_some(), report.rescue), (true, None));
    volume.unmount().unwrap();
    assert!(volume.into_device().into_vec() == cut.image);
}

#[test]
fn nothing_is_put_right_on_a_disk_that_fails_to_read() {
    let sound = Volume::sound();
    let no_boot = sound.with_sector(0, &[0; SECTOR_SIZE]);
    let no_fat = sound.with_sector(sound.fat, &[0; SECTOR_SIZE]);
    let second = (sound.fat + sound.fat_sectors) as u64;
    for (volume, bad) in [
        (&sound, 0),
        (&sound, sound.fat as u64),
        (&no_boot, 6),
        (&no_boot, sound.fat as u64),
        (&no_boot, second),
        (&no_fat, second),
        (&no_fat, second + 1),
    ] {
        let mut disk = Failing::new(volume, Some(bad), usize::MAX);
        assert!(Fat32::open(&mut disk, clock).is_err(), "sector {bad}");
        assert_eq!(disk.inner.writes, 0, "sector {bad}");
    }
    // Wherever it is and whatever else is damaged, there is no write after it
    // was come across.
    for (what, volume, _) in damaged(&sound) {
        for bad in 0..second + sound.fat_sectors as u64 {
            let mut disk = Failing::new(&volume, Some(bad), usize::MAX);
            let _ = Fat32::open(&mut disk, clock);
            assert!(!disk.written_after, "{what}, sector {bad}");
        }
    }
    // The same where the FATs lie behind what is read to find the copy.
    let mut larger = Volume::new(format_small_with(1024, 1024));
    larger.image[..SECTOR_SIZE].fill(0);
    for bad in 0..200 {
        let mut disk = Failing::new(&larger, Some(bad), usize::MAX);
        let _ = Fat32::open(&mut disk, clock);
        assert!(!disk.written_after, "sectors of 1024 bytes, sector {bad}");
    }
    // One that nobody needs yet does no harm.
    let disk = Failing::new(&sound, Some(second), usize::MAX);
    let (mut volume, rescue) = Fat32::open(disk, clock).unwrap();
    assert_eq!(rescue, None);
    assert!(driver_tree(&mut volume) == sound.tree());
}

#[test]
fn a_volume_that_kept_one_fat_keeps_both_after_the_check() {
    // What a power cut leaves while the first FAT is put right: only the second
    // one counts.
    let sound = Volume::sound();
    let half = sound.marked().with_noise(sound.fat).with(|image| image[40] = 0x81);
    let (opening, checking, image) = put_right(half.image.clone());
    assert_eq!((opening, checking), (None, None));
    assert_eq!(image[40], 0);
    check(&image, Strictness::Clean);
    assert!(driver_tree(&mut mount(image)) == sound.tree());

    // Until it is checked, only that one is written.
    let mut volume = mount(half.image.clone());
    volume.write("/more", &[1; 3000], WriteMode::Replace).unwrap();
    volume.unmount().unwrap();
    let image = volume.into_device().into_vec();
    assert_eq!(image[40], 0x81);
    let first = sound.fat * SECTOR_SIZE..(sound.fat + sound.fat_sectors) * SECTOR_SIZE;
    assert!(image[first.clone()] == half.image[first]);
    // Another system may keep it that way on purpose, on a volume that is in
    // order: then it is nobody's business.
    let kept = sound.with(|image| image[40] = 0x81);
    let mut volume = mount(kept.image);
    volume.write("/more", &[1; 3000], WriteMode::Replace).unwrap();
    assert_eq!(unmount(volume)[40], 0x81);
}
