//! Archives that are made on a FAT32 volume in memory, and unpacked there.

use std::collections::BTreeMap;

use duffos_fs::block::{MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{Listing, Timestamp, VolumeInfo};
use duffos_net::time::Zone;

use super::*;
use crate::testing::Numbers;
use crate::{Entry, gzip, tar, zip};

type Disk = Fat32<MemoryDisk>;

const NOW: Timestamp = Timestamp { year: 2026, month: 12, day: 24, hour: 1, minute: 2, second: 4 };

/// An empty volume of 36 MB, just large enough to count as FAT32 with clusters
/// of 512 bytes, with the folders of DuffOS.
fn disk() -> Disk {
    let mut image = vec![0u8; 72 * 1024 * SECTOR_SIZE];
    let options = fatfs::FormatVolumeOptions::new().fat_type(fatfs::FatType::Fat32).bytes_per_cluster(512);
    fatfs::format_volume(std::io::Cursor::new(&mut image[..]), options).unwrap();
    let mut disk = Fat32::mount(MemoryDisk::from_vec(image), || NOW).unwrap();
    for folder in ["/System", "/Apps", "/Home", "/docs"] {
        disk.create_dir(folder).unwrap();
    }
    disk
}

fn put(disk: &mut Disk, path: &str, data: &[u8]) {
    let mut folder = String::from(path::ROOT);
    for part in path::components(path::parent(path)) {
        folder = path::join(&folder, part);
        if disk.metadata(&folder).is_err() {
            disk.create_dir(&folder).unwrap();
        }
    }
    disk.write(path, data, WriteMode::Replace).unwrap();
}

/// Everything below a folder: the files with their bytes, folders with none and
/// a `/` behind their names.
fn tree(disk: &mut Disk, folder: &str) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![String::from(folder)];
    while let Some(at) = pending.pop() {
        for thing in disk.list(&at).unwrap() {
            let path = path::join(&at, &thing.name);
            let name = path[folder.len()..].trim_start_matches('/').to_string();
            if thing.is_dir {
                found.insert(name + "/", Vec::new());
                pending.push(path);
            } else {
                let mut data = vec![0; thing.size as usize];
                assert_eq!(disk.read_at(&path, 0, &mut data).unwrap(), data.len());
                found.insert(name, data);
            }
        }
    }
    found
}

fn names(tree: &BTreeMap<String, Vec<u8>>) -> Vec<&str> {
    tree.keys().map(String::as_str).collect()
}

/// Says yes to everything for a while, and answers what it is told to.
struct Watching {
    answers: Vec<Answer>,
    asked: Vec<String>,
    /// How many times it still says that it may go on.
    left: usize,
    /// The last thing it was told.
    done: u64,
    total: u64,
}

fn watching(answers: &[Answer]) -> Watching {
    Watching { answers: answers.to_vec(), asked: Vec::new(), left: usize::MAX, done: 0, total: 0 }
}

impl Watch for Watching {
    fn go_on(&mut self, progress: Progress<'_>) -> bool {
        assert!(progress.done <= progress.total, "{progress:?}");
        if self.total == progress.total {
            assert!(progress.done >= self.done, "{progress:?} after {}", self.done);
        }
        (self.done, self.total) = (progress.done, progress.total);
        self.left = self.left.saturating_sub(1);
        self.left > 0
    }

    fn taken(&mut self, taken: Taken<'_>) -> Answer {
        self.asked.push(format!("{} {} {}", taken.path, taken.there.0, taken.new.0));
        self.answers.remove(0)
    }
}

fn read(disk: &mut Disk, path: &str) -> Contents {
    Contents::read(disk, path, Zone::UTC, &mut watching(&[])).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn info(disk: &mut Disk) -> VolumeInfo {
    duffos_fs::FileSystem::info(disk).unwrap()
}

fn unpack_all(disk: &mut Disk, archive: &str, into: &str, watch: &mut Watching) -> (Done, Result<(), Failure>) {
    let contents = read(disk, archive);
    let volume = info(disk);
    let unpacking = Unpacking { contents: &contents, chosen: None, from: "", into, volume: &volume, zone: Zone::UTC };
    unpack(disk, &unpacking, watch)
}

/// Unpacks without being asked anything, and nothing goes wrong.
fn unpacked(disk: &mut Disk, archive: &str, into: &str) -> Done {
    let (done, end) = unpack_all(disk, archive, into, &mut watching(&[]));
    assert_eq!((end, &done.failed[..]), (Ok(()), &[][..]), "{archive}");
    done
}

fn pack_things(disk: &mut Disk, archive: &str, things: &[&str], watch: &mut Watching) -> (Done, Result<(), Failure>) {
    let things: Vec<String> = things.iter().map(|thing| thing.to_string()).collect();
    pack(disk, archive, "", &things, Zone::UTC, watch)
}

fn packed(disk: &mut Disk, archive: &str, things: &[&str]) -> Done {
    let (done, end) = pack_things(disk, archive, things, &mut watching(&[]));
    assert_eq!((end, &done.failed[..]), (Ok(()), &[][..]), "{archive}");
    done
}

/// A ZIP of files with these names and bytes, made without a look at the names:
/// each is written under another one, which is replaced afterwards.
fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = Vec::new();
    let mut out = |piece: &[u8]| {
        archive.extend_from_slice(piece);
        Ok(())
    };
    let stand_in = |number: usize, name: &str| format!("{:=<length$}", format!("#{number}"), length = name.len());
    let mut writer = zip::Writer::new(&mut out);
    for (number, (name, data)) in files.iter().enumerate() {
        writer.add_file(&stand_in(number, name), Some(NOW), data.len() as u64, &mut crate::testing::from(data)).unwrap();
    }
    writer.finish().unwrap();
    for (number, (name, _)) in files.iter().enumerate() {
        let wanted = stand_in(number, name).into_bytes();
        for at in 0..=archive.len() - wanted.len() {
            if archive[at..].starts_with(&wanted) {
                archive[at..at + wanted.len()].copy_from_slice(name.as_bytes());
            }
        }
    }
    archive
}

/// Some files and folders below `/Home/things`.
fn things(disk: &mut Disk) -> BTreeMap<String, Vec<u8>> {
    let mut numbers = Numbers::new(9);
    put(disk, "/Home/things/letter to anna.txt", b"Dear Anna");
    put(disk, "/Home/things/empty.txt", b"");
    put(disk, "/Home/things/photos/sea.jpg", &numbers.data(1_300_000));
    put(disk, "/Home/things/photos/2026/perch\u{e9} no.txt", &numbers.data(WRITE_BYTES));
    disk.create_dir("/Home/things/nothing in it").unwrap();
    tree(disk, "/Home/things")
}

#[test]
fn what_is_packed_comes_out_again() {
    for kind in ["zip", "tar", "tar.gz", "tgz"] {
        let mut disk = disk();
        let before = things(&mut disk);
        let archive = format!("/Home/all.{kind}");
        let mut watch = watching(&[]);
        let (done, end) = pack_things(&mut disk, &archive, &["/Home/things"], &mut watch);
        assert_eq!(end, Ok(()), "{kind}");
        assert_eq!((done.files, done.folders, done.failed.len()), (4, 4, 0), "{kind}");
        assert_eq!(done.bytes, before.values().map(|data| data.len() as u64).sum::<u64>());
        assert!(watch.total >= done.bytes);
        // Nothing is left of how it was made.
        assert_eq!(names(&tree(&mut disk, "/Home")).iter().filter(|name| !name.starts_with("things")).count(), 1);

        let done = unpacked(&mut disk, &archive, "/Home/new/folder");
        assert_eq!((done.files, done.folders), (4, 4), "{kind}");
        assert!(tree(&mut disk, "/Home/new/folder/things") == before, "{kind}");
        let contents = read(&mut disk, &archive);
        assert_eq!(contents.entries[0].name, "things");
        assert_eq!(contents.entries.iter().find(|entry| !entry.is_dir).unwrap().modified, Some(NOW), "{kind}");
    }
}

