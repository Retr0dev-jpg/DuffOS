//! Archives unpacked onto a FAT32 volume in memory, the way the program that
//! does it will: what was made to do harm there, does none.

use duffos_archive::names::Names;
use duffos_archive::{ArchiveError, Stop, Writer, extract, list};
use duffos_fs::block::{MemoryDisk, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::{FileSystem, FsError, Timestamp, WriteMode, path};

type Disk = Fat32<MemoryDisk>;

/// An empty volume.
fn disk() -> Disk {
    // Just large enough to count as FAT32 with clusters of 512 bytes.
    let mut image = vec![0u8; 72 * 1024 * SECTOR_SIZE];
    let options = fatfs::FormatVolumeOptions::new().fat_type(fatfs::FatType::Fat32).bytes_per_cluster(512);
    fatfs::format_volume(std::io::Cursor::new(&mut image[..]), options).unwrap();
    Fat32::mount(MemoryDisk::from_vec(image), || Timestamp::EPOCH).unwrap()
}

/// A ZIP with these files; the bytes of each are its name as it is given here.
/// The writer refuses names that are no good, so they are put in afterwards.
fn archive(names: &[&str]) -> Vec<u8> {
    let mut archive = Vec::new();
    let mut out = |piece: &[u8]| {
        archive.extend_from_slice(piece);
        Ok(())
    };
    let stand_in = |number: usize, name: &str| format!("{:=<length$}", format!("#{number}"), length = name.len());
    let mut writer = Writer::new(&mut out);
    for (number, name) in names.iter().enumerate() {
        let mut left = name.as_bytes();
        let mut read = |buffer: &mut [u8]| {
            let count = left.len().min(buffer.len());
            buffer[..count].copy_from_slice(&left[..count]);
            left = &left[count..];
            Ok(count)
        };
        writer.add_file(&stand_in(number, name), None, name.len() as u64, &mut read).unwrap();
    }
    writer.finish().unwrap();
    for (number, name) in names.iter().enumerate() {
        let wanted = stand_in(number, name).into_bytes();
        let places: Vec<usize> = (0..=archive.len() - wanted.len()).filter(|&at| archive[at..].starts_with(&wanted)).collect();
        assert_eq!(places.len(), 2, "{name}");
        for at in places {
            archive[at..at + wanted.len()].copy_from_slice(name.as_bytes());
        }
    }
    archive
}

/// Unpacks an archive into `/Home/to`, and says which files were refused.
fn unpack(disk: &mut Disk, mut bytes: &[u8]) -> Vec<String> {
    let entries = list(&mut bytes).unwrap();
    let mut names = Names::new();
    let mut refused = Vec::new();
    for entry in &entries {
        let name = match names.add(&entry.name, entry.is_dir) {
            Ok(name) => path::join("/Home/to", &name),
            Err(ArchiveError::Name { name, .. }) => {
                refused.push(name);
                continue;
            }
            Err(error) => panic!("{error}"),
        };
        make_folders(disk, path::parent(&name));
        // Nothing with this name may be there yet, not even by a short name.
        assert_eq!(FileSystem::metadata(disk, &name), Err(FsError::NotFound), "{name}");
        disk.write(&name, &[], WriteMode::Replace).unwrap_or_else(|error| panic!("{name}: {error}"));
        extract(&mut bytes, entry, &mut |piece| disk.write(&name, piece, WriteMode::Append).map_err(|_| Stop)).unwrap();
    }
    refused
}

fn make_folders(disk: &mut Disk, folder: &str) {
    if folder != "/" && FileSystem::metadata(disk, folder).is_err() {
        make_folders(disk, path::parent(folder));
        disk.create_dir(folder).unwrap();
    }
}

/// All files of the volume with their bytes.
fn files(disk: &mut Disk, folder: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for thing in disk.list(folder).unwrap() {
        let path = path::join(folder, &thing.name);
        if thing.is_dir {
            found.extend(files(disk, &path));
        } else {
            let mut data = vec![0; thing.size as usize];
            assert_eq!(disk.read_at(&path, 0, &mut data).unwrap(), data.len());
            found.push((path, String::from_utf8(data).unwrap()));
        }
    }
    found
}

#[test]
fn every_file_lands_in_the_folder_and_none_on_another() {
    let mut disk = disk();
    disk.create_dir("/System").unwrap();
    disk.create_dir("/Home").unwrap();
    disk.create_dir("/Home/to").unwrap();
    disk.write("/System/random seed", b"secret", WriteMode::Replace).unwrap();
    disk.write("/Home/letter to anna.txt", b"mine", WriteMode::Replace).unwrap();

    let names = [
        "letter to anna.txt",
        // What the first one is called as well on FAT32.
        "LETTER~1.TXT",
        "Letter To Anna.txt",
        "../letter to anna.txt",
        "..\\..\\System\\random seed",
        "/System/random seed",
        "C:\\System\\random seed",
        "a long folder/x",
        "ALONGF~1/x",
        "a long folder/../../../System/x",
        "a long folder",
        "A LONG FOLDER/X",
        "What? \"No\"*.txt",
        "dots.",
        "dots..",
        "dots",
        " blank",
        "blank ",
        "x\0.txt",
        "aux/.. /y",
        "deep/er/and/deeper/caff\u{e8}",
    ];
    let refused = unpack(&mut disk, &archive(&names));
    assert_eq!(
        refused,
        [
            "../letter to anna.txt",
            "../../System/random seed",
            "/System/random seed",
            "C:/System/random seed",
            "a long folder/../../../System/x"
        ]
    );
    let mut found = files(&mut disk, "/");
    let outside: Vec<_> = found.extract_if(.., |(path, _)| !path.starts_with("/Home/to/")).collect();
    let as_before = [("/System/random seed", "secret"), ("/Home/letter to anna.txt", "mine")];
    assert_eq!(outside, as_before.map(|(path, data)| (path.to_string(), data.to_string())));
    // Each of the others is there once, with its own bytes.
    let mut landed: Vec<&str> = found.iter().map(|(_, data)| data.as_str()).collect();
    landed.sort_unstable();
    let mut expected: Vec<&str> = names.into_iter().filter(|name| !refused.contains(&name.replace('\\', "/"))).collect();
    expected.sort_unstable();
    assert_eq!(landed, expected);
}

/// Names of every kind, made of pieces that mean something somewhere.
#[test]
fn whatever_the_names_are_the_volume_takes_them() {
    const PIECES: [&str; 22] = [
        "a", "B", "b", "~1", "~", ".", "..", " ", "/", "\\", ":", "?", "TXT", ".txt", "LONGNA", "longname with more", "\u{c8}", "\u{e8}", "\u{130}", "\t", "2", " 2",
    ];
    let mut disk = disk();
    make_folders(&mut disk, "/Home/to");
    disk.write("/here", b"before", WriteMode::Replace).unwrap();
    let mut seed = 5u64;
    let mut below = |limit: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) % limit as u64) as usize
    };
    let mut names = Names::new();
    let mut written = 0;
    for number in 0..4000 {
        let name: String = (0..1 + below(5)).map(|_| PIECES[below(PIECES.len())]).collect();
        let Ok(safe) = names.add(&name, false) else { continue };
        let path = path::join("/Home/to", &safe);
        assert_eq!(path::normalize("/", &path), path, "{name:?}");
        make_folders(&mut disk, path::parent(&path));
        assert_eq!(FileSystem::metadata(&mut disk, &path), Err(FsError::NotFound), "{name:?} -> {safe:?}");
        let data = format!("{number}");
        disk.write(&path, data.as_bytes(), WriteMode::Replace).unwrap_or_else(|error| panic!("{name:?} -> {safe:?}: {error}"));
        written += 1;
    }
    let found = files(&mut disk, "/");
    assert_eq!(found.len(), written + 1);
    assert!(written > 2000, "{written}");
}
