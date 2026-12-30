//! Volumes that are damaged where there is no second copy, and what the repair makes of
//! them.
//!
//! After every repair the checker of these tests looks at the raw volume, and so does
//! `fsck.vfat` where it is installed. What was not damaged has to be there as it was. No
//! cluster that was in use is free afterwards: what belongs to nothing is in the folder for
//! it. The rest of the tests is about when nothing may be written, and about the power
//! that goes in the middle.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::Command;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::{Fat32, Repair};
use duffos_fs::{FileSystem, FsError, WriteMode};

use super::cut::Rng;
use super::cut::disk::{Contents, CutDisk, Order, each_cut};
use super::cut::model::{Node, Tree, difference, driver_tree, try_driver_tree};
use super::{Strictness, check, clock, format_small, format_small_with, mount, unmount};

const END: u32 = 0x0FFF_FFFF;
const BAD: u32 = 0x0FFF_FFF7;

/// The text of the report in these tests.
fn report_text(repair: &Repair) -> String {
    format!("{} shortened\n", repair.shortened.count)
}

/// A volume with everything on it, as bytes. It has two FATs, and clusters of one sector.
#[derive(Clone)]
struct Volume {
    image: Vec<u8>,
    fat: usize,
    fat_bytes: usize,
    data: usize,
    cluster_bytes: usize,
}

impl Volume {
    fn new(image: Vec<u8>) -> Self {
        let number = |at: usize| u16::from_le_bytes([image[at], image[at + 1]]) as usize;
        let sector = number(11);
        let (fat, fat_bytes) = (number(14) * sector, number(36) * sector);
        Self { fat, fat_bytes, data: fat + 2 * fat_bytes, cluster_bytes: image[13] as usize * sector, image }
    }

    fn sample() -> Self {
        Self::filled(format_small(3000))
    }

    fn filled(mut image: Vec<u8>) -> Self {
        without_label(&mut image);
        let mut rng = Rng::new(0xD0FF);
        let mut volume = mount(image);
        for folder in ["/Home", "/Home/Documents", "/Home/Pictures", "/Home/Pictures/Rome in the spring", "/Empty"] {
            volume.create_dir(folder).unwrap();
        }
        volume.write("/hello.txt", b"Hello\n", WriteMode::Replace).unwrap();
        volume.write("/nothing.txt", b"", WriteMode::Replace).unwrap();
        for (path, bytes) in [
            ("/Home/Documents/plan.txt", 5_000),
            ("/Home/Documents/A letter to Anna.txt", 1_500),
            ("/Home/Documents/numbers.csv", 7_300),
            ("/Home/big.bin", 60_000),
            ("/Home/Pictures/photo 1.jpg", 9_000),
            ("/Home/Pictures/photo 2.jpg", 12_345),
        ] {
            volume.write(path, &rng.bytes(bytes), WriteMode::Replace).unwrap();
        }
        // Enough of them for more than one cluster of the folder.
        for index in 0..14 {
            let path = format!("/Home/Pictures/Rome in the spring/picture {index}.png");
            volume.write(&path, &rng.bytes(400 + 90 * index), WriteMode::Replace).unwrap();
        }
        Self::new(unmount(volume))
    }

    /// The same, as if the power had gone while it was in use.
    fn marked(mut self) -> Self {
        self.image[0x41] |= 1;
        self
    }

    fn link(&self, cluster: u32) -> u32 {
        let at = self.fat + cluster as usize * 4;
        u32::from_le_bytes(self.image[at..at + 4].try_into().unwrap()) & 0x0FFF_FFFF
    }

    /// Changes an entry in both FATs.
    fn set_link(&mut self, cluster: u32, next: u32) {
        for copy in 0..2 {
            let at = self.fat + copy * self.fat_bytes + cluster as usize * 4;
            self.image[at..at + 4].copy_from_slice(&next.to_le_bytes());
        }
    }

    fn cluster_limit(&self) -> u32 {
        ((self.image.len() - self.data) / self.cluster_bytes) as u32 + 2
    }

    fn cluster_place(&self, cluster: u32) -> usize {
        self.data + (cluster as usize - 2) * self.cluster_bytes
    }

    fn cluster(&mut self, cluster: u32) -> &mut [u8] {
        let (place, bytes) = (self.cluster_place(cluster), self.cluster_bytes);
        &mut self.image[place..place + bytes]
    }

    fn chain_from(&self, first: u32) -> Vec<u32> {
        let mut clusters = vec![first];
        while (2..self.cluster_limit()).contains(&self.link(clusters[clusters.len() - 1])) {
            clusters.push(self.link(clusters[clusters.len() - 1]));
        }
        clusters
    }

    /// The slots of the entry at a path: where the first of them is, and where the short
    /// one is. The volume has to be in order.
    fn entry(&self, path: &str) -> (usize, usize) {
        let (folder, name) = path.rsplit_once('/').unwrap();
        let first = if folder.is_empty() { 2 } else { self.first(folder) };
        let mut slots = Vec::new();
        for cluster in self.chain_from(first) {
            slots.extend((0..self.cluster_bytes / 32).map(|slot| self.cluster_place(cluster) + slot * 32));
        }
        let mut long = String::new();
        let mut begin = None;
        for place in slots {
            let slot = &self.image[place..place + 32];
            if slot[0] == 0 {
                break;
            }
            if slot[0] == 0xE5 {
                (long, begin) = (String::new(), None);
                continue;
            }
            let begins = *begin.get_or_insert(place);
            if slot[11] == 0x0F {
                let units = [1..11, 14..26, 28..32].into_iter().flat_map(|part| slot[part].chunks(2).map(|unit| [unit[0], unit[1]]));
                let part: String = char::decode_utf16(units.map(u16::from_le_bytes).take_while(|unit| *unit != 0))
                    .map(|unit| unit.unwrap())
                    .collect();
                long = part + &long;
                continue;
            }
            let short = |part: &[u8]| String::from_utf8_lossy(part).trim_end().to_lowercase();
            let (stem, ending) = (short(&slot[..8]), short(&slot[8..11]));
            let short = if ending.is_empty() { stem } else { format!("{stem}.{ending}") };
            if long.eq_ignore_ascii_case(name) || long.is_empty() && short.eq_ignore_ascii_case(name) {
                return (begins, place);
            }
            (long, begin) = (String::new(), None);
        }
        panic!("there is no {path}");
    }

    fn first(&self, path: &str) -> u32 {
        let (_, short) = self.entry(path);
        let half = |at: usize| u16::from_le_bytes([self.image[short + at], self.image[short + at + 1]]) as u32;
        half(20) << 16 | half(26)
    }

    fn set_first(&mut self, path: &str, cluster: u32) {
        let (_, short) = self.entry(path);
        self.image[short + 20..short + 22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
        self.image[short + 26..short + 28].copy_from_slice(&(cluster as u16).to_le_bytes());
    }

    fn set_size(&mut self, path: &str, size: u32) {
        let (_, short) = self.entry(path);
        self.image[short + 28..short + 32].copy_from_slice(&size.to_le_bytes());
    }

    fn chain(&self, path: &str) -> Vec<u32> {
        self.chain_from(self.first(path))
    }

    fn tree(&self) -> Tree {
        driver_tree(&mut mount(self.image.clone()))
    }

    /// The clusters that are in use by the first FAT.
    fn in_use(&self) -> BTreeSet<u32> {
        (2..self.cluster_limit()).filter(|&cluster| !matches!(self.link(cluster), 0 | BAD)).collect()
    }
}

/// Takes the label out of the boot sector and of its copy. The volumes of these tests have
/// it there and not in the root folder as well, and `fsck.vfat` finds fault with that.
fn without_label(image: &mut [u8]) {
    let sector = u16::from_le_bytes([image[11], image[12]]) as usize;
    for boot in [0, 6 * sector] {
        image[boot + 71..boot + 82].copy_from_slice(b"NO NAME    ");
    }
}

/// Lets `fsck.vfat` look at a volume, if there is one on this computer.
fn is_in_order_for_others(image: &[u8]) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("duffos-repair-{}-{:?}.img", std::process::id(), std::thread::current().id()));
    fs::write(&path, image).unwrap();
    let result = Command::new("fsck.vfat").arg("-n").arg(&path).output();
    fs::remove_file(&path).unwrap();
    match result {
        Ok(output) if !output.status.success() => {
            let said = String::from_utf8_lossy(&output.stdout);
            Err(said.lines().skip(1).map(|line| format!("{} ", line.trim())).collect())
        }
        _ => Ok(()),
    }
}

/// Starts from a volume as the system does. What is wrong with it is repaired, and the
/// checks that every repair has to pass are made. Returns the report, `None` if a check was
/// all that was needed, and the volume, unmounted.
fn put_right(image: Vec<u8>) -> (Option<Repair>, Volume) {
    let before = Volume::new(image.clone());
    let (mut volume, _) = Fat32::open(MemoryDisk::from_vec(image), clock).unwrap();
    assert!(volume.was_dirty());
    let report = volume.check().unwrap();
    let mut repair = None;
    if let Some(damage) = report.damage {
        let would = volume.look(&mut |_| {}).unwrap();
        assert_eq!((would.damage, volume.find_damage()), (Some(damage), Ok(Some(damage))));
        assert_eq!(volume.into_device().writes, 0, "looking writes nothing");
        let (again, _) = Fat32::open(MemoryDisk::from_vec(before.image.clone()), clock).unwrap();
        volume = again;
        let mut said = Vec::new();
        let done = volume.repair(damage, &report_text, &mut |now| said.push(now)).unwrap();
        assert!(said.is_sorted() && said.last() == Some(&1000));
        assert!(!volume.is_marked_dirty() && !volume.is_in_repair());
        assert_eq!(volume.health().read_only, None);
        // What was said before it came true. The folder for the report comes on top, and the
        // report itself, if there is room for it.
        let folder = u32::from(would.recovered.count == 0 && done.folder.is_some());
        let report = done.files - would.files;
        assert!(report <= u32::from(done.folder.is_some()) && (folder == 0 || report == 1));
        let expected = Repair {
            files: would.files + report,
            folders: would.folders + folder,
            folder: done.folder.clone(),
            damage: done.damage,
            ..would
        };
        assert_eq!(done, expected);
        repair = Some(done);
    }
    let again = volume.check().unwrap();
    assert_eq!((again.damage, again.reclaimed_clusters, again.orphaned_slots, again.second_names), (None, 0, 0, 0));
    let after = Volume::new(unmount(volume));
    check(&after.image, Strictness::Clean);
    is_in_order_for_others(&after.image).unwrap();
    if let Some(repair) = &repair {
        has_what_it_says(repair, &after.tree()).unwrap();
        assert!(before.in_use().is_subset(&after.in_use()), "something that was in use is thrown away");
    }
    (repair, after)
}

