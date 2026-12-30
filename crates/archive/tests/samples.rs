//! Archives that other programs have made (samples/make.sh), read here: what is
//! in them, and that a damaged one is an error or an archive, and nothing else.

use duffos_archive::gzip;
use duffos_archive::names::Names;
use duffos_archive::tar::{self, Plain, Source};
use duffos_archive::{ArchiveError, Bytes, Entry, Method, Stop, extract, list, safe_name, total_size};
use duffos_fs::Timestamp;
use duffos_net::time::Zone;

const WHEN: Timestamp = Timestamp { year: 2026, month: 12, day: 6, hour: 12, minute: 50, second: 10 };

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!("samples/", $name)).as_slice()
    };
}

fn letter() -> Vec<u8> {
    (1..=60).flat_map(|line| format!("{line}: The quick brown fox jumps over the lazy dog.\n").into_bytes()).collect()
}

fn noise() -> Vec<u8> {
    let mut seed = 1u32;
    let next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7FFF_FFFF;
        (seed >> 16) as u8
    };
    std::iter::repeat_with(next).take(700).collect()
}

/// The things that are in nearly every sample; a folder has no bytes.
fn things() -> Vec<(&'static str, Option<Vec<u8>>)> {
    vec![
        ("letter.txt", Some(letter())),
        ("empty", Some(Vec::new())),
        ("Pictures", None),
        ("Pictures/caff\u{e8}.txt", Some(b"short\n".to_vec())),
        ("noise.bin", Some(noise())),
    ]
}

fn long_name() -> String {
    format!("{}and a file with a long name.txt", "a folder with a long name/".repeat(5))
}

/// Things out of an archive, with their bytes.
type Found = Vec<(Entry, Vec<u8>)>;

/// Everything that is in a ZIP archive, unpacked.
fn unpack(archive: &[u8]) -> Result<Found, ArchiveError> {
    let mut bytes = archive;
    let entries = list(&mut bytes)?;
    entries.into_iter().map(|entry| unpack_one(archive, &entry).map(|data| (entry, data))).collect()
}

fn unpack_one(mut archive: &[u8], entry: &Entry) -> Result<Vec<u8>, ArchiveError> {
    let mut data = Vec::new();
    extract(&mut archive, entry, &mut |piece| {
        data.extend_from_slice(piece);
        assert!(data.len() as u64 <= entry.size, "more than was announced");
        Ok(())
    })?;
    Ok(data)
}

fn assert_things(name: &str, found: &[(Entry, Vec<u8>)], expected: &[(&str, Option<Vec<u8>>)]) {
    let names: Vec<&str> = found.iter().map(|(entry, _)| entry.name.as_str()).collect();
    assert_eq!(names, expected.iter().map(|(name, _)| *name).collect::<Vec<_>>(), "{name}");
    for ((entry, data), (_, expected)) in found.iter().zip(expected) {
        assert_eq!(entry.is_dir, expected.is_none(), "{name}: {}", entry.name);
        assert_eq!(entry.size, data.len() as u64, "{name}: {}", entry.name);
        assert!(*data == expected.clone().unwrap_or_default(), "{name}: {}", entry.name);
        assert_eq!(entry.modified, Some(WHEN), "{name}: {}", entry.name);
    }
}

#[test]
fn what_other_programs_pack_as_zip_is_unpacked() {
    for (name, archive) in [
        ("zip.zip", sample!("zip.zip")),
        ("zip-64.zip", sample!("zip-64.zip")),
        ("zip-pipe.zip", sample!("zip-pipe.zip")),
        ("zip-front.zip", sample!("zip-front.zip")),
        ("zip-front-told.zip", sample!("zip-front-told.zip")),
        ("zip-64-front.zip", sample!("zip-64-front.zip")),
        ("java.zip", sample!("java.zip")),
        ("python.zip", sample!("python.zip")),
    ] {
        let found = unpack(archive).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_things(name, &found, &things());
        let entries: Vec<Entry> = found.into_iter().map(|(entry, _)| entry).collect();
        assert_eq!(total_size(&entries), 2931 + 6 + 700, "{name}");
        assert_eq!(entries[0].method, Method::Deflated, "{name}");
        assert!(entries[0].packed < 300, "{name}");
    }
    // An archive of MS-DOS: no folders, `\`, and names in its own characters.
    let found = unpack(sample!("dos.zip")).unwrap();
    let files: Vec<_> = things().into_iter().filter(|(_, data)| data.is_some()).collect();
    assert_things("dos.zip", &found, &files);
}