#[test]
fn a_gzip_is_one_file() {
    let mut disk = disk();
    let data = Numbers::new(3).data(700_000);
    put(&mut disk, "/Home/notes.txt", &data);
    let done = packed(&mut disk, "/Home/notes.txt.gz", &["/Home/notes.txt"]);
    assert_eq!((done.files, done.bytes), (1, 700_000));
    let contents = read(&mut disk, "/Home/notes.txt.gz");
    assert_eq!((contents.entries.len(), contents.entries[0].size), (1, 700_000));
    // It is called as the archive is, whatever stands in it.
    disk.rename("/Home/notes.txt.gz", "/Home/other.txt.gz").unwrap();
    assert_eq!(folder_for(&read(&mut disk, "/Home/other.txt.gz"), "/docs"), "/docs");
    unpacked(&mut disk, "/Home/other.txt.gz", "/docs");
    assert!(tree(&mut disk, "/docs") == BTreeMap::from([("other.txt".to_string(), data)]));

    for (archive, things) in
        [("/Home/a.gz", &["/Home/notes.txt", "/Home/other.txt.gz"][..]), ("/Home/a.gz", &["/docs"]), ("/Home/other.txt.gz", &["/Home/notes.txt"])]
    {
        let (_, end) = pack_things(&mut disk, archive, things, &mut watching(&[]));
        assert_eq!(end, Err(Failure::OneFile), "{archive}");
    }
}

#[test]
fn more_is_added_to_an_archive() {
    for kind in ["zip", "tar", "tgz"] {
        let mut disk = disk();
        things(&mut disk);
        let archive = format!("/Home/a.{kind}");
        packed(&mut disk, &archive, &["/Home/things"]);
        put(&mut disk, "/docs/things/letter to anna.txt", b"Dear Anna, once more");
        put(&mut disk, "/docs/things/EMPTY.TXT", b"not any more");
        put(&mut disk, "/docs/things/photos/sea.jpg", b"the sea");
        put(&mut disk, "/docs/things/photos/sky.jpg", b"the sky");
        put(&mut disk, "/docs/things/nothing in it", b"a file");
        let mut watch = watching(&[Answer::Replace, Answer::KeepBoth, Answer::Skip]);
        let (done, end) = pack_things(&mut disk, &archive, &["/docs/things", "/docs/things/photos/sky.jpg"], &mut watch);
        assert_eq!((end, &done.failed[..]), (Ok(()), &[][..]), "{kind}");
        assert_eq!((done.files, done.skipped), (5, 1), "{kind}");
        assert_eq!(watch.asked, ["things/EMPTY.TXT 0 12", "things/letter to anna.txt 9 20", "things/photos/sea.jpg 1300000 7"]);

        unpacked(&mut disk, &archive, "/Home/out");
        let mut found = tree(&mut disk, "/Home/out");
        assert_eq!(found.remove("things/photos/sea.jpg").map(|data| data.len()), Some(1_300_000));
        assert_eq!(found.remove("things/photos/2026/perch\u{e9} no.txt").map(|data| data.len()), Some(WRITE_BYTES));
        let found: Vec<(&str, &str)> =
            found.iter().map(|(name, data)| (name.as_str(), std::str::from_utf8(data).unwrap())).collect();
        assert_eq!(
            found,
            [
                ("sky.jpg", "the sky"),
                ("things/", ""),
                ("things/EMPTY.TXT", "not any more"),
                ("things/letter to anna 2.txt", "Dear Anna, once more"),
                ("things/letter to anna.txt", "Dear Anna"),
                ("things/nothing in it 2", "a file"),
                ("things/nothing in it/", ""),
                ("things/photos/", ""),
                ("things/photos/2026/", ""),
                ("things/photos/sky.jpg", "the sky"),
            ],
            "{kind}"
        );

        // Into a folder of it.
        let more = [String::from("/docs/things/photos")];
        let (done, end) = pack(&mut disk, &archive, "things/new", &more, Zone::UTC, &mut watching(&[]));
        assert_eq!((done.files, end), (2, Ok(())), "{kind}");
        let contents = read(&mut disk, &archive);
        assert!(contents.entries.iter().any(|entry| entry.name == "things/new/photos/sea.jpg"), "{kind}");
    }
}

#[test]
fn a_folder_that_meets_a_file_gets_another_name() {
    let mut disk = disk();
    put(&mut disk, "/Home/photos", b"a file");
    packed(&mut disk, "/Home/a.zip", &["/Home/photos"]);
    put(&mut disk, "/docs/photos/sea.jpg", b"the sea");
    // In the archive.
    packed(&mut disk, "/Home/a.zip", &["/docs/photos"]);
    unpacked(&mut disk, "/Home/a.zip", "/Home/out");
    assert_eq!(names(&tree(&mut disk, "/Home/out")), ["photos", "photos 2/", "photos 2/sea.jpg"]);
    // On the volume, both ways round.
    packed(&mut disk, "/Home/folder.zip", &["/docs/photos"]);
    unpacked(&mut disk, "/Home/folder.zip", "/Home");
    assert_eq!(names(&tree(&mut disk, "/Home/photos 2")), ["sea.jpg"]);
    packed(&mut disk, "/Home/file.zip", &["/Home/photos"]);
    unpacked(&mut disk, "/Home/file.zip", "/docs");
    assert_eq!(names(&tree(&mut disk, "/docs")), ["photos 2", "photos/", "photos/sea.jpg"]);
    // A folder that somebody has named has to be one.
    let (_, end) = unpack_all(&mut disk, "/Home/file.zip", "/Home/photos/in", &mut watching(&[]));
    assert_eq!(end, Err(Failure::Disk(FsError::NotAFolder)));
}

#[test]
fn whoever_has_the_name_already_is_asked_about() {
    let mut disk = disk();
    let archive = zip_of(&[("a.txt", b"new a"), ("b.txt", b"new b"), ("c.txt", b"new c"), ("c 2.txt", b"new c 2"), ("d.txt", b"new d")]);
    put(&mut disk, "/Home/a.zip", &archive);
    for name in ["A.TXT", "b.txt", "c.txt"] {
        put(&mut disk, &format!("/docs/{name}"), b"old");
    }
    let mut watch = watching(&[Answer::Replace, Answer::Skip, Answer::KeepBoth]);
    let (done, end) = unpack_all(&mut disk, "/Home/a.zip", "/docs", &mut watch);
    assert_eq!((end, done.files, done.skipped, done.failed.len()), (Ok(()), 4, 1, 0));
    assert_eq!(watch.asked, ["/docs/a.txt 3 5", "/docs/b.txt 3 5", "/docs/c.txt 3 5"]);
    let found = tree(&mut disk, "/docs");
    let found: Vec<(&str, &str)> = found.iter().map(|(name, data)| (name.as_str(), std::str::from_utf8(data).unwrap())).collect();
    let after = [("A.TXT", "new a"), ("b.txt", "old"), ("c 2 2.txt", "new c 2"), ("c 2.txt", "new c"), ("c.txt", "old"), ("d.txt", "new d")];
    assert_eq!(found, after);

    // Cancel leaves what was done until then.
    let mut watch = watching(&[Answer::Replace, Answer::Cancel]);
    let (done, end) = unpack_all(&mut disk, "/Home/a.zip", "/docs", &mut watch);
    assert_eq!((end, done.files), (Err(Failure::Cancelled), 1));
}