/// Whether everything that a repair has said is there by the path that it has said, and
/// whether no two things have the same one.
fn has_what_it_says(repair: &Repair, tree: &Tree) -> Result<(), String> {
    for paths in [&repair.shortened, &repair.lost, &repair.copied, &repair.recovered, &repair.renamed] {
        let is_there = |path: &&String| *path == "/" || tree.contains_key(&path.to_lowercase());
        if let Some(path) = paths.first.iter().find(|path| !is_there(path)) {
            return Err(format!("{path} is not there, but {:?}", tree.keys()));
        }
        if paths.first.iter().collect::<BTreeSet<_>>().len() != paths.first.len() {
            return Err(format!("something is named twice: {paths:?}"));
        }
    }
    Ok(())
}

fn paths(paths: &duffos_fs::duff::Paths) -> Vec<&str> {
    assert_eq!(paths.first.len(), paths.count as usize);
    paths.first.iter().map(String::as_str).collect()
}

fn contents<'t>(tree: &'t Tree, path: &str) -> &'t [u8] {
    match tree.get(&path.to_lowercase()) {
        Some((_, Node::File(contents))) => contents,
        Some(_) => panic!("{path} is a folder"),
        None => panic!("{path} is not there, but {:?}", tree.keys().rev().collect::<Vec<_>>()),
    }
}

#[track_caller]
fn assert_same(found: &Tree, expected: &Tree, what: &str) {
    assert!(found == expected, "{what}: {}", difference(expected, found));
}

/// The tree without what a repair has put on the volume, and without some paths.
fn rest(tree: &Tree, without: &[&str]) -> Tree {
    let is_kept = |path: &String| {
        !path.starts_with("/recovered") && !without.iter().any(|gone| path.starts_with(&gone.to_lowercase()))
    };
    tree.iter().filter(|(path, _)| is_kept(path)).map(|(path, entry)| (path.clone(), entry.clone())).collect()
}

#[test]
fn a_volume_in_order_is_one_for_others_too() {
    is_in_order_for_others(&Volume::sample().image).unwrap();
}

#[test]
fn a_chain_that_leads_nowhere_ends_where_it_can() {
    let sound = Volume::sample();
    let path = "/Home/Documents/plan.txt";
    let chain = sound.chain(path);
    let original = sound.tree();
    let free = (2..sound.cluster_limit()).rfind(|&cluster| sound.link(cluster) == 0).unwrap();
    // Into free clusters, to a defective one, off the volume, to itself and to its beginning.
    for next in [free, 0, 1, sound.cluster_limit(), 0x0FFF_FFF0, chain[3], chain[0]] {
        let mut volume = sound.clone().marked();
        volume.set_link(chain[3], next);
        if next == 0 {
            // The cluster before it leads to one that is free.
            volume.set_link(chain[3], 0);
        }
        let (repair, after) = put_right(volume.image);
        let repair = repair.unwrap();
        assert_eq!(paths(&repair.shortened), [path], "{next:#x}");
        assert_eq!((repair.lost.count, repair.copied.count, repair.renamed.count), (0, 0, 0));
        let tree = after.tree();
        let kept = if next == 0 { 3 } else { 4 };
        assert_eq!(contents(&tree, path), &contents(&original, path)[..kept * 512], "{next:#x}");
        assert_same(&rest(&tree, &[path]), &rest(&original, &[path]), "the rest");
        // The rest of it is there, up to the end of its last cluster.
        assert_eq!(paths(&repair.recovered), ["/Recovered/part-0001.bin"]);
        let piece = contents(&tree, "/Recovered/part-0001.bin");
        let lost = &contents(&original, path)[4 * 512..];
        assert_eq!((piece.len(), &piece[..lost.len()]), (lost.len().next_multiple_of(512), lost));
        assert_eq!(contents(&tree, "/Recovered/report.txt"), b"1 shortened\n");
    }

    // A defective cluster in the middle.
    let mut volume = sound.clone().marked();
    volume.set_link(chain[4], BAD);
    let (repair, after) = put_right(volume.image);
    assert_eq!(paths(&repair.unwrap().shortened), [path]);
    assert_eq!(contents(&after.tree(), path), &contents(&original, path)[..4 * 512]);
    assert_eq!(after.link(chain[4]), BAD);
}

#[test]
fn a_size_that_does_not_fit_is_made_to_fit() {
    let sound = Volume::sample();
    let path = "/Home/Documents/numbers.csv";
    let original = sound.tree();
    let whole = contents(&original, path);
    // Larger than the file is.
    let mut volume = sound.clone().marked();
    volume.set_size(path, 1_000_000);
    let (repair, after) = put_right(volume.image);
    let repair = repair.unwrap();
    assert_eq!((paths(&repair.shortened), repair.recovered.count), (vec![path], 0));
    assert_eq!(repair.folder.as_deref(), Some("/Recovered"));
    let tree = after.tree();
    assert_eq!(contents(&tree, path).len(), whole.len().next_multiple_of(512));
    assert!(contents(&tree, path).starts_with(whole));
    assert_same(&rest(&tree, &[path]), &rest(&original, &[path]), "the rest");

    // A size without any clusters, and a first cluster that cannot be one.
    for first in [0, 1, u32::MAX] {
        let mut volume = sound.clone().marked();
        volume.set_first(path, first);
        let (repair, after) = put_right(volume.image);
        let repair = repair.unwrap();
        assert_eq!((paths(&repair.shortened), repair.recovered.count), (vec![path], 1), "{first}");
        let tree = after.tree();
        assert_eq!(contents(&tree, path), b"");
        assert!(contents(&tree, "/Recovered/part-0001.bin").starts_with(whole));
    }
}

#[test]
fn what_is_behind_the_end_of_a_file_is_kept_if_anything_is_damaged() {
    let sound = Volume::sample();
    let (short, broken) = ("/Home/Documents/numbers.csv", "/Home/Documents/plan.txt");
    let original = sound.tree();
    for size in [0, 700] {
        let mut volume = sound.clone().marked();
        volume.set_size(short, size);
        volume.set_size(broken, 1 << 30);
        let (repair, after) = put_right(volume.image);
        let repair = repair.unwrap();
        // It has all that its size says.
        assert_eq!((paths(&repair.shortened), repair.recovered.count), (vec![broken], 1), "{size}");
        let tree = after.tree();
        assert_eq!(contents(&tree, short), &contents(&original, short)[..size as usize]);
        let behind = &contents(&original, short)[(size as usize).next_multiple_of(512)..];
        assert!(contents(&tree, "/Recovered/part-0001.bin").starts_with(behind));
    }
}

#[test]
fn clusters_that_two_files_lead_to_stay_with_the_one_they_fit() {
    let sound = Volume::sample();
    let (one, other) = ("/Home/Documents/plan.txt", "/Home/big.bin");
    let original = sound.tree();
    for (damaged, whole) in [(one, other), (other, one)] {
        // The fourth cluster of one leads into the middle of the other.
        let mut volume = sound.clone().marked();
        let (chain, into) = (sound.chain(damaged), sound.chain(whole));
        volume.set_link(chain[3], into[5]);
        let (repair, after) = put_right(volume.image);
        let repair = repair.unwrap();
        assert_eq!((paths(&repair.shortened), repair.copied.count), (vec![damaged], 0));
        let tree = after.tree();
        assert_eq!(contents(&tree, damaged), &contents(&original, damaged)[..4 * 512]);
        assert_same(&rest(&tree, &[damaged]), &rest(&original, &[damaged]), "the rest");
        let piece = contents(&tree, "/Recovered/part-0001.bin");
        assert!(piece.starts_with(&contents(&original, damaged)[4 * 512..]));
    }
}

#[test]
fn clusters_that_fit_two_files_are_there_twice() {
    let sound = Volume::sample();
    let (one, other) = ("/Home/Documents/plan.txt", "/Home/big.bin");
    let original = sound.tree();
    let (chain, into) = (sound.chain(one), sound.chain(other));
    // The other file has as many clusters behind this one as the file needs.
    let behind = into[into.len() - (chain.len() - 4)];
    for from_the_start in [false, true] {
        let mut volume = sound.clone().marked();
        if from_the_start {
            volume.set_first(one, into[into.len() - chain.len()]);
        } else {
            volume.set_link(chain[3], behind);
        }
        let (repair, after) = put_right(volume.image);
        let repair = repair.unwrap();
        // Which of the two it is depends on where their folders are.
        assert_eq!((repair.shortened.count, repair.copied.count, repair.recovered.count), (0, 1, 1));
        let tree = after.tree();
        assert_same(&rest(&tree, &[one]), &rest(&original, &[one]), "the rest");
        let (kept, big) = (if from_the_start { 0 } else { 4 * 512 }, contents(&original, other));
        let mut expected = contents(&original, one)[..kept].to_vec();
        let from = big.len().next_multiple_of(512) - (chain.len() * 512 - kept);
        expected.extend_from_slice(&big[from..]);
        let there = contents(&tree, one);
        let common = expected.len().min(there.len());
        assert_eq!((there.len(), &there[..common]), (5_000, &expected[..common]));
    }
}