#[test]
fn a_mac_writes_an_accent_behind_its_letter() {
    let entries = list(&mut sample!("mac.zip")).unwrap();
    let (mut names, mut given) = (Vec::new(), Names::new());
    for entry in &entries {
        names.push((entry.name.as_str(), given.add(&entry.name, entry.is_dir).unwrap()));
    }
    let of = |name: &'static str, unpacked: &str| (name, unpacked.to_string());
    let expected = [
        of("Perche\u{301}.txt", "Perché.txt"),
        of("Citta\u{300}", "Città"),
        of("Citta\u{300}/Cosi\u{300} e\u{300}.txt", "Città/Così è.txt"),
        of("Citta\u{300}/S\u{30C}koda.txt", "Città/Škoda.txt"),
    ];
    assert_eq!(names, expected);
}

#[test]
fn what_cannot_be_unpacked_is_listed_and_said() {
    let mut bytes = sample!("zip-password.zip");
    let entries = list(&mut bytes).unwrap();
    assert_eq!((entries[0].name.as_str(), entries[0].size, entries[0].encrypted), ("letter.txt", 2931, true));
    let error = unpack_one(bytes, &entries[0]).unwrap_err();
    assert_eq!(error.to_string(), "it needs a password, which Archive cannot use yet");

    let mut bytes = sample!("zip-bzip2.zip");
    let entries = list(&mut bytes).unwrap();
    assert_eq!((entries[0].size, entries[0].method), (2931, Method::Other(12)));
    let error = unpack_one(bytes, &entries[0]).unwrap_err();
    assert_eq!(error.to_string(), "it is packed in a way that is not read here (bzip2)");
}

#[test]
fn what_means_harm_does_none() {
    let names = list(&mut sample!("names.zip")).unwrap();
    let whys: Vec<_> = names.iter().map(|entry| safe_name(&entry.name).err().map(|error| error.to_string())).collect();
    for (entry, why) in names.iter().zip(&whys) {
        println!("{}: {why:?}", entry.name);
    }
    assert_eq!(names.len(), 5);
    assert!(whys[..4].iter().all(Option::is_some));
    assert_eq!((names[4].name.as_str(), &whys[4]), ("good.txt", &None));

    // The size in the archive is the most that is unpacked, and all of it is
    // to be there: `unpack_one` counts.
    for (name, archive, said, why) in [
        ("small.zip", sample!("small.zip"), 10, "a file in it is longer than it says"),
        ("large.zip", sample!("large.zip"), 3 << 30, "a file in it is shorter than it says"),
    ] {
        let entries = list(&mut { archive }).unwrap();
        assert_eq!(entries[0].size, said, "{name}");
        let error = unpack_one(archive, &entries[0]).unwrap_err().to_string();
        assert!(error.contains(why), "{name}: {error}");
        assert_eq!(unpack_one(archive, &entries[1]).unwrap(), b"Good.\n", "{name}");
    }
}

/// Everything in a tar, and how much was left out of it.
fn untar(source: impl Source) -> Result<(Found, usize), ArchiveError> {
    let mut reader = tar::Reader::new(source, Zone::UTC);
    let mut found = Vec::new();
    while let Some(entry) = reader.next_entry()? {
        let mut data = Vec::new();
        reader.extract(&mut |piece| {
            data.extend_from_slice(piece);
            Ok(())
        })?;
        found.push((entry, data));
    }
    Ok((found, reader.left_out()))
}

#[test]
fn what_other_programs_pack_as_tar_is_unpacked() {
    let long = long_name();
    let mut with_long = things();
    with_long.push((&long, Some(letter())));
    for (name, archive, expected, left_out) in [
        // The link to a file in the same archive, and the link by name.
        ("gnu.tar", sample!("gnu.tar"), &with_long, 1),
        ("python.tar", sample!("python.tar"), &with_long, 1),
        ("ustar.tar", sample!("ustar.tar"), &with_long, 0),
        ("v7.tar", sample!("v7.tar"), &things(), 0),
    ] {
        let mut bytes = archive;
        let (found, out) = untar(Plain::new(&mut bytes)).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_things(name, &found, expected);
        assert_eq!(out, left_out, "{name}");
    }
    let mut bytes = sample!("python.tar.gz");
    let reader = gzip::Reader::open(&mut bytes, 1 << 20).unwrap();
    assert_eq!(reader.name(), Some("python.tar"));
    assert_things("python.tar.gz", &untar(reader).unwrap().0, &with_long);

    for bytes in [&mut sample!("holes-gnu.tar"), &mut sample!("holes-pax.tar")] {
        let error = untar(Plain::new(bytes)).unwrap_err();
        assert_eq!(error.to_string(), "it has something that is not read here (a file with holes)");
    }
}