#[test]
fn what_only_looks_the_same_is_never_replaced() {
    // The first way is that of a Mac, the second one that of a keyboard.
    const APART: &str = "Perche\u{301}";
    const TOGETHER: &str = "Perch\u{e9}";
    let mut disk = disk();
    let mac = zip_of(&[(&format!("{APART}/"), b""), (&format!("{APART}/{APART}.txt"), b"mac"), ("plain.txt", b"plain")]);
    put(&mut disk, "/Home/mac.zip", &mac);

    // Into an empty folder: the names are such that they can be typed.
    unpacked(&mut disk, "/Home/mac.zip", "/Home/new");
    let inside = format!("{TOGETHER}/{TOGETHER}.txt");
    let found = tree(&mut disk, "/Home/new");
    assert_eq!(names(&found), [&format!("{TOGETHER}/"), &inside, "plain.txt"]);

    // Again, and what is there has the name only once the accents are put together. Of the
    // file with the same name somebody is asked, of the other one nobody.
    put(&mut disk, &format!("/Home/new/{inside}"), b"mine");
    let mut watch = watching(&[Answer::Replace]);
    let (done, end) = unpack_all(&mut disk, "/Home/mac.zip", "/Home/new", &mut watch);
    assert_eq!((end, done.files, watch.asked.as_slice()), (Ok(()), 2, &["/Home/new/plain.txt 5 5".to_string()][..]));
    let found = tree(&mut disk, "/Home/new");
    assert_eq!(names(&found), [&format!("{TOGETHER}/"), &format!("{TOGETHER}/{TOGETHER} 2.txt"), &inside, "plain.txt"]);
    assert_eq!(found[&inside], b"mine");

    // A folder with both: it is about the one with the name that the archive has.
    let (first, second) = (format!("{APART}/{APART}.txt"), format!("{APART}/{TOGETHER}.txt"));
    put(&mut disk, &format!("/Home/both/{first}"), b"old one");
    put(&mut disk, &format!("/Home/both/{second}"), b"mine");
    let mut watch = watching(&[Answer::Replace]);
    let (_, end) = unpack_all(&mut disk, "/Home/mac.zip", "/Home/both", &mut watch);
    assert_eq!((end, watch.asked), (Ok(()), vec![format!("/Home/both/{first} 7 3")]));
    let found = tree(&mut disk, "/Home/both");
    assert_eq!(names(&found), [&format!("{APART}/"), &first, &second, "plain.txt"]);
    assert_eq!((&found[&first][..], &found[&second][..]), (&b"mac"[..], &b"mine"[..]));

    // An archive with both: two files, and two folders.
    let both = [format!("{TOGETHER}.txt"), format!("{APART}.txt"), format!("{APART}/a"), format!("{TOGETHER}/a")];
    let files: Vec<(&str, &[u8])> = both.iter().map(|name| (name.as_str(), name.as_bytes())).collect();
    put(&mut disk, "/Home/both.zip", &zip_of(&files));
    unpacked(&mut disk, "/Home/both.zip", "/Home/two");
    let found = tree(&mut disk, "/Home/two");
    let expected = [format!("{TOGETHER}.txt"), format!("{TOGETHER} 2.txt"), format!("{TOGETHER}/a"), format!("{TOGETHER} 2/a")];
    for (name, from) in expected.iter().zip(&both) {
        assert_eq!(found[name], from.as_bytes(), "{name}");
    }
    // What is packed keeps its name to the byte.
    packed(&mut disk, "/Home/again.zip", &["/Home/both"]);
    let entries: Vec<String> = read(&mut disk, "/Home/again.zip").entries.into_iter().map(|entry| entry.name).collect();
    assert!(entries.contains(&format!("both/{first}")) && entries.contains(&format!("both/{second}")), "{entries:?}");
}

#[test]
fn an_archive_is_not_replaced_by_what_is_in_it() {
    let mut disk = disk();
    put(&mut disk, "/Home/a.zip", &zip_of(&[("a.zip", b"not one"), ("b.txt", b"b")]));
    let before = tree(&mut disk, "/Home")["a.zip"].clone();
    unpacked(&mut disk, "/Home/a.zip", "/Home");
    let found = tree(&mut disk, "/Home");
    assert_eq!(names(&found), ["a 2.zip", "a.zip", "b.txt"]);
    assert_eq!((&found["a.zip"], &found["a 2.zip"][..]), (&before, &b"not one"[..]));
    // Nor does it go into itself.
    packed(&mut disk, "/Home/all.zip", &["/Home"]);
    packed(&mut disk, "/Home/all.zip", &["/Home/b.txt", "/Home/all.zip"].map(|thing| if thing.ends_with("b.txt") { "/docs" } else { thing }));
    let contents = read(&mut disk, "/Home/all.zip");
    let names: Vec<&str> = contents.entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["Home", "Home/a 2.zip", "Home/a.zip", "Home/b.txt", "docs"]);
    // Whoever has typed its name may have done it in other letters.
    put(&mut disk, "/docs/caff\u{e8}/x.txt", b"x");
    for _ in 0..2 {
        let (_, end) = pack_things(&mut disk, "/docs/CAFF\u{c8}/all.zip", &["/docs/caff\u{e8}"], &mut watching(&[Answer::Replace]));
        assert_eq!((end, read(&mut disk, "/docs/caff\u{e8}/all.zip").entries.len()), (Ok(()), 2));
    }
}

#[test]
fn nothing_goes_into_the_folders_of_the_system() {
    let mut disk = disk();
    put(&mut disk, "/a file.txt", b"x");
    put(&mut disk, "/Home/a.zip", &zip_of(&[("notes.txt", b"n"), ("System/x.txt", b"x"), ("apps/y.txt", b"y")]));
    for into in ["/System", "/system/new", "/Apps/x", "/Home/../APPS"] {
        let (_, end) = unpack_all(&mut disk, "/Home/a.zip", into, &mut watching(&[]));
        assert!(matches!(end, Err(Failure::Kept("System" | "Apps"))), "{into}: {end:?}");
        let (_, end) = pack_things(&mut disk, &format!("{into}/new.zip"), &["/a file.txt"], &mut watching(&[]));
        assert!(matches!(end, Err(Failure::Kept("System" | "Apps"))), "{into}: {end:?}");
    }
    // The names of the archive lead there from the top of the volume, and then
    // nothing at all is unpacked.
    let (done, end) = unpack_all(&mut disk, "/Home/a.zip", "/", &mut watching(&[]));
    assert_eq!((done.files, &end), (0, &Err(Failure::Kept("System"))));
    assert_eq!(end.unwrap_err().to_string(), "nothing is put into /System, which belongs to the system");
    assert_eq!(names(&tree(&mut disk, "/")), ["Apps/", "Home/", "Home/a.zip", "System/", "a file.txt", "docs/"]);
    // Anywhere else they are names like others.
    unpacked(&mut disk, "/Home/a.zip", "/Home/out");
    assert_eq!(names(&tree(&mut disk, "/Home/out")), ["System/", "System/x.txt", "apps/", "apps/y.txt", "notes.txt"]);
}

