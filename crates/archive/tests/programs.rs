//! The programs of this computer read what is written here, and what they write
//! is read here. A program that is not here is passed over, with a word about
//! it. Other systems have other programs with the same names, so all of this is
//! for Linux; the archives in samples/ are read everywhere.

#![cfg(target_os = "linux")]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use duffos_archive::names::Names;
use duffos_archive::tar::{self, Plain, Source};
use duffos_archive::{ArchiveError, Bytes, Stop, Writer, extract, gzip, list};
use duffos_fs::Timestamp;
use duffos_net::time::Zone;

const WHEN: Timestamp = Timestamp { year: 2026, month: 12, day: 6, hour: 12, minute: 50, second: 10 };

/// A folder of its own for each test, gone at its end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let name = format!("duffos-archive-{}-{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs a program in a folder. `None` if it is not on this computer.
fn run(folder: &Path, program: &str, arguments: &[&str]) -> Option<(bool, String)> {
    let result = Command::new(program)
        .args(arguments)
        .current_dir(folder)
        .envs([("TZ", "UTC"), ("LC_ALL", "C.UTF-8")])
        .output();
    match result {
        Ok(output) => {
            let said = [output.stdout, output.stderr].map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).concat();
            Some((output.status.success(), said))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!("{program} is not here");
            None
        }
        Err(error) => panic!("{program}: {error}"),
    }
}

/// The same for one that has to do it. Whether it is here.
fn must(folder: &Path, program: &str, arguments: &[&str]) -> bool {
    match run(folder, program, arguments) {
        Some((true, _)) => true,
        Some((false, said)) => panic!("{program} {arguments:?}: {said}"),
        None => false,
    }
}

struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % limit as u64) as usize
    }
}

/// Files with their names, and folders. In the order of their names, folders in
/// front of what is in them.
type Tree = Vec<(String, Option<Vec<u8>>)>;

/// A tree of files that are different every time in the same way.
fn tree(numbers: &mut Numbers) -> Tree {
    const LETTERS: [&str; 8] = ["a", "B", "caff\u{e8}", "with blank", "\u{65e5}\u{672c}", "~x", "x.tar.gz", "-dash"];
    let mut tree = Tree::new();
    let mut folders = vec![String::new()];
    for number in 0..3 + numbers.below(20) {
        let inside = folders[numbers.below(folders.len())].clone();
        let name = format!("{inside}{}{number}{}", LETTERS[numbers.below(LETTERS.len())], "y".repeat(numbers.below(40)));
        if numbers.below(4) == 0 {
            folders.push(format!("{name}/"));
            tree.push((name, None));
            continue;
        }
        let length = [0, 5, 512, 40_000, 200_000][numbers.below(5)] + numbers.below(3);
        let kinds = 1 + numbers.below(256);
        tree.push((name, Some((0..length).map(|_| numbers.below(kinds) as u8).collect())));
    }
    tree
}

fn put_on_disk(folder: &Path, tree: &Tree) {
    for (name, data) in tree {
        match data {
            Some(data) => fs::write(folder.join(name), data).unwrap(),
            None => fs::create_dir_all(folder.join(name)).unwrap(),
        }
    }
}

fn assert_on_disk(who: &str, folder: &Path, tree: &Tree) {
    for (name, data) in tree {
        let path = folder.join(name);
        match data {
            Some(data) => assert!(fs::read(&path).ok().as_ref() == Some(data), "{who}: {name}"),
            None => assert!(path.is_dir(), "{who}: {name}"),
        }
    }
    let count: usize = count(folder);
    assert_eq!(count, tree.len(), "{who}");
}

fn count(folder: &Path) -> usize {
    let things = fs::read_dir(folder).unwrap().map(|thing| thing.unwrap().path());
    things.map(|path| 1 + if path.is_dir() { count(&path) } else { 0 }).sum()
}

/// Hands out bytes that are in memory.
fn from(mut data: &[u8]) -> impl FnMut(&mut [u8]) -> Result<usize, Stop> {
    move |buffer| data.read(buffer).map_err(|_| Stop)
}