/// Unpacks a gzip in pieces of a size that fits nothing.
fn gunzip(mut bytes: &[u8], limit: u64) -> Result<Vec<u8>, ArchiveError> {
    let mut reader = gzip::Reader::open(&mut bytes, limit)?;
    let (mut data, mut buffer) = (Vec::new(), [0; 777]);
    loop {
        match reader.read(&mut buffer)? {
            0 => return Ok(data),
            count => data.extend_from_slice(&buffer[..count]),
        }
    }
}

#[test]
fn what_gzip_packs_is_unpacked() {
    let mut bytes = sample!("letter.txt.gz");
    let reader = gzip::Reader::open(&mut bytes, 0).unwrap();
    assert_eq!((reader.name(), reader.modified(Zone::UTC)), (Some("letter.txt"), Some(WHEN)));
    // Rome in winter, where it was an hour later.
    assert_eq!(reader.modified(Zone(60)), Some(Timestamp { hour: 13, ..WHEN }));

    assert!(gunzip(sample!("letter.txt.gz"), 2931).unwrap() == letter());
    assert_eq!(gunzip(sample!("letter.txt.gz"), 2930), Err(ArchiveError::TooLarge));
    assert!(gunzip(sample!("two.gz"), 2931 + 700).unwrap() == [letter(), noise()].concat());
    assert_eq!(gunzip(sample!("two.gz"), 2931 + 699), Err(ArchiveError::TooLarge));
}

const SAMPLES: [(&str, &[u8]); 18] = [
    ("zip.zip", sample!("zip.zip")),
    ("zip-64.zip", sample!("zip-64.zip")),
    ("zip-pipe.zip", sample!("zip-pipe.zip")),
    ("zip-front.zip", sample!("zip-front.zip")),
    ("zip-64-front.zip", sample!("zip-64-front.zip")),
    ("zip-password.zip", sample!("zip-password.zip")),
    ("java.zip", sample!("java.zip")),
    ("python.zip", sample!("python.zip")),
    ("dos.zip", sample!("dos.zip")),
    ("mac.zip", sample!("mac.zip")),
    ("gnu.tar", sample!("gnu.tar")),
    ("python.tar", sample!("python.tar")),
    ("ustar.tar", sample!("ustar.tar")),
    ("v7.tar", sample!("v7.tar")),
    ("holes-pax.tar", sample!("holes-pax.tar")),
    ("python.tar.gz", sample!("python.tar.gz")),
    ("letter.txt.gz", sample!("letter.txt.gz")),
    ("two.gz", sample!("two.gz")),
];

/// All that is in an archive of any kind.
fn read_all(name: &str, archive: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    const LIMIT: u64 = 1 << 20;
    let named = |found: Found| found.into_iter().map(|(entry, data)| (entry.name, data)).collect();
    let mut bytes = archive;
    if name.ends_with(".zip") {
        Ok(named(unpack(archive)?))
    } else if name.ends_with(".tar") {
        Ok(named(untar(Plain::new(&mut bytes))?.0))
    } else if name.ends_with(".tar.gz") {
        Ok(named(untar(gzip::Reader::open(&mut bytes, LIMIT)?)?.0))
    } else {
        Ok(vec![(String::new(), gunzip(archive, LIMIT)?)])
    }
}

#[test]
fn an_archive_that_was_cut_off_is_an_error() {
    for (name, archive) in SAMPLES {
        // The tars end with 10,000 zeros of which nothing is needed, and two.gz
        // with 512.
        let needed = archive.iter().rposition(|&byte| byte != 0).unwrap() + 1;
        let step = if archive.len() > 4000 { 13 } else { 1 };
        for length in (0..needed).step_by(step) {
            let result = read_all(name, &archive[..length]);
            match result {
                Err(_) => {}
                // Between two things a tar is whole without its end, and so is
                // the first one of two gzips.
                Ok(found) if name.ends_with(".tar") => assert_eq!(length % 512, 0, "{name} at {length}: {}", found.len()),
                Ok(_) => assert!(name == "two.gz", "{name} at {length}"),
            }
        }
    }
}