#[test]
fn a_short_name_of_a_folder_of_the_system_is_seen_through() {
    // The driver gives "System" the short name SYSTEM; other systems can have
    // made others. What the folder is called in truth is what counts.
    struct Other(Disk);
    impl Files for Other {
        fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
            self.0.list(path)
        }
        fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
            self.0.metadata(&path.replace("SYSTEM~1", "System"))
        }
        fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
            self.0.read_at(path, offset, buffer)
        }
        fn write(&mut self, path: &str, _: &[u8], _: WriteMode) -> Result<(), FsError> {
            panic!("{path} is written")
        }
        fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
            panic!("{path} is made")
        }
        fn remove(&mut self, path: &str) -> Result<(), FsError> {
            panic!("{path} is removed")
        }
        fn rename(&mut self, from: &str, _: &str) -> Result<(), FsError> {
            panic!("{from} is renamed")
        }
        fn sync(&mut self, path: &str) -> Result<(), FsError> {
            panic!("{path} is synced")
        }
    }
    let mut disk = Other(disk());
    put(&mut disk.0, "/a~b/x.txt", b"x");
    let things = [String::from("/a~b/x.txt")];
    let (_, end) = pack(&mut disk, "/SYSTEM~1/a.zip", "", &things, Zone::UTC, &mut watching(&[]));
    assert_eq!(end, Err(Failure::Kept("System")));
    let (_, end) = pack(&mut disk.0, "/a~b/a.zip", "", &things, Zone::UTC, &mut watching(&[]));
    assert_eq!(end, Ok(()));
}

#[test]
fn bad_names_cost_only_themselves() {
    let mut disk = disk();
    let files: [(&str, &[u8]); 5] = [("../out.txt", b"1"), ("/System/x", b"2"), ("good.txt", b"3"), ("a/../../b", b"4"), ("What?.txt", b"5")];
    put(&mut disk, "/Home/a.zip", &zip_of(&files));
    let contents = read(&mut disk, "/Home/a.zip");
    assert_eq!(contents.refused(), 3);
    let (done, end) = unpack_all(&mut disk, "/Home/a.zip", "/Home/out", &mut watching(&[]));
    assert_eq!((end, done.files, done.failed.len()), (Ok(()), 2, 3));
    assert_eq!(
        done.told(2),
        [
            "../out.txt: it leads out of the folder",
            "/System/x: it begins at the top of a volume"
        ]
    );
    assert_eq!(names(&tree(&mut disk, "/Home")), ["a.zip", "out/", "out/What_.txt", "out/good.txt"]);
}

/// Changes the length that the list and the head of a file name.
fn with_size(mut archive: Vec<u8>, name: &str, size: u32) -> Vec<u8> {
    let at = (0..archive.len()).rev().find(|&at| archive[at..].starts_with(name.as_bytes())).unwrap();
    // The list has the length 22 bytes in front of the name.
    archive[at - 22..at - 18].copy_from_slice(&size.to_le_bytes());
    archive
}

#[test]
fn an_archive_that_lies_about_its_lengths_does_no_harm() {
    let mut disk = disk();
    let zeros = vec![0; 3_000_000];
    let honest = zip_of(&[("first.txt", b"first"), ("zeros.bin", &zeros), ("last.txt", b"last")]);
    // It says that there is less than comes out.
    put(&mut disk, "/Home/less.zip", &with_size(honest.clone(), "zeros.bin", 700_000));
    let free = info(&mut disk).free_bytes;
    let (done, end) = unpack_all(&mut disk, "/Home/less.zip", "/Home/less", &mut watching(&[]));
    assert_eq!((end, done.files), (Ok(()), 2));
    assert_eq!(done.told(9), ["zeros.bin: it is damaged (a file in it is longer than it says)"]);
    assert_eq!(names(&tree(&mut disk, "/Home/less")), ["first.txt", "last.txt"]);
    assert!(free - info(&mut disk).free_bytes < 5000);
    // It says that there is more.
    put(&mut disk, "/Home/more.zip", &with_size(honest.clone(), "zeros.bin", 3_000_001));
    let (done, end) = unpack_all(&mut disk, "/Home/more.zip", "/Home/more", &mut watching(&[]));
    assert_eq!((end, done.files), (Ok(()), 2));
    assert_eq!(names(&tree(&mut disk, "/Home/more")), ["first.txt", "last.txt"]);
    // More than the volume has room for: nothing is even begun.
    put(&mut disk, "/Home/huge.zip", &with_size(honest, "zeros.bin", u32::MAX - 1));
    let (done, end) = unpack_all(&mut disk, "/Home/huge.zip", "/Home/huge", &mut watching(&[]));
    assert_eq!(done, Done::default());
    assert!(matches!(end, Err(Failure::NoRoom { needed: 4_294_968_320, .. })), "{end:?}");
    assert!(!tree(&mut disk, "/Home").contains_key("huge/"));
}

#[test]
fn a_volume_that_is_full_keeps_what_it_has() {
    let mut disk = disk();
    let mut numbers = Numbers::new(1);
    let noise: Vec<u8> = (0..4_000_000).map(|_| numbers.next() as u8).collect();
    put(&mut disk, "/Home/a.bin", &noise);
    packed(&mut disk, "/Home/a.zip", &["/Home/a.bin"]);
    let archive = tree(&mut disk, "/Home")["a.zip"].clone();
    // All but one megabyte and a half is taken.
    let rest = info(&mut disk).free_bytes - 1_500_000;
    put(&mut disk, "/docs/fill", &vec![0; rest as usize]);
    let before = tree(&mut disk, "/");

    let (_, end) = unpack_all(&mut disk, "/Home/a.zip", "/Home/out", &mut watching(&[]));
    assert!(matches!(end, Err(Failure::NoRoom { needed: 4_000_256, .. })), "{end:?}");
    assert!(end.unwrap_err().to_string().starts_with("it needs 3.8 MB, and 1.4 MB are free"));
    // What an archive will take is not known before.
    let (_, end) = pack_things(&mut disk, "/Home/b.zip", &["/Home/a.bin"], &mut watching(&[]));
    assert_eq!(end, Err(Failure::Disk(FsError::NoSpace)));
    let (_, end) = pack_things(&mut disk, "/Home/a.zip", &["/Home/a.bin"], &mut watching(&[Answer::KeepBoth]));
    assert_eq!(end, Err(Failure::Disk(FsError::NoSpace)));
    assert!(tree(&mut disk, "/") == before);
    assert!(tree(&mut disk, "/Home")["a.zip"] == archive);
}