#[test]
fn a_folder_that_is_gone_is_made_again_and_what_was_in_it_is_found() {
    let sound = Volume::sample();
    let original = sound.tree();
    let folder = "/Home/Pictures";
    // Its entry leads nowhere, to a free cluster, into a file, and to another folder.
    let targets = [0, 1, u32::MAX, sound.cluster_limit() - 1, sound.first("/Home/big.bin"), sound.first("/Empty")];
    for first in targets {
        let mut volume = sound.clone().marked();
        volume.set_first(folder, first);
        let (repair, after) = put_right(volume.image);
        let repair = repair.unwrap();
        let tree = after.tree();
        assert_same(&rest(&tree, &[folder]), &rest(&original, &[folder]), &format!("{first}"));
        assert_eq!(paths(&repair.recovered), ["/Recovered/folder-0001"], "{first}");
        for (path, entry) in original.iter().filter(|(path, _)| path.starts_with("/home/pictures/")) {
            let there = path.replace("/home/pictures", "/recovered/folder-0001");
            assert_eq!(tree.get(&there), Some(entry), "{there}");
        }
        // The entry for the other folder is the second one, and goes.
        let is_there = first != sound.first("/Empty");
        assert_eq!(tree.contains_key("/home/pictures"), is_there, "{first}");
        assert_eq!(paths(&repair.lost), if is_there { vec![folder] } else { vec![] });
    }
}

#[test]
fn two_lost_folders_that_say_they_are_in_each_other() {
    let mut volume = Volume::sample().marked();
    let folders = ["/Home/Documents", "/Home/Pictures"];
    let [documents, pictures] = folders.map(|path| volume.first(path));
    assert!(documents < pictures);
    volume.set_size("/Home/Documents/plan.txt", 50_000);
    folders.iter().for_each(|path| volume.set_first(path, 0));
    for (folder, parent) in [(documents, pictures), (pictures, documents)] {
        volume.cluster(folder)[58..60].copy_from_slice(&(parent as u16).to_le_bytes());
    }
    let mut slots = volume.slots(pictures);
    slots.push(slot(b"PAPERS     ", 0x10, documents, 0));
    volume.fill_folder(pictures, &slots);
    let (repair, after) = put_right(volume.image);
    let repair = repair.unwrap();
    // The first one that is found gets a place of its own, and that is where it stays.
    assert_eq!(paths(&repair.recovered), ["/Recovered/folder-0001", "/Recovered/folder-0002"]);
    assert_eq!(paths(&repair.shortened), ["/Recovered/folder-0001/plan.txt"]);
    let tree = after.tree();
    assert!(tree.contains_key("/recovered/folder-0002/rome in the spring/picture 3.png"));
    assert!(!tree.contains_key("/recovered/folder-0002/papers"));
}

#[test]
fn a_folder_that_says_it_is_in_one_of_its_own() {
    let mut volume = Volume::sample().marked();
    let [above, below] = ["/Home/Pictures", "/Home/Pictures/Rome in the spring"].map(|path| volume.first(path));
    volume.cluster(above)[58..60].copy_from_slice(&(below as u16).to_le_bytes());
    let picture = "/Home/Pictures/Rome in the spring/picture 3.png";
    volume.set_size(picture, 5_000);
    let (repair, _) = put_right(volume.image);
    assert_eq!(paths(&repair.unwrap().shortened), [picture]);
}