fn zip(tree: &Tree) -> Vec<u8> {
    let mut archive = Vec::new();
    let mut out = |piece: &[u8]| archive.write_all(piece).map_err(|_| Stop);
    let mut writer = Writer::new(&mut out);
    for (name, data) in tree {
        match data {
            Some(data) => writer.add_file(name, Some(WHEN), data.len() as u64, &mut from(data)).unwrap(),
            None => writer.add_folder(name, Some(WHEN)).unwrap(),
        }
    }
    writer.finish().unwrap();
    archive
}

fn tar(tree: &Tree, out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>) {
    let mut writer = tar::Writer::new(out, Zone::UTC);
    for (name, data) in tree {
        match data {
            Some(data) => writer.add_file(name, Some(WHEN), data.len() as u64, &mut from(data)).unwrap(),
            None => writer.add_folder(name, Some(WHEN)).unwrap(),
        }
    }
    writer.finish().unwrap();
}

fn unzip(mut archive: &[u8]) -> Tree {
    let entries = list(&mut archive).unwrap();
    let unpack = |entry| {
        let mut data = Vec::new();
        extract(&mut { archive }, entry, &mut |piece| data.write_all(piece).map_err(|_| Stop)).unwrap();
        data
    };
    let mut tree: Tree = entries.iter().map(|entry| (entry.name.clone(), (!entry.is_dir).then(|| unpack(entry)))).collect();
    tree.sort();
    tree
}

fn untar(source: impl Source) -> Tree {
    let mut reader = tar::Reader::new(source, Zone::UTC);
    let mut tree = Tree::new();
    while let Some(entry) = reader.next_entry().unwrap() {
        let mut data = Vec::new();
        reader.extract(&mut |piece| data.write_all(piece).map_err(|_| Stop)).unwrap();
        tree.push((entry.name, (!entry.is_dir).then_some(data)));
    }
    tree.sort();
    tree
}

const UNPACK: &str = "import sys, zipfile, tarfile
name, to = sys.argv[1:]
if name.endswith('.zip'):
    archive = zipfile.ZipFile(name)
    assert archive.testzip() is None
    assert all(info.date_time == (2026, 12, 6, 12, 50, 10) for info in archive.infolist())
    archive.extractall(to)
else:
    archive = tarfile.open(name)
    assert all(info.mtime == 1796561410 for info in archive.getmembers())
    archive.extractall(to, filter='data')
";

const PACK: &str = "import os, sys, zipfile, tarfile
name, how = sys.argv[1:]
def things():
    for folder, folders, files in os.walk('tree'):
        for thing in folders + files:
            path = os.path.join(folder, thing)
            yield path, os.path.relpath(path, 'tree')
if how == 'zip':
    with zipfile.ZipFile(name, 'w', zipfile.ZIP_DEFLATED) as archive:
        for path, inside in things():
            archive.write(path, inside)
else:
    with tarfile.open(name, 'w:gz', format={'pax': tarfile.PAX_FORMAT, 'gnu': tarfile.GNU_FORMAT}[how]) as archive:
        for path, inside in things():
            archive.add(path, inside, recursive=False)
";

/// How many trees go each way.
const ROUNDS: u64 = 12;

#[test]
fn other_programs_unpack_what_is_packed_here() {
    let mut used = 0;
    for round in 0..ROUNDS {
        let tree = tree(&mut Numbers(round));
        let folder = Folder::new();
        fs::write(folder.at("a.zip"), zip(&tree)).unwrap();
        let mut bytes = Vec::new();
        tar(&tree, &mut |piece| bytes.write_all(piece).map_err(|_| Stop));
        fs::write(folder.at("a.tar"), &bytes).unwrap();
        let mut packed = Vec::new();
        let mut out = |piece: &[u8]| packed.write_all(piece).map_err(|_| Stop);
        let mut writer = gzip::Writer::new(&mut out, Some("a.tar"), Some(WHEN), Zone::UTC).unwrap();
        tar(&tree, &mut |piece| writer.write(piece).map_err(|_| Stop));
        writer.finish().unwrap();
        fs::write(folder.at("b.tar.gz"), &packed).unwrap();

        for (who, program, arguments) in [
            ("unzip", "unzip", &["-q", "a.zip", "-d", "to"][..]),
            ("python zip", "python3", &["-c", UNPACK, "a.zip", "to"]),
            ("python tar", "python3", &["-c", UNPACK, "a.tar", "to"]),
            ("python tar.gz", "python3", &["-c", UNPACK, "b.tar.gz", "to"]),
            ("tar", "tar", &["-x", "-f", "a.tar", "-C", "to"]),
            ("tar.gz", "tar", &["-x", "-z", "-f", "b.tar.gz", "-C", "to"]),
        ] {
            fs::create_dir(folder.at("to")).unwrap();
            if must(&folder.0, program, arguments) {
                assert_on_disk(who, &folder.at("to"), &tree);
                used += 1;
            }
            fs::remove_dir_all(folder.at("to")).unwrap();
        }
        // They complain about more than they need for unpacking.
        if let Some((good, said)) = run(&folder.0, "unzip", &["-t", "a.zip"]) {
            assert!(good && said.contains("No errors detected") && !said.contains("warning"), "{said}");
        }
        // By the name that is in it.
        fs::remove_file(folder.at("a.tar")).unwrap();
        if must(&folder.0, "gzip", &["-t", "b.tar.gz"]) && must(&folder.0, "gzip", &["-d", "-N", "b.tar.gz"]) {
            assert!(fs::read(folder.at("a.tar")).unwrap() == bytes);
        }
    }
    println!("{used} archives unpacked by others");
}