/// Whenever somebody stops, only whole files are there, and the old archive.
#[test]
fn cancel_leaves_nothing_that_is_not_whole() {
    let mut disk = disk();
    let before = things(&mut disk);
    for kind in ["zip", "tar", "tgz"] {
        let archive = format!("/Home/a.{kind}");
        packed(&mut disk, &archive, &["/Home/things/photos"]);
        let whole = tree(&mut disk, "/Home");
        let mut left = 1;
        loop {
            let mut watch = watching(&[]);
            watch.left = left;
            let (done, end) = pack_things(&mut disk, &archive, &["/Home/things"], &mut watch);
            if end == Ok(()) {
                assert_eq!(done.files, 4);
                break;
            }
            assert_eq!(end, Err(Failure::Cancelled), "{left}");
            assert!(tree(&mut disk, "/Home") == whole, "{left}");
            left += 1;
        }
        assert!(left > 10, "{left}");

        let mut left = 1;
        let contents = read(&mut disk, &archive);
        let volume = info(&mut disk);
        loop {
            let mut watch = watching(&[]);
            watch.left = left;
            let unpacking =
                Unpacking { contents: &contents, chosen: None, from: "", into: "/docs/out", volume: &volume, zone: Zone::UTC };
            let (done, end) = unpack(&mut disk, &unpacking, &mut watch);
            let found = tree(&mut disk, "/docs/out");
            for (name, data) in &found {
                let wanted = name.strip_prefix("things/").unwrap_or(name);
                assert!(wanted.is_empty() || before.get(wanted) == Some(data) || before.get(&format!("photos/{wanted}")) == Some(data) || wanted == "photos/", "{name} {left}");
            }
            assert_eq!(found.keys().filter(|name| !name.ends_with('/')).count(), done.files, "{left}");
            duffos_explorer::ops::remove(&mut disk, "/docs/out", &mut || true).unwrap();
            if end == Ok(()) {
                break;
            }
            assert_eq!(end, Err(Failure::Cancelled), "{left}");
            left += 1;
        }
        assert!(left > 5, "{left}");
        // And while it is opened.
        let mut watch = watching(&[]);
        watch.left = 1;
        assert!(matches!(Contents::read(&mut disk, &archive, Zone::UTC, &mut watch), Err(Failure::Cancelled)));
    }
}

#[test]
fn some_of_it_can_be_unpacked_and_seen_from_a_folder() {
    for kind in ["zip", "tar", "tar.gz"] {
        let mut disk = disk();
        things(&mut disk);
        put(&mut disk, "/Home/things/photos 2/x", b"x");
        let archive = format!("/Home/a.{kind}");
        packed(&mut disk, &archive, &["/Home/things"]);
        let contents = read(&mut disk, &archive);
        let volume = info(&mut disk);
        let mut some = |folder: &str, names_in: &[&str], into: &str| {
            let (chosen, missing) = contents.chosen(folder, names_in);
            assert_eq!(missing, names_in.iter().copied().filter(|name| *name == "Things").collect::<Vec<_>>());
            let unpacking =
                Unpacking { contents: &contents, chosen: Some(&chosen), from: folder, into, volume: &volume, zone: Zone::UTC };
            let (done, end) = unpack(&mut disk, &unpacking, &mut watching(&[]));
            assert_eq!((end, &done.failed[..]), (Ok(()), &[][..]), "{kind}");
            tree(&mut disk, into).into_keys().collect::<Vec<_>>()
        };
        assert_eq!(some("things", &["photos", "empty.txt"], "/docs/1"), ["empty.txt", "photos/", "photos/2026/", "photos/2026/perch\u{e9} no.txt", "photos/sea.jpg"]);
        assert_eq!(some("things/photos/", &["2026"], "/docs/2"), ["2026/", "2026/perch\u{e9} no.txt"]);
        assert_eq!(some("", &["things/nothing in it", "Things"], "/docs/3"), ["things/", "things/nothing in it/"]);
        // A folder and something in it, and the folder that is shown.
        assert_eq!(some("things", &["photos/2026/", "./photos"], "/docs/4").len(), 4);
        assert_eq!(some("things/photos", &["."], "/docs/5").len(), 3);
        assert_eq!(some("", &["."], "/docs/6").len(), 10);
    }
}

#[test]
fn an_archive_is_unpacked_here_without_a_mess() {
    let mut disk = disk();
    let mut to = |name: &str, files: &[(&str, &[u8])]| {
        put(&mut disk, name, &zip_of(files));
        folder_for(&read(&mut disk, name), "/Home")
    };
    assert_eq!(to("/Home/one.zip", &[("photos/1", b""), ("Photos/2", b"")]), "/Home");
    assert_eq!(to("/Home/file.zip", &[("1.txt", b"")]), "/Home");
    assert_eq!(to("/Home/two.v1.zip", &[("1.txt", b""), ("photos/2", b"")]), "/Home/two.v1");
    assert_eq!(to("/Home/empty.zip", &[]), "/Home");
}

#[test]
fn an_archive_is_shown_folder_by_folder() {
    let mut disk = disk();
    let files: [(&str, &[u8]); 6] = [
        ("photos/sea/1.jpg", b"one"),
        ("./notes.txt", b"notes"),
        ("photos\\sea\\2.jpg", b"second"),
        ("../bad", b"bad"),
        ("notes.txt", b"the later notes"),
        ("photos", b"a file"),
    ];
    put(&mut disk, "/Home/a.zip", &zip_of(&files));
    let contents = read(&mut disk, "/Home/a.zip");
    // What is opened is what is shown.
    assert_eq!((contents.file_in("", "notes.txt"), contents.file_in("photos/sea", "2.jpg")), (Some(4), Some(2)));
    assert_eq!((contents.file_in("", "photos"), contents.file_in("photos", "sea")), (Some(5), None));
    let mut inside = Inside::new(&contents);
    let mut told = |path: &str| {
        let found = inside.list(path)?;
        Ok(found.iter().map(|thing| format!("{}{} {}", thing.name, if thing.is_dir { "/" } else { "" }, thing.size)).collect::<Vec<_>>())
    };
    assert_eq!(told("/").unwrap(), ["photos/ 0", "notes.txt 15", "photos 6"]);
    assert_eq!(told("/photos").unwrap(), ["sea/ 0"]);
    assert_eq!(told("/photos/sea").unwrap(), ["1.jpg 3", "2.jpg 6"]);
    assert_eq!(told("/bad"), Err(FsError::NotFound));
    assert_eq!(inside.packed("/photos/sea/1.jpg"), Some(5));
    assert_eq!((inside.packed("/photos"), inside.count()), (Some(8), 6));
    let found = inside.metadata("/photos/sea").unwrap();
    assert!(found.is_dir && found.modified.is_none());
    assert_eq!(inside.metadata("/photos/sea/1.jpg").unwrap().modified, Some(NOW));
}

/// Two windows can add to one archive at the same time.
#[test]
fn what_somebody_else_has_added_is_not_lost() {
    struct Meddling(Disk, bool);
    impl Files for Meddling {
        fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
            self.0.list(path)
        }
        fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
            self.0.metadata(path)
        }
        fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
            self.0.read_at(path, offset, buffer)
        }
        fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
            if self.1 {
                put(&mut self.0, "/Home/a.zip", &zip_of(&[("theirs.txt", b"theirs")]));
            }
            self.0.write(path, data, mode)
        }
        fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
            self.0.create_dir(path)
        }
        fn remove(&mut self, path: &str) -> Result<(), FsError> {
            self.0.remove(path)
        }
        fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
            self.0.rename(from, to)
        }
        fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
            self.0.replace(from, to)
        }
        fn sync(&mut self, path: &str) -> Result<(), FsError> {
            self.0.sync(path)
        }
    }
    let mut disk = Meddling(disk(), true);
    put(&mut disk.0, "/Home/ours.txt", b"ours");
    let things = [String::from("/Home/ours.txt")];
    for there_already in [false, true] {
        if there_already {
            put(&mut disk.0, "/Home/a.zip", &zip_of(&[("first.txt", b"first")]));
        }
        let (_, end) = pack(&mut disk, "/Home/a.zip", "", &things, Zone::UTC, &mut watching(&[]));
        let why = if there_already { Failure::Changed } else { Failure::Disk(FsError::AlreadyExists) };
        assert_eq!(end, Err(why));
        assert_eq!(names(&tree(&mut disk.0, "/Home")), ["a.zip", "ours.txt"]);
        assert_eq!(read(&mut disk.0, "/Home/a.zip").entries[0].name, "theirs.txt");
    }
    disk.1 = false;
    let (_, end) = pack(&mut disk, "/Home/a.zip", "", &things, Zone::UTC, &mut watching(&[]));
    assert_eq!((end, read(&mut disk.0, "/Home/a.zip").entries.len()), (Ok(()), 2));
}