#[test]
fn an_archive_with_a_wrong_bit_is_an_error_or_an_archive() {
    for (name, archive) in SAMPLES {
        let whole = read_all(name, archive);
        let mut damaged = archive.to_vec();
        let (mut same, mut errors, mut others) = (0, 0, 0);
        // Every bit of the small ones, and some of the large ones.
        let step = (archive.len() * 8 / 20_000).max(1) | 1;
        for bit in (0..archive.len() * 8).step_by(step) {
            damaged[bit / 8] ^= 1 << (bit % 8);
            match read_all(name, &damaged) {
                Err(_) => errors += 1,
                found if found == whole => same += 1,
                // A name, or a tar, in which nothing says what is right.
                Ok(found) => {
                    others += 1;
                    if name.ends_with(".zip") && let Ok(whole) = &whole {
                        for (_, data) in &found {
                            assert!(whole.iter().any(|(_, right)| right == data), "{name}, bit {bit}: wrong bytes");
                        }
                    }
                }
            }
            damaged[bit / 8] ^= 1 << (bit % 8);
        }
        println!("{name}: {errors} errors, {same} the same, {others} other names");
        assert!(errors > 0, "{name}");
        // gzip has a checksum of everything but its head.
        assert!(!name.ends_with(".gz") || others == 0, "{name}");
    }
}

#[test]
fn what_is_no_archive_is_said_to_be_none() {
    let text = letter();
    for data in [&b""[..], b"x", b"PK", &text, &noise()] {
        let mut bytes = data;
        assert_eq!(list(&mut bytes), Err(ArchiveError::NotAnArchive), "{} bytes", data.len());
        assert_eq!(untar(Plain::new(&mut bytes)).unwrap_err(), ArchiveError::NotAnArchive, "{} bytes", data.len());
        assert_eq!(gunzip(data, 100), Err(ArchiveError::NotAnArchive), "{} bytes", data.len());
    }
    // One kind for the other.
    assert_eq!(list(&mut sample!("gnu.tar")), Err(ArchiveError::NotAnArchive));
    assert_eq!(untar(Plain::new(&mut sample!("zip.zip"))).unwrap_err(), ArchiveError::NotAnArchive);
    assert_eq!(gunzip(sample!("zip.zip"), 100), Err(ArchiveError::NotAnArchive));
}

/// A disk that reports an error after so many requests, or gives one byte at a
/// time.
struct Slow<'a> {
    data: &'a [u8],
    requests: usize,
}

impl Bytes for Slow<'_> {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        self.requests = self.requests.checked_sub(1).ok_or(Stop)?;
        let most = buffer.len().min(1);
        self.data.read_at(at, &mut buffer[..most])
    }
}

#[test]
fn a_disk_may_give_less_than_it_was_asked_for_and_may_fail() {
    let archive = sample!("zip-64-front.zip");
    let (mut requests, mut failed) = (0, 0);
    let entries = loop {
        match list(&mut Slow { data: archive, requests }) {
            Ok(entries) => break entries,
            Err(error) => assert_eq!(error, ArchiveError::Stopped, "after {requests} requests"),
        }
        failed += 1;
        requests += 1;
    };
    assert!(failed > 2000);
    assert_eq!(entries, list(&mut { archive }).unwrap());
    for entry in &entries {
        let mut data = Vec::new();
        let mut take = |piece: &[u8]| {
            data.extend_from_slice(piece);
            Ok(())
        };
        extract(&mut Slow { data: archive, requests: usize::MAX }, entry, &mut take).unwrap();
        assert!(data == unpack_one(archive, entry).unwrap());
        let stopped = extract(&mut Slow { data: archive, requests: 20 }, entry, &mut |_| Ok(()));
        assert_eq!(stopped, Err(ArchiveError::Stopped));
    }
    // Whoever takes the bytes may have had enough.
    let refused = extract(&mut { archive }, &entries[0], &mut |_| Err(Stop));
    assert_eq!(refused, Err(ArchiveError::Stopped));

    let mut slow = Slow { data: sample!("python.tar.gz"), requests: usize::MAX };
    let found = untar(gzip::Reader::open(&mut slow, 1 << 20).unwrap()).unwrap().0;
    assert_eq!(found.len(), 6);
    let mut slow = Slow { data: sample!("gnu.tar"), requests: 5000 };
    assert_eq!(untar(Plain::new(&mut slow)).unwrap_err(), ArchiveError::Stopped);
}