#[test]
fn java_unpacks_what_is_packed_here() {
    // It takes most of a second to begin, so only once.
    let tree = tree(&mut Numbers(99));
    let folder = Folder::new();
    fs::write(folder.at("a.zip"), zip(&tree)).unwrap();
    fs::create_dir(folder.at("to")).unwrap();
    if must(&folder.at("to"), "jar", &["-x", "-f", "../a.zip"]) {
        assert_on_disk("jar", &folder.at("to"), &tree);
    }
}

#[test]
fn what_other_programs_pack_is_unpacked_here() {
    let mut used = 0;
    for round in 0..ROUNDS {
        let mut tree = tree(&mut Numbers(1000 + round));
        tree.sort();
        let folder = Folder::new();
        fs::create_dir(folder.at("tree")).unwrap();
        put_on_disk(&folder.at("tree"), &tree);
        let inside = folder.at("tree");
        for (who, place, program, arguments) in [
            ("a.zip", &inside, "zip", &["-q", "-r", "../a.zip", "."][..]),
            ("b.zip", &folder.0, "python3", &["-c", PACK, "b.zip", "zip"]),
            ("c.tar", &inside, "tar", &["-c", "-f", "../c.tar", "."]),
            ("d.tar", &inside, "tar", &["-c", "--format=pax", "-f", "../d.tar", "."]),
            ("e.tar.gz", &inside, "tar", &["-c", "-z", "-f", "../e.tar.gz", "."]),
            ("f.tar.gz", &folder.0, "python3", &["-c", PACK, "f.tar.gz", "pax"]),
            ("g.tar.gz", &folder.0, "python3", &["-c", PACK, "g.tar.gz", "gnu"]),
        ] {
            if !must(place, program, arguments) {
                continue;
            }
            used += 1;
            let archive = fs::read(folder.at(who)).unwrap();
            let mut bytes = &archive[..];
            let mut found = if who.ends_with(".zip") {
                unzip(&archive)
            } else if who.ends_with(".tar") {
                untar(Plain::new(&mut bytes))
            } else {
                untar(gzip::Reader::open(&mut bytes, 1 << 30).unwrap())
            };
            // `tar` in the folder itself puts `./` in front.
            for (name, _) in &mut found {
                *name = name.trim_start_matches("./").into();
            }
            found.sort();
            assert!(found == tree, "{who}, round {round}");
            let mut names = Names::new();
            for (name, data) in &found {
                assert_eq!(names.add(name, data.is_none()).unwrap(), *name);
            }
        }
    }
    println!("{used} archives of others unpacked");
}