/// What only Unix knows of a tar stays when something is added to it.
#[test]
fn the_links_in_a_tar_stay() {
    let sample = include_bytes!("../../tests/samples/gnu.tar");
    let mut disk = disk();
    put(&mut disk, "/Home/gnu.tar", sample);
    put(&mut disk, "/Home/more.txt", b"more");
    let before = read(&mut disk, "/Home/gnu.tar");
    packed(&mut disk, "/Home/gnu.tar", &["/Home/more.txt"]);
    let after = read(&mut disk, "/Home/gnu.tar");
    assert_eq!(after.left_out, before.left_out);
    assert_eq!(after.entries.len(), before.entries.len() + 1);
    assert_eq!(after.entries[..before.entries.len()], before.entries[..]);
    let bytes = &tree(&mut disk, "/Home")["gnu.tar"];
    assert!(bytes[..before.end as usize] == sample[..before.end as usize]);
}

#[test]
fn a_tar_whose_packing_is_damaged_is_not_unpacked() {
    let mut disk = disk();
    let mut tar = Vec::new();
    let mut out = |piece: &[u8]| {
        tar.extend_from_slice(piece);
        Ok(())
    };
    let mut writer = tar::Writer::new(&mut out, Zone::UTC);
    writer.add_file("a.txt", None, 5, &mut crate::testing::from(b"hello")).unwrap();
    writer.finish().unwrap();
    let mut packed = Vec::new();
    let mut out = |piece: &[u8]| {
        packed.extend_from_slice(piece);
        Ok(())
    };
    let mut packer = gzip::Writer::new(&mut out, None, None, Zone::UTC).unwrap();
    packer.write(&tar).unwrap();
    packer.finish().unwrap();
    let crc = packed.len() - 8;
    packed[crc] ^= 1;
    put(&mut disk, "/Home/a.tgz", &packed);
    let error = Contents::read(&mut disk, "/Home/a.tgz", Zone::UTC, &mut watching(&[])).unwrap_err();
    assert_eq!(error, Failure::Archive(ArchiveError::Checksum));
}

#[test]
fn what_cannot_be_opened_is_said() {
    let mut disk = disk();
    put(&mut disk, "/Home/a.txt", b"text");
    put(&mut disk, "/Home/a.zip", b"text");
    put(&mut disk, "/Home/a.tgz", b"text");
    for (path, words) in [
        ("/Home/a.txt", "its name has to end with .zip, .tar, .tar.gz, .tgz or .gz"),
        ("/Home/a.zip", "it is not an archive"),
        ("/Home/a.tgz", "it is not an archive"),
        ("/Home/b.zip", "no such file or folder"),
    ] {
        let error = Contents::read(&mut disk, path, Zone::UTC, &mut watching(&[])).unwrap_err();
        assert_eq!(error.to_string(), words, "{path}");
    }
    // Nothing is added to what is no archive, and what is not there is said.
    let (_, end) = pack_things(&mut disk, "/Home/a.zip", &["/Home/a.txt"], &mut watching(&[]));
    assert_eq!(end, Err(Failure::Archive(ArchiveError::NotAnArchive)));
    let (done, end) = pack_things(&mut disk, "/Home/new.zip", &["/Home/a.txt", "/Home/nothing"], &mut watching(&[]));
    assert_eq!((end, done.files), (Ok(()), 1));
    assert_eq!(done.told(5), ["/Home/nothing: no such file or folder"]);
    let (_, end) = pack_things(&mut disk, "/Home/none.zip", &["/Home/nothing"], &mut watching(&[]));
    assert_eq!(end, Ok(()));
    assert!(!tree(&mut disk, "/Home").contains_key("none.zip"));
}

/// The entries of a tar say where they are in it, whatever stands in front of
/// them.
#[test]
fn the_places_in_a_tar_are_right() {
    for sample in [&include_bytes!("../../tests/samples/gnu.tar")[..], include_bytes!("../../tests/samples/python.tar"), include_bytes!("../../tests/samples/ustar.tar")] {
        let mut bytes = sample;
        let mut source = tar::Plain::new(&mut bytes);
        let mut reader = tar::Reader::new(&mut source, Zone::UTC);
        let mut entries: Vec<Entry> = Vec::new();
        while let Some(entry) = reader.next_entry().unwrap() {
            entries.push(entry);
        }
        let end = reader.place() as usize;
        assert!(sample[end..].iter().all(|&byte| byte == 0) && end.is_multiple_of(512));
        for entry in &entries {
            // Each is a tar of its own without the others.
            let mut alone = &sample[entry.from as usize..entry.to as usize];
            let mut source = tar::Plain::new(&mut alone);
            let found = tar::Reader::new(&mut source, Zone::UTC).next_entry().unwrap().unwrap();
            assert_eq!((&found.name, found.size, found.modified), (&entry.name, entry.size, entry.modified));
        }
    }
}

/// A volume that fails when it is told to: the function gets what is asked for
/// and the path.
struct Failing<F>(Disk, F);

impl<F: FnMut(&str, &str) -> Option<FsError>> Failing<F> {
    fn ask<R>(&mut self, what: &str, path: &str, act: impl FnOnce(&mut Disk) -> Result<R, FsError>) -> Result<R, FsError> {
        match self.1(what, path) {
            Some(error) => Err(error),
            None => act(&mut self.0),
        }
    }
}

impl<F: FnMut(&str, &str) -> Option<FsError>> Files for Failing<F> {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.ask("list", path, |disk| disk.list(path))
    }
    /// With an error for "a part" the last thing in the folder is not seen.
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        let mut listing = Files::list(self, path).map(Listing::whole)?;
        listing.missing = self.1("a part", path);
        if listing.missing.is_some() {
            listing.entries.pop();
        }
        Ok(listing)
    }
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.ask("metadata", path, |disk| disk.metadata(path))
    }
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.ask("read", path, |disk| disk.read_at(path, offset, buffer))
    }
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.ask("write", path, |disk| disk.write(path, data, mode))
    }
    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.ask("create", path, |disk| disk.create_dir(path))
    }
    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.ask("remove", path, |disk| disk.remove(path))
    }
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.ask("rename", from, |disk| disk.rename(from, to))
    }
    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.ask("replace", from, |disk| disk.replace(from, to))
    }
    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        self.ask("sync", path, |disk| disk.sync(path))
    }
}