/// What is wrong with the first sector of a folder, and how it gets so.
type FolderDamage = (&'static str, fn(&mut [u8]));

#[test]
fn a_folder_knows_again_where_it_is() {
    let sound = Volume::sample();
    let original = sound.tree();
    let first = sound.first("/Home/Pictures/Rome in the spring");
    let damages: [FolderDamage; 6] = [
        ("no `.`", |raw| raw[0] = 0xE5),
        ("no `..`", |raw| raw[32] = 0xE5),
        ("neither", |raw| (raw[0], raw[32]) = (0xE5, 0xE5)),
        ("another `.`", |raw| raw[26..28].copy_from_slice(&9u16.to_le_bytes())),
        ("other names", |raw| raw[..11].copy_from_slice(b"X          ")),
        ("noise", |raw| raw[..64].fill(0xD7)),
    ];
    for (what, damage) in damages {
        let mut volume = sound.clone().marked();
        damage(volume.cluster(first));
        let (repair, after) = put_right(volume.image);
        assert!(repair.is_some(), "{what}");
        let tree = after.tree();
        assert_same(&rest(&tree, &["/Home/Pictures/Rome in the spring/x"]), &original, what);
        assert_eq!(after.first("/Home/Pictures/Rome in the spring"), first);
    }

    // Another number for the folder it is in is what a power cut leaves while a folder is
    // moved. That is no damage.
    let mut volume = sound.clone().marked();
    volume.cluster(first)[58..60].copy_from_slice(&3u16.to_le_bytes());
    let (repair, after) = put_right(volume.image);
    assert_eq!(repair, None);
    assert_eq!(after.tree(), original);
}

#[test]
fn a_folder_whose_first_two_places_are_taken_makes_room() {
    // What is in it begins with its first slot, as if the two had never been there.
    for full in [false, true] {
        let mut image = format_small(3000);
        without_label(&mut image);
        let mut volume = mount(image);
        volume.create_dir("/dir").unwrap();
        let count = if full { 10 } else { 3 };
        for index in 0..count {
            volume.write(&format!("/dir/a longer name {index}.txt"), &[index; 700], WriteMode::Replace).unwrap();
        }
        let sound = Volume::new(unmount(volume));
        let original = sound.tree();
        let mut volume = sound.clone().marked();
        let clusters = sound.chain("/dir");
        let mut raw: Vec<u8> = clusters.iter().flat_map(|&cluster| volume.cluster(cluster).to_vec()).collect();
        raw.rotate_left(64);
        let last = raw.len() - 64;
        raw[last..].fill(0);
        for (part, &cluster) in raw.chunks(512).zip(&clusters) {
            volume.cluster(cluster).copy_from_slice(part);
        }
        let (repair, after) = put_right(volume.image);
        assert_eq!(repair.unwrap().lost.count, 0);
        assert_same(&rest(&after.tree(), &[]), &original, "the rest");
    }
}

#[test]
fn a_sector_of_a_folder_that_is_zeros_is_a_hole() {
    // Clusters of eight sectors: the folder goes on behind the one that is lost.
    let sectors = 40_000;
    let image = {
        let fat_sectors = sectors / 8 / 128 + 1;
        let mut small = format_small(sectors);
        without_label(&mut small);
        let data = 32 + 2 * fat_sectors;
        for sector in [0, 6] {
            let boot = &mut small[sector * SECTOR_SIZE..];
            boot[13] = 8;
            boot[36..40].copy_from_slice(&(fat_sectors as u32).to_le_bytes());
        }
        let clusters = ((sectors - data) / 8) as u32;
        small[32 * SECTOR_SIZE..data * SECTOR_SIZE].fill(0);
        for copy in 0..2 {
            let fat = (32 + copy * fat_sectors) * SECTOR_SIZE;
            small[fat..fat + 4].copy_from_slice(&0x0FFF_FFF8u32.to_le_bytes());
            small[fat + 4..fat + 8].copy_from_slice(&END.to_le_bytes());
            small[fat + 8..fat + 12].copy_from_slice(&END.to_le_bytes());
        }
        for sector in [1, 7] {
            small[sector * SECTOR_SIZE + 488..][..4].copy_from_slice(&(clusters - 1).to_le_bytes());
        }
        small
    };
    let mut volume = mount(image);
    volume.create_dir("/dir").unwrap();
    for index in 0..40u8 {
        volume.write(&format!("/dir/a longer name {index}.txt"), &vec![index; 100 * index as usize + 1], WriteMode::Replace).unwrap();
        volume.write(&format!("/another long name {index}.txt"), &[index; 77], WriteMode::Replace).unwrap();
    }
    volume.create_dir("/dir/a folder in it").unwrap();
    volume.write("/dir/a folder in it/file", b"there", WriteMode::Replace).unwrap();
    let sound = Volume::new(unmount(volume));
    let original = sound.tree();
    for (folder, first) in [("/dir", sound.first("/dir")), ("", 2)] {
        for sector in 0..4 {
            let mut volume = sound.clone().marked();
            volume.cluster(first)[sector * SECTOR_SIZE..][..SECTOR_SIZE].fill(0);
            let (repair, after) = put_right(volume.image);
            let repair = repair.unwrap();
            let lost = if folder.is_empty() { "/" } else { folder };
            assert_eq!(paths(&repair.lost), [lost], "{folder} {sector}");
            let tree = after.tree();
            // Five entries of three slots are in a sector, and parts of two more. Their
            // contents are in pieces, or in a folder if one of them was the entry of that.
            let kept = original.iter().filter(|(path, entry)| tree.get(*path) == Some(*entry)).count();
            let lost_folder = original.contains_key("/dir") && !tree.contains_key("/dir");
            assert!(kept + 7 >= original.len() || lost_folder, "{folder} {sector}: {kept} of {}", original.len());
            for (path, (_, node)) in &original {
                let Node::File(contents) = node else { continue };
                let is_there = tree.iter().any(|(found, (_, node))| {
                    matches!(node, Node::File(there) if there == contents || found.contains("/part-") && there.starts_with(contents))
                });
                assert!(is_there, "{path} is gone");
            }
        }
    }
}

#[test]
fn entries_that_make_no_sense_go() {
    let sound = Volume::sample();
    let original = sound.tree();
    let folder = sound.chain("/Home/Documents")[0];
    // Noise where nothing was. Behind it the folder has to end again.
    let mut volume = sound.clone().marked();
    let used = volume.cluster(folder).chunks(32).position(|slot| slot[0] == 0).unwrap();
    for slot in used..16 {
        volume.cluster(folder)[slot * 32..][..32].fill(0x81);
    }
    let (repair, after) = put_right(volume.image);
    // Nothing leads to anything, so the check passes over them until something else is
    // wrong.
    assert!(repair.is_none_or(|repair| paths(&repair.lost) == ["/Home/Documents"]));
    assert_same(&rest(&after.tree(), &[]), &original, "the rest");
}

#[test]
fn names_that_are_there_twice_or_cannot_be() {
    let sound = Volume::sample();
    let original = sound.tree();
    let broken = "/Home/big.bin";
    let damaged = |change: &dyn Fn(&mut Volume)| {
        let mut volume = sound.clone().marked();
        change(&mut volume);
        // Names alone are no damage to the check.
        volume.set_size(broken, 1 << 30);
        put_right(volume.image)
    };
    // The same name for two files.
    let (repair, after) = damaged(&|volume| {
        let (_, one) = volume.entry("/hello.txt");
        let (_, two) = volume.entry("/nothing.txt");
        volume.image.copy_within(one..one + 12, two);
    });
    assert_eq!(paths(&repair.unwrap().renamed), ["/hello 2.txt"]);
    let tree = after.tree();
    assert_eq!((contents(&tree, "/hello.txt"), contents(&tree, "/hello 2.txt")), (&b"Hello\n"[..], &b""[..]));
    // One that no path can lead to.
    let (repair, after) = damaged(&|volume| {
        let (_, one) = volume.entry("/hello.txt");
        volume.image[one + 2] = b'/';
    });
    assert_eq!(repair.unwrap().renamed.count, 1);
    assert_eq!(contents(&after.tree(), "/he_lo.txt"), b"Hello\n");
    // And a long one.
    let path = "/Home/Documents/A letter to Anna.txt";
    let (repair, after) = damaged(&|volume| {
        let (first, short) = volume.entry(path);
        assert!(first < short);
        volume.image[short - 32 + 3] = b'?';
    });
    assert_eq!(paths(&repair.unwrap().renamed), ["/Home/Documents/A_letter to Anna.txt"]);
    assert_eq!(contents(&after.tree(), "/Home/Documents/A_letter to Anna.txt"), contents(&original, path));
}

#[test]
fn the_fat_is_taken_that_leads_to_more() {
    let sound = Volume::sample();
    let original = sound.tree();
    let path = "/Home/big.bin";
    let chain = sound.chain(path);
    for bad in 0..2 {
        // One of the FATs is damaged in many places, and the size of another file is wrong.
        let mut volume = sound.clone().marked();
        for &cluster in &chain[3..40] {
            let at = volume.fat + bad * volume.fat_bytes + cluster as usize * 4;
            volume.image[at..at + 4].fill(0x07);
        }
        volume.set_size("/Home/Documents/plan.txt", 1 << 30);
        let (repair, after) = put_right(volume.image);
        assert_eq!(paths(&repair.unwrap().shortened), ["/Home/Documents/plan.txt"], "{bad}");
        assert_same(&rest(&after.tree(), &["/Home/Documents/plan.txt"]), &rest(&original, &["/Home/Documents/plan.txt"]), "the rest");
    }
}

#[test]
fn a_second_repair_makes_a_folder_of_its_own() {
    let mut volume = Volume::sample().marked();
    volume.set_size("/Home/big.bin", 1 << 30);
    let (repair, mut volume) = put_right(volume.image);
    assert_eq!(repair.unwrap().folder.as_deref(), Some("/Recovered"));
    volume.set_size("/Home/Documents/plan.txt", 1 << 30);
    let (repair, after) = put_right(volume.marked().image);
    assert_eq!(repair.unwrap().folder.as_deref(), Some("/Recovered 2"));
    let tree = after.tree();
    assert!(tree.contains_key("/recovered/report.txt") && tree.contains_key("/recovered 2/report.txt"));
}

#[test]
fn larger_sectors_and_clusters() {
    for sector_bytes in [1024, 4096] {
        let sound = Volume::filled(format_small_with(2000, sector_bytes));
        let original = sound.tree();
        let path = "/Home/big.bin";
        let chain = sound.chain(path);
        let mut volume = sound.clone().marked();
        volume.set_link(chain[2], sound.first("/Home/Documents/plan.txt"));
        volume.set_first("/Home/Pictures", 0);
        let (repair, after) = put_right(volume.image);
        let repair = repair.unwrap();
        assert_eq!((paths(&repair.shortened), paths(&repair.lost)), (vec![path], vec!["/Home/Pictures"]));
        assert_same(&rest(&after.tree(), &[path, "/Home/Pictures"]), &rest(&original, &[path, "/Home/Pictures"]), "the rest");
    }
}

impl Volume {
    /// Puts slots into a folder of one cluster, and gives it the clusters it needs.
    fn fill_folder(&mut self, first: u32, slots: &[[u8; 32]]) {
        let limit = self.cluster_limit();
        let mut free = (2..limit).filter(|&cluster| self.link(cluster) == 0).collect::<Vec<_>>().into_iter();
        let mut at = first;
        let raw = slots.concat();
        for (index, part) in raw.chunks(self.cluster_bytes).enumerate() {
            if index > 0 {
                let next = free.next().unwrap();
                self.set_link(at, next);
                at = next;
            }
            let cluster = self.cluster(at);
            cluster.fill(0);
            cluster[..part.len()].copy_from_slice(part);
        }
        self.set_link(at, END);
    }

    /// The slots of a folder that are in use.
    fn slots(&mut self, first: u32) -> Vec<[u8; 32]> {
        let clusters = self.chain_from(first);
        let raw: Vec<u8> = clusters.into_iter().flat_map(|cluster| self.cluster(cluster).to_vec()).collect();
        raw.as_chunks::<32>().0.iter().take_while(|slot| slot[0] != 0).copied().collect()
    }
}

/// A short entry.
fn slot(name: &[u8; 11], attributes: u8, first: u32, size: u32) -> [u8; 32] {
    let mut slot = [0; 32];
    slot[..11].copy_from_slice(name);
    slot[11] = attributes;
    slot[20..22].copy_from_slice(&((first >> 16) as u16).to_le_bytes());
    slot[26..28].copy_from_slice(&(first as u16).to_le_bytes());
    slot[28..].copy_from_slice(&size.to_le_bytes());
    slot
}

/// The entry of an empty file with a long name of up to 13 letters.
fn with_long_name(name: &str, short: &[u8; 11]) -> [[u8; 32]; 2] {
    let mut units: Vec<u16> = name.encode_utf16().chain([0]).collect();
    units.resize(13, 0xFFFF);
    let units: Vec<u8> = units.into_iter().flat_map(u16::to_le_bytes).collect();
    let mut long = [0; 32];
    (long[0], long[11]) = (0x41, 0x0F);
    long[13] = short.iter().fold(0u8, |sum, byte| sum.rotate_right(1).wrapping_add(*byte));
    long[1..11].copy_from_slice(&units[..10]);
    long[14..26].copy_from_slice(&units[10..22]);
    long[28..].copy_from_slice(&units[22..]);
    [long, slot(short, 0x20, 0, 0)]
}

fn numbered(letter: char, number: usize) -> [u8; 11] {
    format!("{letter}{number:07}   ").into_bytes().try_into().unwrap()
}

/// Repairs a volume that has too much on it for the other checks, and looks through it
/// again. Returns the disk as well.
fn repair_large(image: Vec<u8>) -> (Result<Repair, FsError>, Failing) {
    let disk = Failing::new(image);
    let (mut volume, _) = Fat32::open(disk.clone(), clock).unwrap();
    let damage = volume.check().unwrap().damage.unwrap();
    let repair = volume.repair(damage, &report_text, &mut |_| {});
    if repair.is_ok() {
        let report = volume.check().unwrap();
        assert_eq!((report.damage, report.reclaimed_clusters, report.second_names), (None, 0, 0));
    }
    (repair, disk)
}

#[test]
fn more_folders_without_a_place_than_can_wait() {
    // Nobody can go through them one after the other: the last folder of the root folder
    // is looked at first, and while all others wait it has as many of its own.
    let mut volume = Volume::new(format_small(90_000)).marked();
    let folder = 80_000;
    let gone = |letter, count: usize| (0..count).map(move |number| slot(&numbered(letter, number), 0x10, 0, 0));
    let mut root: Vec<_> = gone('A', 35_000).collect();
    root.push(slot(b"B          ", 0x10, folder, 0));
    volume.fill_folder(2, &root);
    volume.set_link(folder, END);
    let links = [slot(b".          ", 0x10, folder, 0), slot(b"..         ", 0x10, 0, 0)];
    volume.fill_folder(folder, &links.into_iter().chain(gone('C', 35_000)).collect::<Vec<_>>());
    let (repair, _) = repair_large(volume.image);
    let repair = repair.unwrap();
    assert_eq!((repair.lost.count, repair.folders), (70_000, 70_002));
}

#[test]
fn a_report_says_the_names_that_are_there() {
    // Four files with one name, and one that has the first of the names for the others.
    let mut volume = Volume::sample().marked();
    let mut slots = volume.slots(2);
    slots.extend([slot(b"SAME       ", 0x20, 0, 0); 4]);
    slots.push(slot(b"SAME 2     ", 0x20, 0, 0));
    volume.fill_folder(2, &slots);
    volume.set_size("/Home/big.bin", 1 << 30);
    let (repair, after) = put_right(volume.image);
    assert_eq!(paths(&repair.unwrap().renamed), ["/SAME 3", "/SAME 4", "/SAME 5"]);
    assert!(after.tree().contains_key("/same 2"));
}

#[test]
fn a_name_that_is_gone_is_not_one_that_was_changed() {
    // The power went while a file got its name in another spelling, and something else is
    // damaged.
    let mut volume = Volume::sample().marked();
    let (_, short) = volume.entry("/hello.txt");
    let same: [u8; 32] = volume.image[short..short + 32].try_into().unwrap();
    let mut slots = volume.slots(2);
    slots.push(same);
    volume.fill_folder(2, &slots);
    volume.set_size("/Home/big.bin", 1 << 30);
    let (repair, after) = put_right(volume.image);
    assert_eq!(repair.unwrap().renamed.count, 0);
    assert!(!after.tree().contains_key("/hello 2.txt"));
}

#[test]
fn names_that_other_systems_give() {
    // A blank in a short name, also in front of the letters behind the dot, and a character
    // in a long one that this system gives to nothing.
    let mut volume = Volume::sample().marked();
    let mut slots = volume.slots(2);
    slots.push(slot(b"EA DATA  SF", 0x20, 0, 0));
    slots.extend(with_long_name("a\u{7F}b.txt", b"A_B~1   TXT"));
    volume.fill_folder(2, &slots);
    let image = volume.image.clone();
    let (repair, after) = put_right(volume.image);
    assert_eq!(repair, None);
    let tree = after.tree();
    assert!(tree.contains_key("/ea data. sf") && tree.contains_key("/a\u{7F}b.txt"), "{:?}", tree.keys());
    assert_eq!(Volume::new(image).in_use(), after.in_use());
}

#[test]
fn empty_files_with_one_short_name() {
    // They are two files if they have two names. A check takes one of them away only if
    // nobody can tell them apart.
    let mut volume = Volume::sample().marked();
    let mut slots = volume.slots(2);
    slots.extend(with_long_name("One.text", b"ONE~1   TEX"));
    slots.extend(with_long_name("Another.text", b"ONE~1   TEX"));
    slots.extend(with_long_name("spelling.text", b"SPELLI~1TEX"));
    slots.extend(with_long_name("Spelling.text", b"SPELLI~2TEX"));
    volume.fill_folder(2, &slots);
    let (repair, after) = put_right(volume.image);
    // The first two keep their names, and one of them gets another short one.
    assert_eq!(paths(&repair.unwrap().renamed), ["/Spelling 2.text"]);
    let names: Vec<_> = after.tree().into_values().map(|(name, _)| name).filter(|name| name.contains(".text")).collect();
    assert_eq!(names, ["Another.text", "One.text", "Spelling 2.text", "spelling.text"]);
}

#[test]
fn of_two_names_of_a_file_the_whole_one_stays() {
    // The power went while the file got another name, and of the entry that goes into two
    // sectors the first one was not written: what is left has the name that was made up.
    for is_damaged in [false, true] {
        let mut volume = Volume::sample().marked();
        let first = volume.first("/hello.txt");
        let mut slots = volume.slots(2);
        slots.retain(|slot| !slot.starts_with(b"HELLO"));
        slots.push(slot(b"HELLO~2 TXT", 0x20, first, 6));
        let [long, mut short] = with_long_name("Hello you.txt", b"HELLO~1 TXT");
        short[26..28].copy_from_slice(&(first as u16).to_le_bytes());
        short[28] = 6;
        slots.extend([long, short]);
        volume.fill_folder(2, &slots);
        if is_damaged {
            volume.set_size("/Home/big.bin", 1 << 30);
        }
        let (repair, after) = put_right(volume.image);
        assert_eq!(repair.is_some(), is_damaged);
        let tree = after.tree();
        assert_eq!(contents(&tree, "/Hello you.txt"), b"Hello\n");
        assert!(!tree.contains_key("/hello~2.txt"));
    }
}

#[test]
fn what_gets_the_name_of_the_folder_for_what_is_lost() {
    // Two files have a name that ends with a blank. One of them loses it.
    let mut volume = Volume::sample().marked();
    let mut slots = volume.slots(2);
    slots.extend(with_long_name("Recovered ", b"RECOVE~1   "));
    slots.extend(with_long_name("Recovered ", b"RECOVE~2   "));
    volume.fill_folder(2, &slots);
    volume.set_first("/Home/big.bin", 0);
    let (repair, _) = put_right(volume.image);
    let repair = repair.unwrap();
    assert_eq!((paths(&repair.renamed), repair.recovered.count), (vec!["/Recovered"], 1));
    assert_eq!(repair.folder.as_deref(), Some("/Recovered 2"));
}

#[test]
fn a_folder_that_is_full_to_the_last() {
    // The root folder has as many entries as a folder can have.
    let mut volume = Volume::new(format_small(20_000)).marked();
    let root: Vec<_> = (0..65_536).map(|number| slot(&numbered('A', number), 0x20, 0, 0)).collect();
    volume.fill_folder(2, &root);
    volume.cluster(2)[28] = 100;
    // There is no place in it for a report.
    let (repair, _) = repair_large(volume.image.clone());
    let repair = repair.unwrap();
    assert_eq!((paths(&repair.shortened), repair.folder), (vec!["/A0000000"], None));
    // Nor is there one for what is lost. That is known before anything is written.
    volume.set_link(10_000, END);
    let (repair, disk) = repair_large(volume.image);
    assert_eq!((repair, disk.writes()), (Err(FsError::NoSpace), 0));
}

#[test]
fn chains_that_many_folders_lead_into() {
    // Each of these folders has a beginning of its own, and goes on in what is no folder:
    // as much as a folder can have. Nobody reads that for each of them.
    let mut volume = Volume::new(format_small(20_000)).marked();
    let (count, long) = (600, 4_200);
    let first_of = |number: usize| 10_000 + number as u32;
    let root: Vec<_> = (0..count).map(|number| slot(&numbered('F', number), 0x10, first_of(number), 0)).collect();
    volume.fill_folder(2, &root);
    for number in 0..count {
        let first = first_of(number);
        volume.set_link(first, 12_000);
        volume.cluster(first)[..32].copy_from_slice(&slot(b".          ", 0x10, first, 0));
        volume.cluster(first)[32..64].copy_from_slice(&slot(b"..         ", 0x10, 0, 0));
    }
    for cluster in 12_000..12_000 + long {
        volume.cluster(cluster).fill(0xAA);
        volume.set_link(cluster, if cluster == 12_000 + long - 1 { END } else { cluster + 1 });
    }
    let mut opened = Fat32::mount(MemoryDisk::from_vec(volume.image.clone()), clock).unwrap();
    assert_eq!(opened.look(&mut |_| {}), Err(FsError::Corrupt("too much of it is damaged")));
    assert!(matches!(opened.find_damage(), Ok(Some(_))));
    let (repair, disk) = repair_large(volume.image);
    assert_eq!((repair, disk.writes()), (Err(FsError::Corrupt("too much of it is damaged")), 0));
}

/// Repairs a volume and lets the power go at every moment of that. Returns how many there
/// were.
fn cut_at_every_moment(damaged: &Volume) -> usize {
    let whole = put_right(damaged.image.clone()).1.tree();
    let before = Contents::new(damaged.image.clone());
    let disk = CutDisk::new(before.clone());
    let mut volume = Fat32::open(disk.clone(), clock).unwrap().0;
    let damage = volume.check().unwrap().damage.unwrap();
    volume.repair(damage, &report_text, &mut |_| {}).unwrap();
    let mut cuts = 0;
    each_cut(&before, &disk.events(), Order::Any, &mut |cut, left| {
        cuts += 1;
        is_repaired_as(&left.image(), damaged, &whole).map_err(|error| format!("{cut}: {error}"))
    })
    .unwrap();
    cuts
}

#[test]
fn a_root_folder_that_ends_where_a_sector_does() {
    // What is behind its end was in use once. It has to stay behind it, whenever the power
    // goes, wherever the entry for the new folder comes to be.
    let sound = Volume::sample();
    let used = sound.clone().slots(2).len();
    for end in 10..=16 {
        let mut volume = sound.clone().marked();
        let mut slots = volume.slots(2);
        slots.extend((used..end).map(|number| slot(&numbered('F', number), 0x20, 0, 0)));
        let stale = (end + 1..32).map(|number| slot(&numbered('S', number), 0x20, 0, 0));
        // Another cluster follows, and all of it is behind the end.
        slots.push([0; 32]);
        slots.extend(stale);
        volume.fill_folder(2, &slots);
        volume.set_first("/Home/big.bin", 0);
        assert_eq!(volume.slots(2).len(), end);
        assert!(cut_at_every_moment(&volume) > 100);
    }
}

// --- When nothing may be written ---------------------------------------------

/// A disk that stops answering, and that can be watched while a volume has it: a clone is
/// the same disk once more.
#[derive(Clone)]
struct Failing {
    inner: Rc<RefCell<MemoryDisk>>,
    /// The requests to read that are still answered.
    left: Rc<Cell<usize>>,
}

impl Failing {
    fn new(image: Vec<u8>) -> Self {
        Self { inner: Rc::new(RefCell::new(MemoryDisk::from_vec(image))), left: Rc::new(Cell::new(usize::MAX)) }
    }

    fn writes(&self) -> u64 {
        self.inner.borrow().writes
    }

    fn image(&self) -> Vec<u8> {
        self.inner.borrow().as_slice().to_vec()
    }
}

impl BlockDevice for Failing {
    fn sector_count(&self) -> u64 {
        self.inner.borrow().sector_count()
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.left.set(self.left.get().checked_sub(1).ok_or(BlockError::DeviceError)?);
        self.inner.borrow_mut().read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.inner.borrow_mut().write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.inner.borrow_mut().flush()
    }
}

/// A volume with something of everything: a chain in a circle, clusters that two files
/// have, a size that is too large, a folder that is gone, one that does not know where it
/// is, and a name that cannot be one.
fn damaged_in_many_places() -> Volume {
    let mut volume = Volume::sample().marked();
    let big = volume.chain("/Home/big.bin");
    let plan = volume.chain("/Home/Documents/plan.txt");
    let picture = volume.chain("/Home/Pictures/photo 2.jpg");
    let (_, letter) = volume.entry("/Home/Documents/A letter to Anna.txt");
    let spring = volume.first("/Home/Pictures/Rome in the spring");
    volume.image[letter - 32 + 3] = b'?';
    volume.set_size("/Home/Documents/numbers.csv", 1 << 30);
    volume.cluster(spring)[0] = 0xE5;
    volume.set_link(picture[7], picture[2]);
    volume.set_link(plan[3], big[big.len() - (plan.len() - 4)]);
    volume.set_first("/Empty", 0);
    volume.set_first("/Home/Pictures", 3000);
    volume
}

#[test]
fn everything_at_once() {
    let volume = damaged_in_many_places();
    let (repair, after) = put_right(volume.image);
    let repair = repair.unwrap();
    assert_eq!(paths(&repair.shortened), ["/Home/Documents/numbers.csv", "/Recovered/folder-0001/photo 2.jpg"]);
    assert_eq!(paths(&repair.lost), ["/Empty", "/Home/Pictures"]);
    assert_eq!(repair.copied.count, 1);
    assert_eq!(paths(&repair.renamed), ["/Home/Documents/A_letter to Anna.txt"]);
    // The folder that was gone, the rest of the picture, that of the plan, and the empty
    // folder that nothing leads to now.
    assert_eq!(repair.recovered.count, 4, "{:?}", repair.recovered);
    let tree = after.tree();
    assert_eq!(contents(&tree, "/hello.txt"), b"Hello\n");
    assert!(tree.contains_key("/recovered/folder-0001/rome in the spring/picture 3.png"));
}

#[test]
fn a_volume_in_order_is_not_written_to() {
    let sound = Volume::sample();
    for volume in [sound.clone(), sound.marked()] {
        let (mut opened, rescue) = Fat32::open(MemoryDisk::from_vec(volume.image.clone()), clock).unwrap();
        assert_eq!(rescue, None);
        let look = opened.look(&mut |_| {}).unwrap();
        assert_eq!((look.damage, look.files, look.folders), (None, 22, 5));
        assert_eq!(opened.find_damage(), Ok(None));
        let report = opened.check().unwrap();
        assert_eq!((report.damage, report.files, report.folders), (None, 22, 5));
        assert_eq!(opened.into_device().writes, 0);
        // Nor is it if somebody says that something is wrong with it.
        let (mut opened, _) = Fat32::open(MemoryDisk::from_vec(volume.image), clock).unwrap();
        let refused = opened.repair("two chains share a cluster", &report_text, &mut |_| {});
        assert_eq!(refused, Err(FsError::Corrupt("two chains share a cluster")));
        assert_eq!(opened.into_device().writes, 0);
    }
}

#[test]
fn a_volume_that_cannot_be_checked_is_only_read() {
    let sound = Volume::sample().marked();
    for left in 0.. {
        let disk = Failing::new(sound.image.clone());
        let mut volume = Fat32::open(disk.clone(), clock).unwrap().0;
        disk.left.set(left);
        let result = volume.check();
        disk.left.set(usize::MAX);
        if result.is_ok() {
            assert!(left > 5 && volume.health().read_only.is_none());
            break;
        }
        assert_eq!(volume.metadata("/hello.txt").unwrap().size, 6);
        let refused = Err(FsError::Corrupt("a part of the volume cannot be read"));
        assert_eq!(volume.write("/new.txt", b"new", WriteMode::Replace), refused);
        assert_eq!(disk.writes(), 0);
        // The disk may have had a moment of weakness.
        assert_eq!(volume.check().unwrap().damage, None);
        volume.write("/new.txt", b"new", WriteMode::Replace).unwrap();
        volume.unmount().unwrap();
        assert!(!Fat32::open(disk, clock).unwrap().0.was_dirty());
    }
}

#[test]
fn a_volume_that_is_only_read_does_not_even_get_its_hints() {
    let mut volume = Volume::sample().marked();
    volume.set_first("/Home/Pictures", 0);
    let disk = Failing::new(volume.image);
    let mut opened = Fat32::open(disk.clone(), clock).unwrap().0;
    let damage = opened.check().unwrap().damage.unwrap();
    disk.left.set(3);
    assert!(opened.repair(damage, &report_text, &mut |_| {}).is_err());
    disk.left.set(usize::MAX);
    // Somebody wants to know how much is free, which nobody knew.
    assert!(opened.info().unwrap().free_bytes > 0);
    opened.sync().unwrap();
    assert_eq!(disk.writes(), 0);
}

#[test]
fn a_look_finds_what_a_check_finds() {
    let sound = Volume::sample();
    let mut found = BTreeMap::new();
    let (mut copies, mut in_order) = (0, 0);
    for number in 0..volumes(2000) / 4 {
        let (mut volume, what) = damaged_by_chance(&sound, number);
        if number % 3 == 0 {
            // A folder that has lost its end, in one FAT or in both.
            let chain = sound.chain("/Home/Pictures/Rome in the spring");
            volume = sound.clone().marked();
            volume.set_link(chain[1], if number % 2 == 0 { END } else { 0x0ABC_DEF0 });
            if number % 9 == 0 {
                let other = volume.fat + volume.fat_bytes + chain[1] as usize * 4;
                volume.image[other..other + 4].copy_from_slice(&chain[2].to_le_bytes());
            }
        }
        let disk = Failing::new(volume.image);
        let Ok((mut opened, _)) = Fat32::open(disk.clone(), clock) else { continue };
        if !opened.was_dirty() || disk.writes() > 0 {
            continue;
        }
        let look = opened.look(&mut |_| {});
        let only = opened.find_damage();
        assert_eq!(disk.writes(), 0);
        let check = opened.check().unwrap();
        let damage = match &look {
            Ok(look) => look.damage,
            // There is something, and it cannot be put right.
            Err(_) => check.damage,
        };
        assert_eq!(only, Ok(damage), "{number} ({what:?})");
        assert_eq!(damage.is_some(), check.damage.is_some() || check.rescue.is_some(), "{number} ({what:?}): {look:?}, {check:?}");
        if check.damage.is_some() {
            assert_eq!(damage, check.damage, "{number} ({what:?})");
        }
        *found.entry(check.damage).or_insert(0) += 1;
        copies += u32::from(check.rescue.is_some());
        in_order += u32::from(damage.is_none());
    }
    assert!(found.len() > 8 && copies > 5 && in_order > 5, "{found:?}, {copies}, {in_order}");
}

#[test]
fn a_disk_that_cannot_be_read_is_not_written_to() {
    let damaged = damaged_in_many_places();
    let whole = put_right(damaged.image.clone()).1.tree();
    let (mut before, mut in_the_middle) = (0, 0);
    for left in 0.. {
        let disk = Failing::new(damaged.image.clone());
        let mut volume = Fat32::open(disk.clone(), clock).unwrap().0;
        let damage = volume.check().unwrap().damage.unwrap();
        // From here on so many requests are answered, and no more.
        disk.left.set(left);
        let result = volume.repair(damage, &report_text, &mut |_| {});
        if result.is_ok() {
            break;
        }
        assert_eq!(volume.health().read_only, Some("the volume needs a check"));
        disk.left.set(usize::MAX);
        // It can still be read, and nothing can be changed on it.
        assert_eq!(volume.metadata("/hello.txt").unwrap().size, 6);
        let refused = Err(FsError::Corrupt("the volume needs a check"));
        assert_eq!(volume.write("/new.txt", b"new", WriteMode::Replace), refused);
        assert_eq!(volume.overwrite("/hello.txt", 0, b"J"), refused);
        assert_eq!(volume.create_dir("/new"), refused);
        assert_eq!(volume.remove("/hello.txt"), refused);
        assert_eq!(volume.rename("/hello.txt", "/new.txt"), refused);
        if disk.writes() == 0 {
            before += 1;
            assert_eq!(in_the_middle, 0, "what is needed is read before the first write");
            assert!(disk.image() == damaged.image);
        } else {
            in_the_middle += 1;
            is_repaired_as(&disk.image(), &damaged, &whole).unwrap();
        }
    }
    assert!(before > 20 && in_the_middle > 0, "{before} {in_the_middle}");
}

#[test]
fn damage_that_somebody_comes_across_gets_the_volume_its_mark() {
    let mut volume = Volume::sample();
    let chain = volume.chain("/Home/big.bin");
    volume.set_link(chain[20], 0);
    let disk = Failing::new(volume.image);
    let (mut opened, _) = Fat32::open(disk.clone(), clock).unwrap();
    assert!(!opened.was_dirty());
    let mut buffer = vec![0; 60_000];
    assert_eq!(opened.read_at("/hello.txt", 0, &mut buffer), Ok(6));
    assert!(!opened.has_seen_damage());
    assert_eq!(opened.read_at("/Home/big.bin", 0, &mut buffer), Err(FsError::Corrupt("cluster chain runs into free space")));
    assert!(opened.has_seen_damage());
    assert_eq!(disk.writes(), 0);
    opened.settle().unwrap();
    // The next start looks at all of it.
    let (repair, _) = put_right(disk.image());
    assert_eq!(paths(&repair.unwrap().shortened), ["/Home/big.bin"]);

    // So does the one after a repair that somebody has asked for and that has failed.
    let mut volume = Volume::sample();
    volume.set_first("/Empty", 0);
    let disk = Failing::new(volume.image);
    let (mut opened, _) = Fat32::open(disk.clone(), clock).unwrap();
    let damage = opened.check().unwrap().damage.unwrap();
    disk.left.set(1);
    assert!(opened.repair(damage, &report_text, &mut |_| {}).is_err());
    disk.left.set(usize::MAX);
    assert_eq!(disk.writes(), 0);
    opened.unmount().unwrap();
    assert_eq!(paths(&put_right(disk.image()).0.unwrap().lost), ["/Empty"]);
}

/// What of a tree does not depend on how often a repair had to begin: everything that is
/// in its place, the contents that have none, and how many folders have none.
fn essence(tree: &Tree) -> (Tree, Vec<&Vec<u8>>, usize) {
    let is_apart = |path: &str| path.starts_with("/recovered");
    let lost = tree.iter().filter(|(path, _)| is_apart(path) && !path.ends_with("report.txt"));
    let mut contents: Vec<&Vec<u8>> = lost
        .filter_map(|(_, (_, node))| match node {
            Node::File(contents) => Some(contents).filter(|contents| !contents.is_empty()),
            Node::Folder => None,
        })
        .collect();
    contents.sort();
    // Not those that a repair makes for what it has found.
    let is_found = |path: &str| is_apart(path) && path.matches('/').count() > 1;
    let folders = tree.iter().filter(|(path, (_, node))| is_found(path) && *node == Node::Folder).count();
    (rest(tree, &[]), contents, folders)
}

/// Repairs what an earlier repair has left when it was cut off, and holds what comes of it
/// against what that one would have come to.
fn is_repaired_as(left: &[u8], before: &Volume, whole: &Tree) -> Result<(), String> {
    let (mut volume, _) = Fat32::open(MemoryDisk::from_vec(left.to_vec()), clock).map_err(|error| error.to_string())?;
    if volume.was_dirty() && let Some(damage) = volume.check().map_err(|error| error.to_string())?.damage {
        volume.repair(damage, &report_text, &mut |_| {}).map_err(|error| format!("the second repair: {error}"))?;
        let report = volume.check().map_err(|error| error.to_string())?;
        if report.damage.is_some() {
            return Err(format!("after the second repair: {report:?}"));
        }
    }
    let after = Volume::new(unmount(volume));
    check(&after.image, Strictness::Clean);
    if !before.in_use().is_subset(&after.in_use()) {
        return Err("something that was in use is thrown away".into());
    }
    let tree = after.tree();
    let ((mut places, lost, folders), (expected, expected_lost, expected_folders)) = (essence(&tree), essence(whole));
    // An empty file that was getting another name cannot be told from two.
    places.retain(|path, (_, node)| expected.contains_key(path) || *node != Node::File(Vec::new()));
    if places != expected {
        return Err(difference(&expected, &places));
    }
    if lost != expected_lost {
        return Err(format!("{} things without a place, not {}", lost.len(), expected_lost.len()));
    }
    if folders != expected_folders {
        return Err(format!("{folders} folders without a place, not {expected_folders}"));
    }
    Ok(())
}

#[test]
fn a_power_cut_at_any_moment_of_a_repair() {
    let damaged = damaged_in_many_places();
    let whole = put_right(damaged.image.clone()).1.tree();
    let contents = Contents::new(damaged.image.clone());
    let disk = CutDisk::new(contents.clone());
    let mut volume = Fat32::open(disk.clone(), clock).unwrap().0;
    let damage = volume.check().unwrap().damage.unwrap();
    assert_eq!(disk.event_count(), 0);
    volume.repair(damage, &report_text, &mut |_| {}).unwrap();
    let events = disk.events();
    let (mut cuts, mut begun) = (0, 0);
    for order in [Order::Kept, Order::Any] {
        each_cut(&contents, &events, order, &mut |cut, left| {
            cuts += 1;
            let image = left.image();
            let volume = Fat32::open(MemoryDisk::from_vec(image.clone()), clock).map_err(|error| error.to_string())?.0;
            begun += usize::from(volume.is_in_repair());
            // Nothing happens to the volume before it says what is happening.
            if !volume.is_in_repair() && volume.was_dirty() && image != damaged.image {
                return Err(format!("{cut}: it does not say that a repair was begun"));
            }
            is_repaired_as(&image, &damaged, &whole).map_err(|error| format!("{cut}: {error}"))?;
            if cuts % 50 == 0 {
                is_in_order_for_others(&put_right_again(image))?;
            }
            Ok(())
        })
        .unwrap();
    }
    assert!(cuts > 300 && begun * 10 > cuts * 9, "{begun} of {cuts}");
}

/// Starts from a volume, repairs it if that is needed, and gives it back.
fn put_right_again(image: Vec<u8>) -> Vec<u8> {
    let mut volume = Fat32::open(MemoryDisk::from_vec(image), clock).unwrap().0;
    if volume.was_dirty() && let Some(damage) = volume.check().unwrap().damage {
        volume.repair(damage, &report_text, &mut |_| {}).unwrap();
    }
    unmount(volume)
}

#[test]
fn a_volume_without_room() {
    let fill = |volume: &mut Volume| {
        for cluster in 2..volume.cluster_limit() {
            if volume.link(cluster) == 0 {
                volume.set_link(cluster, BAD);
            }
        }
        // The number of free clusters is not believed in a volume that has its mark.
    };
    // The folder that is gone needs a place.
    let mut volume = Volume::sample().marked();
    volume.set_first("/Home/Pictures", 0);
    fill(&mut volume);
    let mut opened = Fat32::open(MemoryDisk::from_vec(volume.image.clone()), clock).unwrap().0;
    let damage = opened.check().unwrap().damage.unwrap();
    assert_eq!(opened.look(&mut |_| {}), Err(FsError::NoSpace));
    // Whoever only wants to know whether it is damaged hears that.
    assert_eq!(opened.find_damage(), Ok(Some(damage)));
    assert_eq!(opened.repair(damage, &report_text, &mut |_| {}), Err(FsError::NoSpace));
    assert_eq!(opened.health().read_only, Some("the volume needs a check"));
    assert_eq!(opened.into_device().writes, 0);

    // A size needs none. There is no report then.
    let mut volume = Volume::sample().marked();
    volume.set_size("/Home/big.bin", 1 << 30);
    fill(&mut volume);
    let (repair, _) = put_right(volume.image);
    let repair = repair.unwrap();
    assert_eq!((repair.folder, paths(&repair.shortened)), (None, vec!["/Home/big.bin"]));

    // Nor is a file copied without room for it: the second one ends early.
    let mut volume = Volume::sample().marked();
    let (big, plan) = (volume.chain("/Home/big.bin"), volume.chain("/Home/Documents/plan.txt"));
    volume.set_link(plan[3], big[big.len() - (plan.len() - 4)]);
    fill(&mut volume);
    // One for the folder, for the rest of the plan. The root folder has room.
    let free = (2..volume.cluster_limit()).rfind(|&cluster| volume.link(cluster) == BAD).unwrap();
    volume.set_link(free, 0);
    let (repair, _) = put_right(volume.image);
    let repair = repair.unwrap();
    assert_eq!((repair.copied.count, repair.shortened.count, repair.recovered.count), (0, 1, 1));
}

// --- Damage at every place, and by chance --------------------------------------

/// Starts from a volume of which nothing is known. It is in order afterwards, or it was
/// refused without a word written on it, which gives `None`. `ask_others` is told whether
/// there was more to do than a check does.
fn try_to_put_right(image: Vec<u8>, ask_others: impl Fn(bool) -> bool) -> Result<Option<Volume>, String> {
    let mut is_repaired = false;
    let opened = catch_unwind(AssertUnwindSafe(|| {
        let disk = Failing::new(image);
        let Ok((mut volume, _)) = Fat32::open(disk.clone(), clock) else {
            return Ok(None);
        };
        if volume.was_dirty() {
            let writes = disk.writes();
            let Some(damage) = volume.check().map_err(|error| format!("check: {error}"))?.damage else {
                volume.unmount().map_err(|error| format!("unmount: {error}"))?;
                return Ok(Some(disk.image()));
            };
            let repair = match volume.repair(damage, &report_text, &mut |_| {}) {
                Ok(repair) => repair,
                Err(error) => {
                    let has_written = disk.writes() != writes;
                    // Reading goes on, as far as that is possible.
                    let _ = try_driver_tree(&mut volume);
                    return if has_written { Err(format!("it was given up in the middle: {error}")) } else { Ok(None) };
                }
            };
            is_repaired = true;
            let tree = try_driver_tree(&mut volume).map_err(|error| format!("it cannot be read: {error}"))?;
            has_what_it_says(&repair, &tree)?;
        }
        volume.unmount().map_err(|error| format!("unmount: {error}"))?;
        Ok(Some(disk.image()))
    }));
    let Some(image) = opened.map_err(|_| "a panic")?? else {
        return Ok(None);
    };
    let after = Volume::new(image);
    catch_unwind(AssertUnwindSafe(|| check(&after.image, Strictness::Clean))).map_err(|_| "the checker finds fault with it")?;
    catch_unwind(AssertUnwindSafe(|| after.tree())).map_err(|_| "it cannot be read")?;
    if ask_others(is_repaired) && let Err(said) = is_in_order_for_others(&after.image) {
        // It finds fault with every short name of more than six letters that are not ASCII,
        // which other languages are full of, and dice as well.
        // Those it writes as numbers behind a backslash.
        let names = said.split("Bad short file name (").skip(1);
        let is_that = names.map(|name| name.split(')').next().unwrap().matches('\\').count()).all(|count| count > 6);
        let others = ["cluster", "size", "bytes", "Orphan", "Duplicate", "Free", "differ", "Directory", "Bad entry"];
        let is_more = others.iter().any(|other| said.replace("/2920 clusters", "").contains(other));
        if !is_that || is_more {
            return Err(said);
        }
    }
    Ok(Some(after))
}

#[test]
fn a_fat_that_is_damaged_at_any_place() {
    let sound = Volume::sample();
    let original = sound.tree();
    let in_use = sound.in_use();
    // Whose clusters they are.
    let mut owners = BTreeMap::new();
    for (path, (_, node)) in &original {
        if matches!(node, Node::Folder) || !contents(&original, path).is_empty() {
            owners.extend(sound.chain(path).into_iter().map(|cluster| (cluster, path.clone())));
        }
    }
    let free = (2..sound.cluster_limit()).rfind(|&cluster| sound.link(cluster) == 0).unwrap();
    let mut rng = Rng::new(7);
    let clusters: Vec<u32> = in_use.iter().copied().collect();
    for (count, &cluster) in clusters.iter().enumerate() {
        for next in [0, BAD, END, cluster, free, 0x0ABC_DEF0, *rng.pick(&clusters)] {
            let mut volume = sound.clone().marked();
            volume.set_link(cluster, next);
            let what = format!("cluster {cluster} leads to {next:#x}");
            let after = try_to_put_right(volume.image.clone(), |_| count % 8 == 0).unwrap_or_else(|error| panic!("{what}: {error}"));
            let Some(after) = after else {
                assert_eq!(cluster, 2, "{what}: only a root folder cannot be done without");
                continue;
            };
            // What is not of this file, and not in this folder, is as it was. A volume that
            // has lost the first cluster of its root folder begins anew.
            let Some(owner) = owners.get(&cluster) else { continue };
            let tree = after.tree();
            for (path, entry) in original.iter().filter(|(path, _)| !path.starts_with(owner.as_str())) {
                assert_eq!(tree.get(path), Some(entry), "{what}, of {owner}: {path}");
            }
            // Of a file that was in use nothing is thrown away, unless that was the end of
            // it and is a leftover for anybody.
            let kept = after.in_use();
            assert!(volume.in_use().iter().all(|cluster| kept.contains(cluster) || next == END || next == *cluster), "{what}");
        }
    }
}

#[test]
fn a_folder_that_is_damaged_at_any_place() {
    let sound = Volume::sample();
    let original = sound.tree();
    let mut rng = Rng::new(11);
    let mut count = 0;
    for folder in ["", "/Home", "/Home/Documents", "/Home/Pictures/Rome in the spring", "/Empty"] {
        let clusters = sound.chain_from(if folder.is_empty() { 2 } else { sound.first(folder) });
        for cluster in clusters {
            for at in 0..512 {
                for value in [0, rng.next() as u8] {
                    let mut volume = sound.clone().marked();
                    if volume.cluster(cluster)[at] == value {
                        continue;
                    }
                    // Others read what is behind the end of a folder, and a check does not
                    // care for it.
                    let is_behind = volume.cluster(cluster)[at / 32 * 32] == 0;
                    volume.cluster(cluster)[at] = value;
                    count += 1;
                    let what = format!("byte {at} of cluster {cluster} of \"{folder}\" is {value:#x}");
                    let after = try_to_put_right(volume.image, |is_repaired| count % 40 == 0 && (is_repaired || !is_behind)).unwrap_or_else(|error| panic!("{what}: {error}"));
                    let tree = after.unwrap_or_else(|| panic!("{what}: refused")).tree();
                    // One byte costs one name at the most, and everything that is behind it.
                    let gone = original.iter().filter(|(path, entry)| {
                        let is_in_it = path.rsplit_once('/').is_some_and(|(parent, _)| parent == folder.to_lowercase());
                        is_in_it && tree.get(*path) != Some(*entry)
                    });
                    let gone: Vec<_> = gone.map(|(path, _)| path).collect();
                    assert!(gone.len() <= 1 || value == 0, "{what}: {gone:?}");
                }
            }
        }
    }
}

/// How many volumes are damaged by chance. For a longer run: `DUFFOS_VOLUMES=50000`.
fn volumes(usual: u64) -> u64 {
    std::env::var("DUFFOS_VOLUMES").ok().and_then(|number| number.parse().ok()).unwrap_or(usual)
}

/// The sample volume, damaged in one to eight places by chance. Also says where.
fn damaged_by_chance(sound: &Volume, number: u64) -> (Volume, Vec<(u32, u32, usize)>) {
    let clusters: Vec<u32> = sound.in_use().into_iter().collect();
    let folders: Vec<u32> = ["/Home", "/Home/Documents", "/Home/Pictures", "/Home/Pictures/Rome in the spring", "/Empty"]
        .iter()
        .flat_map(|path| sound.chain(path))
        .chain(sound.chain_from(2))
        .collect();
    let mut rng = Rng::new(number);
    let mut volume = sound.clone().marked();
    let mut what = Vec::new();
    for _ in 0..=rng.below(8) {
        let cluster = *rng.pick(&clusters);
        let folder = *rng.pick(&folders);
        let slot = rng.below(16) * 32;
        match rng.below(9) {
            0 => volume.set_link(cluster, rng.next() as u32 & 0x0FFF_FFFF),
            1 => volume.set_link(cluster, *Rng::new(rng.next()).pick(&clusters)),
            2 => volume.set_link(cluster, *Rng::new(rng.next()).pick(&[0, 1, BAD, END])),
            3 => volume.cluster(folder)[slot..slot + 32].copy_from_slice(&rng.bytes(32)),
            4 => volume.cluster(folder)[slot + 26..slot + 28].copy_from_slice(&(cluster as u16).to_le_bytes()),
            5 => volume.cluster(folder)[slot + 28..slot + 32].copy_from_slice(&(rng.next() as u32).to_le_bytes()),
            6 => volume.cluster(folder)[slot + rng.below(32)] = rng.next() as u8,
            7 => {
                let other = volume.cluster(*Rng::new(rng.next()).pick(&clusters)).to_vec();
                volume.cluster(folder).copy_from_slice(&other);
            }
            _ => {
                // A sector of one of the FATs, or of a folder, is gone.
                let at = match rng.below(3) {
                    0 => volume.cluster_place(folder),
                    copy => volume.fat + (copy - 1) * volume.fat_bytes + rng.below(3) * 512,
                };
                let with = *rng.pick(&[0, 0xFF]);
                volume.image[at..at + 512].fill(with);
            }
        }
        what.push((cluster, folder, slot));
    }
    (volume, what)
}

#[test]
fn volumes_that_are_damaged_by_chance() {
    let sound = Volume::sample();
    let (mut repaired, mut refused) = (0, 0);
    let count = volumes(2000);
    for number in 0..count {
        let (volume, what) = damaged_by_chance(&sound, number);
        match try_to_put_right(volume.image, |is_repaired| is_repaired && number % 10 == 0) {
            Ok(Some(_)) => repaired += 1,
            Ok(None) => refused += 1,
            Err(error) => panic!("volume {number} ({what:?}): {error}"),
        }
    }
    println!("{repaired} repaired, {refused} refused");
    assert!(refused * 5 < count, "{refused} of {count} were refused");
}

#[test]
fn repairs_that_are_cut_off_by_chance() {
    let sound = Volume::sample();
    let (mut cuts, mut cuts_with_two_fats) = (0, 0);
    let mut errors = Vec::new();
    for number in 0..volumes(2000) / 20 {
        let (mut volume, what) = damaged_by_chance(&sound, number);
        let fats = volume.fat..volume.fat + volume.fat_bytes;
        let is_the_same = number % 4 != 0;
        if is_the_same {
            let end = fats.end;
            volume.image.copy_within(fats, end);
        }
        let before = Contents::new(volume.image.clone());
        let disk = CutDisk::new(before.clone());
        let Ok((mut opened, _)) = Fat32::open(disk.clone(), clock) else { continue };
        let Some(damage) = opened.check().unwrap().damage else { continue };
        let found = disk.event_count();
        if opened.repair(damage, &report_text, &mut |_| {}).is_err() {
            continue;
        }
        opened.unmount().unwrap();
        let whole = driver_tree(&mut opened);
        let mut dice = Rng::new(number);
        let result = each_cut(&before, &disk.events(), Order::Any, &mut |cut, left| {
            if cut.told <= found || !dice.chance(4) {
                return Ok(());
            }
            cuts += 1;
            let result = if is_the_same {
                is_repaired_as(&left.image(), &volume, &whole)
            } else {
                // The FAT that was the worse one can have got sectors of the other, and lead
                // to more now.
                cuts_with_two_fats += 1;
                try_to_put_right(left.image(), |_| false).and_then(|after| after.map(drop).ok_or("it was refused".into()))
            };
            result.map_err(|error| format!("{cut}: {error}"))
        });
        errors.extend(result.err().map(|error| format!("volume {number} ({what:?}), {error}")));
    }
    assert!(errors.is_empty(), "{} of them, as {}", errors.len(), errors[..errors.len().min(9)].join("\n"));
    println!("{cuts} cuts");
    assert!(cuts > 300 && cuts_with_two_fats > 100, "{cuts}, {cuts_with_two_fats}");
}