/// Something is added to an archive from Linux: a program in it can still be run
/// there, and a link is a link.
#[cfg(unix)]
#[test]
fn what_is_taken_over_is_the_same_for_others() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = Folder::new();
    fs::create_dir(folder.at("tree")).unwrap();
    fs::write(folder.at("tree/run.sh"), "echo here\n").unwrap();
    fs::set_permissions(folder.at("tree/run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir(folder.at("tree/mine")).unwrap();
    fs::set_permissions(folder.at("tree/mine"), fs::Permissions::from_mode(0o700)).unwrap();
    symlink("run.sh", folder.at("tree/link")).unwrap();
    if !must(&folder.at("tree"), "zip", &["-q", "-r", "-y", "../a.zip", "."]) {
        return;
    }
    let old = fs::read(folder.at("a.zip")).unwrap();
    let mut new = Vec::new();
    let mut out = |piece: &[u8]| new.write_all(piece).map_err(|_| Stop);
    let mut writer = Writer::new(&mut out);
    for entry in list(&mut &old[..]).unwrap() {
        writer.add_packed(&mut &old[..], &entry).unwrap();
    }
    writer.add_file("added", Some(WHEN), 3, &mut from(b"new")).unwrap();
    writer.finish().unwrap();
    fs::write(folder.at("b.zip"), new).unwrap();
    if must(&folder.0, "unzip", &["-q", "b.zip", "-d", "to"]) {
        let mode = |name: &str| fs::metadata(folder.at(name)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("to/run.sh"), mode("to/mine")), (0o755, 0o700));
        assert_eq!(fs::read_link(folder.at("to/link")).unwrap(), Path::new("run.sh"));
        assert_eq!(fs::read(folder.at("to/added")).unwrap(), b"new");
    }
}

/// A file on the disk.
struct OnDisk(File);

impl Bytes for OnDisk {
    fn size(&self) -> u64 {
        self.0.metadata().unwrap().len()
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        use std::io::{Seek, SeekFrom};
        self.0.seek(SeekFrom::Start(at)).map_err(|_| Stop)?;
        self.0.read(buffer).map_err(|_| Stop)
    }
}

/// A file of more than 4 GiB, there and back. Takes some minutes:
/// `cargo test -p duffos-archive --test programs -- --ignored`
#[test]
#[ignore = "packs and unpacks nine gigabytes"]
fn a_file_longer_than_32_bits_say() {
    const LENGTH: u64 = (4 << 30) + 12_345;
    // A pattern that is different in every piece, and packs well.
    let fill = |at: u64, buffer: &mut [u8]| {
        for (index, byte) in buffer.iter_mut().enumerate() {
            let place = at + index as u64;
            *byte = if place.is_multiple_of(4096) { (place >> 12) as u8 } else { 7 };
        }
    };
    let read = |length: u64| {
        let mut at = 0;
        move |buffer: &mut [u8]| {
            let count = (length - at).min(buffer.len() as u64) as usize;
            fill(at, &mut buffer[..count]);
            at += count as u64;
            Ok(count)
        }
    };
    let folder = Folder::new();
    let mut file = File::create(folder.at("a.zip")).unwrap();
    let mut out = |piece: &[u8]| file.write_all(piece).map_err(|_| Stop);
    let mut writer = Writer::new(&mut out);
    writer.add_file("long", Some(WHEN), LENGTH, &mut read(LENGTH)).unwrap();
    // One that has grown past the limit since somebody asked how long it is.
    assert_eq!(writer.add_file("grown", Some(WHEN), 5, &mut read(LENGTH)), Err(ArchiveError::TooLarge));
    writer.add_file("last", Some(WHEN), 4, &mut from(b"last")).unwrap();
    writer.finish().unwrap();

    let mut archive = OnDisk(File::open(folder.at("a.zip")).unwrap());
    let entries = list(&mut archive).unwrap();
    assert_eq!(entries.iter().map(|entry| (entry.name.as_str(), entry.size)).collect::<Vec<_>>(), [("long", LENGTH), ("last", 4)]);
    let (mut at, mut expected) = (0, Vec::new());
    let result = extract(&mut archive, &entries[0], &mut |piece| {
        expected.resize(piece.len(), 0);
        fill(at, &mut expected);
        at += piece.len() as u64;
        if piece == expected { Ok(()) } else { Err(Stop) }
    });
    assert_eq!((result, at), (Ok(()), LENGTH));
    if let Some((good, said)) = run(&folder.0, "unzip", &["-t", "a.zip"]) {
        assert!(good && said.contains("No errors detected"), "{said}");
    }
    let sizes = format!(
        "import zipfile
a = zipfile.ZipFile('a.zip')
assert a.testzip() is None and [i.file_size for i in a.infolist()] == [{LENGTH}, 4]"
    );
    must(&folder.0, "python3", &["-c", &sizes]);
}