/// Beside a name that is as long as a name can be, there is no room for a
/// number: what is written beside it for a while, and what is kept beside it,
/// is called by a part of it then.
#[test]
fn the_longest_names_are_replaced_and_kept_like_others() {
    for name in ["n".repeat(251) + ".txt", "\u{e8}".repeat(255), "n".to_string() + &"\u{1F600}".repeat(125) + ".bin"] {
        let mut disk = disk();
        put(&mut disk, &format!("/Home/{name}"), b"new");
        packed(&mut disk, "/Home/a.zip", &[&format!("/Home/{name}")]);
        put(&mut disk, &format!("/docs/{name}"), b"old");
        let (done, end) = unpack_all(&mut disk, "/Home/a.zip", "/docs", &mut watching(&[Answer::KeepBoth]));
        assert_eq!((done.files, done.told(9), end), (1, vec![], Ok(())), "{name}");
        let found = tree(&mut disk, "/docs");
        assert_eq!((found.len(), &found[&name][..]), (2, &b"old"[..]));
        let (done, end) = unpack_all(&mut disk, "/Home/a.zip", "/docs", &mut watching(&[Answer::Replace]));
        assert_eq!((done.files, done.told(9), end), (1, vec![], Ok(())), "{name}");
        let found = tree(&mut disk, "/docs");
        assert_eq!((found.len(), &found[&name][..]), (2, &b"new"[..]));
    }
    let mut disk = disk();
    let archive = format!("/Home/{}.zip", "a".repeat(251));
    put(&mut disk, "/docs/one.txt", b"one");
    put(&mut disk, "/docs/two.txt", b"two");
    packed(&mut disk, &archive, &["/docs/one.txt"]);
    packed(&mut disk, &archive, &["/docs/two.txt"]);
    assert_eq!(read(&mut disk, &archive).entries.len(), 2);
    assert_eq!(tree(&mut disk, "/Home").len(), 1);
}

/// A disk that is gone answers every question with an error. That is no name
/// that is taken: whoever looks for a free one would look for ever.
#[test]
fn nobody_looks_for_a_name_on_a_disk_that_is_gone() {
    let gone = FsError::Disk(duffos_fs::block::BlockError::Removed);
    let mut asked = 0;
    let mut disk = Failing(disk(), |what: &str, path: &str| {
        asked += 1;
        assert!(asked < 1000, "{what} {path}");
        (what == "metadata" && (path.contains(".part") || path.contains(" 2"))).then_some(gone)
    });
    put(&mut disk.0, "/Home/a.txt", b"a");
    put(&mut disk.0, "/Home/a.zip", &zip_of(&[("a.txt", b"new"), ("b.txt", b"new")]));
    let (_, end) = pack(&mut disk, "/Home/b.zip", "", &[String::from("/Home/a.txt")], Zone::UTC, &mut watching(&[]));
    assert_eq!(end, Err(Failure::Disk(gone)));
    let contents = read(&mut disk.0, "/Home/a.zip");
    let volume = info(&mut disk.0);
    for answer in [Answer::Replace, Answer::KeepBoth] {
        let unpacking = Unpacking { contents: &contents, chosen: None, from: "", into: "/Home", volume: &volume, zone: Zone::UTC };
        let (done, end) = unpack(&mut disk, &unpacking, &mut watching(&[answer]));
        assert_eq!((done.files, end), (0, Err(Failure::Disk(gone))));
    }
}

/// Whether a name leads into a folder of the system is for the volume to say. If
/// it cannot, nothing is written.
#[test]
fn a_volume_that_does_not_answer_lets_nothing_through() {
    let broken = FsError::Disk(duffos_fs::block::BlockError::DeviceError);
    let mut disk = Failing(disk(), |what: &str, path: &str| (what == "metadata" && path == "/SYSTEM~1").then_some(broken));
    put(&mut disk.0, "/Home/a.txt", b"a");
    let things = [String::from("/Home/a.txt")];
    let (_, end) = pack(&mut disk, "/SYSTEM~1/a.zip", "", &things, Zone::UTC, &mut watching(&[]));
    assert_eq!(end, Err(Failure::Disk(broken)));
}

/// Somebody who packs what is left on a damaged disk hears what is not in the archive.
#[test]
fn a_folder_that_is_not_whole_is_packed_and_named() {
    let worn = FsError::Disk(duffos_fs::block::BlockError::DeviceError);
    let mut disk = Failing(disk(), |what: &str, path: &str| {
        (what == "a part" && path == "/Home/trip" || what == "read" && path == "/Home/trip/b.txt").then_some(worn)
    });
    for name in ["a.txt", "b.txt", "z.txt"] {
        put(&mut disk.0, &format!("/Home/trip/{name}"), b"x");
    }
    let things = [String::from("/Home/trip")];
    let (done, end) = pack(&mut disk, "/Home/a.zip", "", &things, Zone::UTC, &mut watching(&[]));
    assert_eq!((end, done.files), (Ok(()), 1));
    let why = "disk error (device reported an error)";
    assert_eq!(done.told(9), [format!("/Home/trip: {why}"), format!("/Home/trip/b.txt: {why}")]);
}

/// What was not read is not taken for a piece of zeros the next time.
#[test]
fn a_piece_that_could_not_be_read_is_read_again() {
    let mut fails = 1;
    let refused = FsError::NotAllowed("not now");
    let mut disk = Failing(disk(), |what: &str, _: &str| {
        let now = what == "read" && fails > 0;
        fails -= usize::from(now);
        now.then_some(refused)
    });
    put(&mut disk.0, "/Home/a.txt", b"some words");
    let mut watch = watching(&[]);
    let work = Work::new(&mut disk, &mut watch);
    let mut file = File::open(&work, "/Home/a.txt", false).unwrap();
    let mut words = [0; 10];
    assert_eq!(file.read_at(0, &mut words), Err(Stop));
    assert_eq!((file.read_at(0, &mut words), &words), (Ok(10), b"some words"));
}

#[test]
fn a_gzip_is_made_of_the_one_file_that_is_there() {
    let mut disk = disk();
    put(&mut disk, "/Home/a.txt", b"some words");
    let (done, end) = pack_things(&mut disk, "/Home/a.txt.gz", &["/Home/nothing", "/Home/a.txt"], &mut watching(&[]));
    assert_eq!((end, done.files, done.told(9)), (Ok(()), 1, vec!["/Home/nothing: no such file or folder".to_string()]));
    assert_eq!(read(&mut disk, "/Home/a.txt.gz").entries[0].size, 10);
}

/// The archive is not made then, whatever was read for it.
#[test]
fn nothing_was_packed_if_it_ends_with_an_error() {
    let mut disk = disk();
    things(&mut disk);
    let mut watch = watching(&[]);
    watch.left = 14;
    let (done, end) = pack_things(&mut disk, "/Home/a.zip", &["/Home/things"], &mut watch);
    assert_eq!((end, done.files, done.folders, done.bytes), (Err(Failure::Cancelled), 0, 0, 0));
}

/// Of a folder of the archive, only what is in it is unpacked, and only that is
/// missing.
#[test]
fn bad_names_elsewhere_are_not_missing_from_a_folder() {
    let mut disk = disk();
    put(&mut disk, "/Home/a.zip", &zip_of(&[("../out.txt", b"1"), ("in/good.txt", b"2")]));
    let contents = read(&mut disk, "/Home/a.zip");
    let volume = info(&mut disk);
    let unpacking = Unpacking { contents: &contents, chosen: None, from: "in", into: "/docs", volume: &volume, zone: Zone::UTC };
    let (done, end) = unpack(&mut disk, &unpacking, &mut watching(&[]));
    assert_eq!((end, done.files, done.told(9)), (Ok(()), 1, vec![]));
}

/// Of a large archive everything can be chosen, name by name. Looking for each
/// of them in all of it would take minutes.
#[test]
fn a_hundred_thousand_names_are_looked_for_in_one_go() {
    let mut disk = disk();
    put(&mut disk, "/Home/a.zip", &zip_of(&[("one.jpg", b"one")]));
    let mut contents = read(&mut disk, "/Home/a.zip");
    let one = contents.entries[0].clone();
    let names: Vec<String> = (0..100_000).map(|number| format!("{number}.jpg")).collect();
    contents.entries = names.iter().map(|name| Entry { name: format!("photos/{name}"), ..one.clone() }).collect();
    contents.ways = contents.entries.iter().map(|entry| Some(entry.name.clone())).collect();
    let all: Vec<&str> = names.iter().map(String::as_str).chain(["nothing.jpg"]).collect();
    let begun = std::time::Instant::now();
    let (chosen, missing) = contents.chosen("photos", &all);
    assert_eq!((chosen.len(), missing), (100_000, vec!["nothing.jpg"]));
    assert!(begun.elapsed().as_secs() < 10, "{:?}", begun.elapsed());
}

/// What somebody has done to the copies, or beside them, is named before it goes with the window.
#[test]
fn what_was_changed_beside_the_archive_is_not_lost_without_a_word() {
    let own = |changed: &[&str], added: &[&str]| Own {
        changed: changed.iter().map(|name| name.to_string()).collect(),
        added: added.iter().map(|name| name.to_string()).collect(),
    };
    let mut disk = disk();
    let mut copies = Copies::new("/tmp/opened/7".into());
    // Nothing was opened, so the folder is of nobody yet.
    assert!(copies.is_empty() && copies.own(&mut disk).is_empty());
    for name in ["letter.txt", "list.txt"] {
        assert_eq!(copies.folder_for(&mut disk, "photos", name).unwrap(), "/tmp/opened/7/photos");
        put(&mut disk, &format!("/tmp/opened/7/photos/{name}"), b"Dear Bruno");
        copies.note(&mut disk, &format!("/tmp/opened/7/photos/{name}"));
    }
    assert!(!copies.is_empty() && copies.own(&mut disk).is_empty());
    // One that is as it was made is made again in its place.
    assert_eq!(copies.folder_for(&mut disk, "photos", "letter.txt").unwrap(), "/tmp/opened/7/photos");

    // Changed, also under a name with other letters, and one that was saved beside it.
    put(&mut disk, "/tmp/opened/7/photos/LETTER.TXT", b"Dear Bruno, dear Eve");
    assert_eq!(copies.own(&mut disk), own(&["letter.txt"], &[]));
    put(&mut disk, "/tmp/opened/7/photos/to Eve.txt", b"Dear Eve");
    assert_eq!(copies.own(&mut disk), own(&["letter.txt"], &["to Eve.txt"]));
    // Neither is written over by another one with its name.
    for (name, folder) in [("letter.txt", "photos 2"), ("to eve.txt", "photos 2"), ("list.txt", "photos")] {
        assert_eq!(copies.folder_for(&mut disk, "photos", name).unwrap(), format!("/tmp/opened/7/{folder}"), "{name}");
    }
    put(&mut disk, "/tmp/opened/7/photos 2/letter.txt", b"Dear Bruno");
    copies.note(&mut disk, "/tmp/opened/7/photos 2/letter.txt");
    assert_eq!(copies.own(&mut disk), own(&["letter.txt"], &["to Eve.txt"]));
    assert_eq!(copies.folder_for(&mut disk, "photos", "letter.txt").unwrap(), "/tmp/opened/7/photos 2");

    // Whatever was put in a folder beside them counts, and what is gone does not.
    put(&mut disk, "/tmp/opened/7/more/notes.txt", b"");
    for name in ["letter.txt", "to Eve.txt"] {
        disk.remove(&format!("/tmp/opened/7/photos/{name}")).unwrap();
    }
    assert_eq!(copies.own(&mut disk), own(&[], &["notes.txt"]));
    // One that did not come to its end left nothing, and what is there later is somebody's.
    copies.note(&mut disk, "/tmp/opened/7/photos/film.avi");
    assert_eq!(copies.own(&mut disk), own(&[], &["notes.txt"]));
    put(&mut disk, "/tmp/opened/7/photos/film.avi", b"a film");
    assert_eq!(copies.own(&mut disk), own(&["film.avi"], &["notes.txt"]));
    assert_eq!(copies.folder_for(&mut disk, "photos", "film.avi").unwrap(), "/tmp/opened/7/photos 2");

    // Whoever follows the folder hears of each one that something can come into.
    let mut folders = Vec::new();
    copies.own_and_follow(&mut disk, &mut |folder| folders.push(folder.to_string()));
    folders.sort();
    assert_eq!(folders, ["/tmp/opened/7", "/tmp/opened/7/more", "/tmp/opened/7/photos", "/tmp/opened/7/photos 2"]);
}

/// A copy that was opened has the name that can be typed. Opened once more it takes the place of
/// the first one, although the archive has another name for it, and nothing lies beside it.
#[test]
fn a_file_from_a_mac_can_be_opened_again() {
    /// As the window of an archive does it.
    struct Opening;
    impl Watch for Opening {
        fn go_on(&mut self, _: Progress<'_>) -> bool {
            true
        }

        fn taken(&mut self, _: Taken<'_>) -> Answer {
            Answer::Replace
        }

        fn looks_the_same(&mut self, _: Taken<'_>) -> Answer {
            Answer::Replace
        }
    }

    const APART: &str = "Perche\u{301}.txt";
    const TOGETHER: &str = "Perch\u{e9}.txt";
    let mut disk = disk();
    let mut copies = Copies::new("/tmp/opened/7".into());
    let open = |disk: &mut Disk, copies: &mut Copies, data: &[u8]| {
        put(disk, "/Home/mac.zip", &zip_of(&[(APART, data)]));
        let contents = read(disk, "/Home/mac.zip");
        let into = copies.folder_for(disk, "mac", APART).unwrap();
        let volume = info(disk);
        let unpacking = Unpacking { contents: &contents, chosen: Some(&[0]), from: "", into: &into, volume: &volume, zone: Zone::UTC };
        let (done, end) = unpack(disk, &unpacking, &mut Opening);
        assert_eq!((end, done.files, done.failed), (Ok(()), 1, Vec::new()));
        copies.note(disk, &path::join(&into, TOGETHER));
        into
    };
    for data in [&b"first"[..], b"first", b"the archive is another one by now"] {
        assert_eq!(open(&mut disk, &mut copies, data), "/tmp/opened/7/mac");
        let found = tree(&mut disk, "/tmp/opened/7/mac");
        assert_eq!((names(&found), &found[TOGETHER][..]), (vec![TOGETHER], data));
        assert!(copies.own(&mut disk).is_empty());
    }
    // What somebody has saved beside it stays, by whichever of the two names.
    put(&mut disk, &format!("/tmp/opened/7/mac/{APART}"), b"mine");
    assert_eq!(open(&mut disk, &mut copies, b"first"), "/tmp/opened/7/mac 2");
    assert_eq!(tree(&mut disk, "/tmp/opened/7/mac")[APART], b"mine");
}
