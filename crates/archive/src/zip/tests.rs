//! Archives that were written here, and archives that were made to do harm.

use miniz_oxide::deflate::compress_to_vec;

use super::read::crc_of;
use super::*;
use crate::testing::{FarBehind, Numbers, from};
use crate::{ArchiveError, Bytes, Entry, MAX_ALL_NAMES_BYTES, MAX_ENTRIES, Method, Stop, total_size};

const WHEN: Timestamp = Timestamp { year: 2026, month: 12, day: 6, hour: 12, minute: 50, second: 10 };

/// A file as it stands in an archive. Everything can be a lie.
#[derive(Clone)]
struct Raw {
    name: Vec<u8>,
    method: u16,
    flags: u16,
    crc: u32,
    size: u32,
    packed: u32,
    /// What stands there.
    data: Vec<u8>,
    /// Behind the name, in the directory and in the head of the file.
    extra: Vec<u8>,
    head_extra: Vec<u8>,
    comment: Vec<u8>,
    part: u16,
    attributes: u32,
    made_by: u16,
    time: (u16, u16),
    /// Where the directory says it is, if that is not true.
    from: Option<u32>,
}

impl Raw {
    fn stored(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.into(),
            method: 0,
            flags: 0,
            crc: crc_of(data),
            size: data.len() as u32,
            packed: data.len() as u32,
            data: data.to_vec(),
            extra: Vec::new(),
            head_extra: Vec::new(),
            comment: Vec::new(),
            part: 0,
            attributes: 0,
            made_by: VERSION,
            time: to_dos(Some(WHEN)),
            from: None,
        }
    }

    fn deflated(name: &str, data: &[u8]) -> Self {
        let packed = compress_to_vec(data, 9);
        Self { method: 8, packed: packed.len() as u32, data: packed, ..Self::stored(name, data) }
    }

    fn put_middle(&self, archive: &mut Vec<u8>) {
        archive.extend(self.flags.to_le_bytes());
        archive.extend(self.method.to_le_bytes());
        archive.extend(self.time.1.to_le_bytes());
        archive.extend(self.time.0.to_le_bytes());
        archive.extend(self.crc.to_le_bytes());
        archive.extend(self.packed.to_le_bytes());
        archive.extend(self.size.to_le_bytes());
        archive.extend((self.name.len() as u16).to_le_bytes());
    }
}

/// The end of an archive.
fn end(count: u16, directory_bytes: u32, directory: u32, comment: &[u8]) -> Vec<u8> {
    let mut end = END.to_le_bytes().to_vec();
    end.extend([0; 4]);
    end.extend([count.to_le_bytes(); 2].concat());
    end.extend(directory_bytes.to_le_bytes());
    end.extend(directory.to_le_bytes());
    end.extend((comment.len() as u16).to_le_bytes());
    end.extend(comment);
    end
}

/// The files, the directory, and where that begins.
fn without_end(files: &[Raw]) -> (Vec<u8>, u32) {
    let mut archive = Vec::new();
    let mut places = Vec::new();
    for file in files {
        places.push(archive.len() as u32);
        archive.extend(LOCAL.to_le_bytes());
        archive.extend(VERSION.to_le_bytes());
        file.put_middle(&mut archive);
        archive.extend((file.head_extra.len() as u16).to_le_bytes());
        archive.extend(&file.name);
        archive.extend(&file.head_extra);
        archive.extend(&file.data);
    }
    let directory = archive.len() as u32;
    for (file, place) in files.iter().zip(places) {
        archive.extend(CENTRAL.to_le_bytes());
        archive.extend(file.made_by.to_le_bytes());
        archive.extend(VERSION.to_le_bytes());
        file.put_middle(&mut archive);
        archive.extend((file.extra.len() as u16).to_le_bytes());
        archive.extend((file.comment.len() as u16).to_le_bytes());
        archive.extend(file.part.to_le_bytes());
        archive.extend(0u16.to_le_bytes());
        archive.extend(file.attributes.to_le_bytes());
        archive.extend(file.from.unwrap_or(place).to_le_bytes());
        archive.extend(&file.name);
        archive.extend(&file.extra);
        archive.extend(&file.comment);
    }
    (archive, directory)
}

fn archive(files: &[Raw]) -> Vec<u8> {
    let (mut archive, directory) = without_end(files);
    let directory_bytes = archive.len() as u32 - directory;
    archive.extend(end(files.len() as u16, directory_bytes, directory, b""));
    archive
}

fn entries(mut archive: &[u8]) -> Result<Vec<Entry>, ArchiveError> {
    list(&mut archive)
}

/// Unpacks one file, and says what came of it before an error as well.
fn unpack(archive: &mut dyn Bytes, entry: &Entry) -> (Result<(), ArchiveError>, Vec<u8>) {
    let mut data = Vec::new();
    let result = extract(archive, entry, &mut |piece| {
        assert!(!piece.is_empty());
        data.extend_from_slice(piece);
        Ok(())
    });
    assert!(data.len() as u64 <= entry.size, "more than was announced");
    (result, data)
}

/// The first file of an archive, unpacked.
fn first(archive: &[u8]) -> Result<Vec<u8>, ArchiveError> {
    let entries = entries(archive)?;
    let (result, data) = unpack(&mut { archive }, &entries[0]);
    result.map(|()| data)
}

fn damaged<T: core::fmt::Debug>(result: Result<T, ArchiveError>) -> &'static str {
    match result {
        Err(ArchiveError::Damaged(why)) => why,
        other => panic!("{other:?}"),
    }
}

/// A file for [`written`]: its name, and its bytes if it is not a folder.
type Given<'a> = (&'a str, Option<&'a [u8]>);

fn written(files: &[Given]) -> Vec<u8> {
    let mut archive = Vec::new();
    let mut out = |piece: &[u8]| {
        archive.extend_from_slice(piece);
        Ok(())
    };
    let mut writer = Writer::new(&mut out);
    for (name, data) in files {
        match data {
            Some(data) => writer.add_file(name, Some(WHEN), data.len() as u64, &mut from(data)).unwrap(),
            None => writer.add_folder(name, Some(WHEN)).unwrap(),
        }
    }
    let size = writer.finish().unwrap();
    assert_eq!(size, archive.len() as u64);
    archive
}

fn assert_holds(archive: &mut dyn Bytes, files: &[Given]) {
    let entries = list(archive).unwrap();
    assert_eq!(entries.len(), files.len());
    for (entry, (name, data)) in entries.iter().zip(files) {
        assert_eq!((entry.name.as_str(), entry.is_dir), (*name, data.is_none()));
        assert_eq!((entry.size, entry.modified), (data.unwrap_or_default().len() as u64, Some(WHEN)), "{name}");
        assert!(unpack(archive, entry) == (Ok(()), data.unwrap_or_default().to_vec()), "{name}");
    }
}

#[test]
fn what_is_written_is_read() {
    assert_holds(&mut &written(&[])[..], &[]);

    let mut numbers = Numbers::new(17);
    // Around the pieces that are read and unpacked in one go, and one long one.
    let sizes = [0, 1, 2, 100, 32_767, 32_768, 32_769, 65_535, 65_536, 65_537, 98_304, 1_000_000];
    let data: Vec<Vec<u8>> = sizes.iter().map(|&size| numbers.data(size)).collect();
    let names: Vec<String> = sizes.iter().map(|size| format!("Files/{size} bytes \u{e8}.bin")).collect();
    let mut files: Vec<Given> = names.iter().zip(&data).map(|(name, data)| (name.as_str(), Some(&data[..]))).collect();
    files.insert(0, ("Files", None));
    files.push(("Files/empty folder", None));
    let archive = written(&files);
    assert_holds(&mut &archive[..], &files);
    assert!(archive.len() < 900_000, "{}", archive.len());

    // Bytes that cannot be packed get hardly longer.
    let noise: Vec<u8> = (0..500_000).map(|_| numbers.next() as u8).collect();
    let archive = written(&[("noise", Some(&noise))]);
    assert_holds(&mut &archive[..], &[("noise", Some(&noise))]);
    assert!(archive.len() < 500_300, "{}", archive.len());
}

#[test]
fn a_file_that_cannot_be_read_costs_only_itself() {
    let mut numbers = Numbers::new(3);
    let data = numbers.data(200_000);
    let mut archive = Vec::new();
    let mut out = |piece: &[u8]| {
        archive.extend_from_slice(piece);
        Ok(())
    };
    let mut writer = Writer::new(&mut out);
    writer.add_file("before", None, 5, &mut from(b"first")).unwrap();
    for fails_after in [0, 1, 3] {
        let mut read = from(&data);
        let mut pieces = 0;
        let result = writer.add_file("bad", None, data.len() as u64, &mut |buffer| {
            pieces += 1;
            if pieces > fails_after { Err(Stop) } else { read(buffer) }
        });
        assert_eq!(result, Err(ArchiveError::Stopped));
    }
    assert!(matches!(writer.add_file("../x", None, 1, &mut from(b"x")), Err(ArchiveError::Name { .. })));
    assert!(matches!(writer.add_folder("/", None), Err(ArchiveError::Name { .. })));
    writer.add_file("after", Some(WHEN), 1, &mut from(&data)).unwrap();
    writer.finish().unwrap();

    let entries = entries(&archive).unwrap();
    assert_eq!(entries.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>(), ["before", "after"]);
    assert_eq!(entries[0].modified, Some(Timestamp::EPOCH));
    assert!(unpack(&mut &archive[..], &entries[0]) == (Ok(()), b"first".to_vec()));
    // It was said to be one byte long.
    assert!(unpack(&mut &archive[..], &entries[1]) == (Ok(()), data));
}

#[test]
fn a_full_disk_ends_the_writing() {
    let data = Numbers::new(5).data(300_000);
    let whole = written(&[("a", Some(&data)), ("b", None)]).len();
    let mut room = 0;
    loop {
        let mut left = room;
        let mut out = |piece: &[u8]| {
            left = usize::checked_sub(left, piece.len()).ok_or(Stop)?;
            Ok(())
        };
        let mut writer = Writer::new(&mut out);
        let result = writer
            .add_file("a", None, 300_000, &mut from(&data))
            .and_then(|()| writer.add_folder("b", None))
            .and_then(|()| writer.finish());
        match result {
            Ok(size) => break assert_eq!((size as usize, room >= whole), (whole, true)),
            Err(error) => assert_eq!(error, ArchiveError::Stopped),
        }
        assert!(room < whole);
        room += 9_973;
    }
}

#[test]
fn files_are_taken_over_as_they_are_packed() {
    let data = Numbers::new(8).data(100_000);
    let old = written(&[("a", Some(&data)), ("in", None), ("in/empty", Some(b""))]);
    let mut other = Raw { method: 12, ..Raw::stored("other", b"BZh") };
    other.size = 1000;
    let other = archive(&[other, Raw { flags: ENCRYPTED, ..Raw::stored("secret", b"x") }]);

    let mut new = Vec::new();
    let mut out = |piece: &[u8]| {
        new.extend_from_slice(piece);
        Ok(())
    };
    let mut writer = Writer::new(&mut out);
    for entry in entries(&old).unwrap() {
        writer.add_packed(&mut &old[..], &entry).unwrap();
    }
    // In a way that is not read here, but whoever made it can.
    let others = entries(&other).unwrap();
    writer.add_packed(&mut &other[..], &others[0]).unwrap();
    assert_eq!(writer.add_packed(&mut &other[..], &others[1]), Err(ArchiveError::Encrypted));
    writer.add_file("b", Some(WHEN), 3, &mut from(b"new")).unwrap();
    writer.finish().unwrap();

    let mut found = entries(&new).unwrap();
    let taken = found.remove(3);
    assert_eq!((taken.name.as_str(), taken.size, taken.packed, taken.method), ("other", 1000, 3, Method::Other(12)));
    let expected: [(&str, &[u8]); 4] = [("a", &data), ("in", b""), ("in/empty", b""), ("b", b"new")];
    for (entry, (name, data)) in found.iter().zip(expected) {
        assert_eq!(entry.name, name);
        assert!(unpack(&mut &new[..], entry) == (Ok(()), data.to_vec()), "{name}");
    }
}

/// What nothing here understands, others need: without the flags nobody can unpack
/// what is packed in the oldest way, and without the attributes a program of Unix
/// is no program any more, and a link a short text.
#[test]
fn what_others_say_about_a_file_is_taken_over() {
    let unix = |mode: u32| Raw { made_by: 3 << 8 | 30, attributes: mode << 16, ..Raw::stored("", b"where to") };
    let old = archive(&[
        Raw { name: b"imploded".into(), method: 6, flags: HOW_PACKED | UTF_8 | 1 << 14, ..unix(0o100_644) },
        Raw { name: b"program".into(), ..unix(0o100_755) },
        Raw { name: b"link".into(), ..unix(0o120_777) },
        Raw { name: b"folder/".into(), size: 0, packed: 0, crc: 0, data: Vec::new(), ..unix(0o040_700) },
        Raw { name: b"hidden".into(), attributes: 2, ..Raw::stored("", b"x") },
    ]);
    let mut new = Vec::new();
    let mut out = |piece: &[u8]| {
        new.extend_from_slice(piece);
        Ok(())
    };
    let mut writer = Writer::new(&mut out);
    let before = entries(&old).unwrap();
    before.iter().for_each(|entry| writer.add_packed(&mut &old[..], entry).unwrap());
    writer.finish().unwrap();
    let after = entries(&new).unwrap();
    for (before, after) in before.iter().zip(&after) {
        assert_eq!(*after, Entry { from: after.from, to: after.to, ..before.clone() });
    }
    assert_eq!(after.len(), 5);
    // The two flags are in the head of the file as well, and no other of the old
    // ones is.
    assert_eq!((u16_at(&new, 6), u16_at(&new, 8)), (HOW_PACKED | UTF_8, 6));
    let directory = new.windows(4).position(|bytes| bytes == CENTRAL.to_le_bytes()).unwrap();
    assert_eq!((new[directory + 5], u16_at(&new, directory + 8), u32_at(&new, directory + 38)), (3, HOW_PACKED | UTF_8, 0o100_644 << 16));
}

/// The `unzip` of Ubuntu reads names as they were meant only if they do not come
/// from MS-DOS. Then the rights have to be there, or nobody may read the files.
#[test]
fn what_is_written_here_is_said_to_come_from_unix() {
    let new = written(&[("caff\u{e8}", Some(b"x")), ("in", None)]);
    let said: Vec<_> = entries(&new).unwrap().iter().map(|entry| (entry.along.system, entry.along.attributes)).collect();
    assert_eq!(said, [(3, 0o100_644 << 16), (3, 0o040_755 << 16 | FOLDER_ATTRIBUTE)]);
}

/// The files behind four gigabytes, whose places have no room in 32 bits.
#[test]
fn an_archive_may_be_longer_than_32_bits_say() {
    let data = Numbers::new(9).data(50_000);
    let files: [Given; 3] = [("a", Some(&data)), ("b", None), ("c", Some(b"last"))];
    // The last one leaves a or b on this side of the limit.
    for front in [5 << 30, u64::from(u32::MAX), u64::from(u32::MAX) - 1000] {
        let mut archive = Vec::new();
        let mut out = |piece: &[u8]| {
            archive.extend_from_slice(piece);
            Ok(())
        };
        let mut writer = Writer::new(&mut out);
        writer.at = front;
        for (name, data) in files {
            match data {
                Some(data) => writer.add_file(name, Some(WHEN), data.len() as u64, &mut from(data)).unwrap(),
                None => writer.add_folder(name, Some(WHEN)).unwrap(),
            }
        }
        writer.finish().unwrap();
        assert_holds(&mut FarBehind { front, data: &archive }, &files);
        // And with something in front of it that it does not know of.
        assert_holds(&mut FarBehind { front: front + 12_345, data: &archive }, &files);
    }
}

#[test]
fn a_long_file_has_numbers_of_64_bits_behind_it() {
    // It only says that it is long.
    let mut archive = Vec::new();
    let mut out = |piece: &[u8]| {
        archive.extend_from_slice(piece);
        Ok(())
    };
    let mut writer = Writer::new(&mut out);
    writer.add_file("a", Some(WHEN), 5 << 30, &mut from(b"short")).unwrap();
    writer.add_file("b", Some(WHEN), 4, &mut from(b"next")).unwrap();
    writer.finish().unwrap();
    assert_holds(&mut &archive[..], &[("a", Some(b"short")), ("b", Some(b"next"))]);
    assert_eq!((u16_at(&archive, 4), u32_at(&archive, 18), u16_at(&archive, 28)), (VERSION_64, SEE_64, 20));
}

#[test]
fn as_many_files_as_there_may_be() {
    let write = |count: usize| {
        let mut archive = Vec::new();
        let mut out = |piece: &[u8]| {
            archive.extend_from_slice(piece);
            Ok(())
        };
        let mut writer = Writer::new(&mut out);
        for number in 0..count {
            writer.add_file(&format!("{number}"), None, 0, &mut from(b"")).unwrap();
        }
        if count == MAX_ENTRIES {
            // Nobody could unpack it here, and the others are not lost.
            assert_eq!(writer.add_file("one more", None, 0, &mut from(b"")), Err(ArchiveError::TooMany));
            assert_eq!(writer.add_folder("one more", None), Err(ArchiveError::TooMany));
        }
        writer.finish().unwrap();
        archive
    };
    // Around the number that 16 bits can say.
    for count in [65_534, 65_535, 65_536, MAX_ENTRIES] {
        let found = entries(&write(count)).unwrap();
        assert_eq!((found.len(), found[count - 1].name.clone()), (count, format!("{}", count - 1)));
    }

    // Old writers left out what 16 bits do not say.
    let files: Vec<Raw> = (0..=MAX_ENTRIES).map(|number| Raw::stored(&format!("{number}"), b"")).collect();
    assert_eq!(entries(&archive(&files)), Err(ArchiveError::TooMany));
    let files = &files[..65_540];
    assert_eq!(entries(&archive(files)).unwrap().len(), 65_540);
    let (mut one_less, directory) = without_end(files);
    let directory_bytes = one_less.len() as u32 - directory;
    one_less.extend(end(5, directory_bytes, directory, b""));
    assert_eq!(damaged(entries(&one_less)), "its list of contents is not complete");
}

/// Names are in memory, all of them at once.
#[test]
fn names_have_so_much_room_and_no_more() {
    let front = "a folder with a long name/".repeat(60);
    let name = |number: usize| format!("{front}{number:06}");
    let count = MAX_ALL_NAMES_BYTES / name(0).len();
    let mut archive = Vec::new();
    let mut out = |piece: &[u8]| {
        archive.extend_from_slice(piece);
        Ok(())
    };
    let mut writer = Writer::new(&mut out);
    for number in 0..count {
        writer.add_file(&name(number), None, 0, &mut from(b"")).unwrap();
    }
    assert_eq!(writer.add_file(&name(count), None, 0, &mut from(b"")), Err(ArchiveError::TooLarge));
    writer.finish().unwrap();
    assert_eq!(entries(&archive).unwrap().len(), count);

    let files: Vec<Raw> = (0..=count).map(|number| Raw::stored(&name(number), b"")).collect();
    assert_eq!(entries(&self::archive(&files)), Err(ArchiveError::TooLarge));
}

#[test]
fn a_length_that_lies_is_an_error() {
    let data = Numbers::new(1).data(100_000);
    for file in [Raw::stored("a", &data), Raw::deflated("a", &data)] {
        assert!(first(&archive(std::slice::from_ref(&file))).unwrap() == data);
        for (size, why) in [
            (99_999, "a file in it is longer than it says"),
            (1, "a file in it is longer than it says"),
            (0, "a file in it is longer than it says"),
            (100_001, "a file in it is shorter than it says"),
            (u32::MAX - 1, "a file in it is shorter than it says"),
        ] {
            assert_eq!(damaged(first(&archive(&[Raw { size, ..file.clone() }]))), why, "{size}");
        }
        // Fewer packed bytes than there are, and more.
        assert!(first(&archive(&[Raw { packed: file.packed - 1, ..file.clone() }])).is_err());
        let longer = Raw { packed: file.packed + 1, ..file.clone() };
        assert_eq!(damaged(first(&archive(&[longer]))), "files in it lie over each other");
        let wrong = Raw { crc: file.crc ^ 1, ..file.clone() };
        assert_eq!(first(&archive(&[wrong])), Err(ArchiveError::Checksum));
    }
}

#[test]
fn a_bomb_does_not_go_off() {
    // A hundred thousand bytes that unpack to a hundred million.
    let packed = compress_to_vec(&vec![0; 100_000_000], 9);
    assert!(packed.len() < 100_000);
    let bomb = |size: u32| Raw { method: 8, size, packed: packed.len() as u32, data: packed.clone(), ..Raw::stored("a", b"") };
    // It says what it is, and whoever unpacks it can see that there is no room.
    let honest = entries(&archive(&[bomb(100_000_000), Raw { size: 5, ..bomb(5) }])).unwrap();
    assert_eq!(total_size(&honest), 100_000_005);
    // It does not, and nothing but what it says comes out.
    let lying = archive(&[bomb(1000)]);
    let entry = &entries(&lying).unwrap()[0];
    let (result, data) = unpack(&mut &lying[..], entry);
    assert_eq!((damaged(result), data.len()), ("a file in it is longer than it says", 0));
    let lying = archive(&[bomb(1_000_000)]);
    let entry = &entries(&lying).unwrap()[0];
    let (result, data) = unpack(&mut &lying[..], entry);
    assert_eq!(damaged(result), "a file in it is longer than it says");
    assert!(data.len() <= 1_000_000);
}

#[test]
fn files_that_lie_over_each_other_are_refused() {
    const WHY: &str = "files in it lie over each other";
    let data = Numbers::new(2).data(10_000);
    // One file that is listed a thousand times.
    let once = Raw::deflated("a", &data);
    let mut files = vec![once.clone()];
    files.extend((0..1000).map(|number| Raw { name: format!("{number}").into(), from: Some(0), ..Raw::stored("", b"") }));
    assert_eq!(damaged(entries(&archive(&files))), WHY);

    // A file whose bytes go on over the head and the bytes of the next one.
    let outer = Raw { packed: once.packed + 60, ..once.clone() };
    assert_eq!(damaged(entries(&archive(&[outer, once.clone()]))), WHY);

    // The directory does not show it, but the head of the file does: what is
    // between its name and its bytes reaches over the next one.
    let mut reaching = archive(&[once.clone(), once.clone()]);
    let found = entries(&reaching).unwrap();
    reaching[28..30].copy_from_slice(&40u16.to_le_bytes());
    assert_eq!(damaged(unpack(&mut &reaching[..], &found[0]).0), WHY);
    assert!(unpack(&mut &reaching[..], &found[1]) == (Ok(()), data));

    // Over the directory.
    let behind = Raw { from: Some(20_000), ..once };
    assert_eq!(damaged(entries(&archive(&[behind]))), WHY);
}

/// The field with numbers of 64 bits.
fn wide(numbers: &[u64]) -> Vec<u8> {
    let mut field = EXTRA_64.to_le_bytes().to_vec();
    field.extend((numbers.len() as u16 * 8).to_le_bytes());
    numbers.iter().for_each(|number| field.extend(number.to_le_bytes()));
    field
}

#[test]
fn numbers_of_64_bits_are_not_believed_either() {
    let file = Raw::stored("a", b"hello");
    let with = |raw: Raw| archive(&[raw]);
    // Only what has no room in the head is in the field, in this order.
    let right = Raw { size: SEE_64, packed: SEE_64, from: Some(SEE_64), extra: wide(&[5, 5, 0]), ..file.clone() };
    assert_eq!(first(&with(right.clone())).unwrap(), b"hello");
    let right = Raw { packed: SEE_64, extra: [b"\x55\x54\x01\x00x".to_vec(), wide(&[5])].concat(), ..file.clone() };
    assert_eq!(first(&with(right)).unwrap(), b"hello");

    let huge = Raw { size: SEE_64, extra: wide(&[u64::MAX]), ..file.clone() };
    let found = entries(&archive(&[huge.clone(), huge])).unwrap();
    // Together they are more than there are numbers for.
    assert_eq!((found[0].size, total_size(&found)), (u64::MAX, u64::MAX));

    let missing = Raw { size: SEE_64, packed: SEE_64, extra: wide(&[5]), ..file.clone() };
    assert_eq!(damaged(entries(&with(missing))), "a length in it is missing");
    assert_eq!(damaged(entries(&with(Raw { size: SEE_64, ..file.clone() }))), "a length in it is missing");
    for (packed, from) in [(u64::MAX, 0), (5, u64::MAX), (u64::MAX - 20, 10), (1 << 40, 0), (5, 1 << 40)] {
        let raw = Raw { packed: SEE_64, from: Some(SEE_64), extra: wide(&[packed, from]), ..file.clone() };
        damaged(entries(&with(raw)));
    }
    // A field that says it is longer than there is.
    let cut = Raw { size: SEE_64, extra: b"\x01\x00\xFF\xFFxxxx".to_vec(), ..file };
    assert_eq!(damaged(entries(&with(cut))), "a length in it is missing");
}

#[test]
fn the_end_is_found_and_not_believed() {
    let files = [Raw::stored("a", b"hello"), Raw::deflated("b", b"hello again")];
    let (body, directory) = without_end(&files);
    let directory_bytes = body.len() as u32 - directory;
    let with = |end: Vec<u8>| [body.clone(), end].concat();
    let right = end(2, directory_bytes, directory, b"");
    assert_eq!(entries(&with(right.clone())).unwrap().len(), 2);

    // In a comment, also one that has something like an end in it, and with
    // other things behind it all.
    let longest = vec![b' '; 65_535];
    let trap = [b"see: ".to_vec(), end(1, 40, 10, b""), b" - that was it".to_vec()].concat();
    let whole_trap = [vec![0; 50], end(1, 1 << 30, 10, b"")].concat();
    for comment in [&b"short"[..], &longest, &trap, &whole_trap] {
        let commented = with(end(2, directory_bytes, directory, comment));
        match entries(&commented) {
            Ok(found) => assert_eq!(found.len(), 2),
            // The last of the two that could be meant counts.
            Err(error) => assert_eq!((error, comment), (ArchiveError::Damaged("its list of contents is not where it says"), &trap[..])),
        }
    }
    let mut more = with(right.clone());
    more.extend([7; 1000]);
    assert_eq!(entries(&more).unwrap().len(), 2);

    // Something between the directory and the end.
    let gap = [body.clone(), vec![0; 100], right.clone()].concat();
    assert_eq!(entries(&gap).unwrap().len(), 2);
    let mut signed = body.clone();
    signed.extend(SIGNATURE.to_le_bytes());
    signed.extend([60, 0]);
    signed.extend([9; 60]);
    let signed_bytes = signed.len() as u32 - directory;
    signed.extend(end(2, signed_bytes, directory, b""));
    assert_eq!(entries(&signed).unwrap().len(), 2);

    for (wrong, why) in [
        (end(3, directory_bytes, directory, b""), "its list of contents is not complete"),
        (end(1, directory_bytes, directory, b""), "its list of contents is not complete"),
        (end(2, directory_bytes - 1, directory, b""), "it ends too early"),
        (end(2, directory_bytes - 1, directory + 1, b""), "its list of contents is not where it says"),
        (end(2, directory_bytes + 1, directory - 1, b""), "its list of contents is not where it says"),
        (end(2, u32::MAX - 1, directory, b""), "its list of contents is missing"),
        (end(2, directory_bytes, u32::MAX - 1, b""), "its list of contents is missing"),
        (Vec::new(), "its list of contents is missing"),
    ] {
        assert_eq!(damaged(entries(&with(wrong))), why);
    }
    for part in [4, 6, 8] {
        let mut parts = right.clone();
        parts[part] = 1;
        assert_eq!(entries(&with(parts)), Err(ArchiveError::SeveralParts));
    }
    assert_eq!(entries(&archive(&[Raw { part: 2, ..files[0].clone() }])), Err(ArchiveError::SeveralParts));
}

/// The last end counts, also if it was cut off. Another one in front of it can
/// name other files than the ones that other programs find, among them the one
/// that has looked for viruses.
#[test]
fn an_end_that_was_cut_off_does_not_uncover_another_one() {
    let hidden = archive(&[Raw::stored("hidden", b"hello")]);
    let (body, directory) = without_end(&[Raw::stored("shown", b"hello")]);
    let directory_bytes = body.len() as u32 - directory;
    let seen = [hidden, body, end(1, directory_bytes, directory, b"comment")].concat();
    assert_eq!(entries(&seen).unwrap()[0].name, "shown");
    for cut in 1..END_BYTES + 7 - 4 {
        assert_eq!(entries(&seen[..seen.len() - cut]), Err(ArchiveError::ENDS), "{cut}");
    }
}

#[test]
fn the_end_with_64_bits_is_not_believed_either() {
    let (body, directory) = without_end(&[Raw::stored("a", b"hello")]);
    let directory_bytes = body.len() as u64 - u64::from(directory);
    let make = |count: u64, bytes: u64, from: u64, record: u64| {
        let mut archive = body.clone();
        archive.extend(END_64.to_le_bytes());
        archive.extend(44u64.to_le_bytes());
        archive.extend([VERSION_64.to_le_bytes(); 2].concat());
        archive.extend([0; 8]);
        archive.extend([count.to_le_bytes(); 2].concat());
        archive.extend(bytes.to_le_bytes());
        archive.extend(from.to_le_bytes());
        archive.extend(LOCATOR.to_le_bytes());
        archive.extend([0; 4]);
        archive.extend(record.to_le_bytes());
        archive.extend(1u32.to_le_bytes());
        archive.extend(end(SEE_64_SHORT, SEE_64, SEE_64, b""));
        archive
    };
    let (place, from) = (body.len() as u64, u64::from(directory));
    assert_eq!(first(&make(1, directory_bytes, from, place)).unwrap(), b"hello");
    // A wrong place is no harm where the right one is known.
    for record in [0, place - 1, place + 1, u64::MAX, u64::MAX - 60] {
        assert_eq!(first(&make(1, directory_bytes, from, record)).unwrap(), b"hello", "{record}");
    }
    for (count, bytes, from) in [
        (u64::MAX, directory_bytes, from),
        (1 << 16 | 1, directory_bytes, from),
        (1, directory_bytes - 1, from),
        (1, u64::MAX, from),
        (1, directory_bytes, u64::MAX),
        (1, u64::MAX, u64::MAX),
        (1, 1 << 63, 1 << 63),
    ] {
        damaged(entries(&make(count, bytes, from, place)));
    }
}

#[test]
fn names_are_read_as_they_were_meant() {
    let name_of = |raw: Raw| entries(&archive(&[raw])).unwrap()[0].name.clone();
    let raw = |name: &[u8]| Raw { name: name.to_vec(), ..Raw::stored("", b"") };
    let utf_8 = "caff\u{e8} \u{65e5}.txt";
    assert_eq!(name_of(Raw { flags: UTF_8, ..raw(utf_8.as_bytes()) }), utf_8);
    // Without the flag, as macOS and zip on Linux do it.
    assert_eq!(name_of(raw(utf_8.as_bytes())), utf_8);
    assert_eq!(name_of(raw(b"caff\x8a \xe1\x9f.txt")), "caff\u{e8} \u{df}\u{192}.txt");
    assert_eq!(name_of(raw(b"a\\b/c")), "a/b/c");

    // The name once more, in UTF-8, if it belongs to this one.
    let extra = |old: &[u8], better: &[u8]| {
        let mut field = EXTRA_NAME.to_le_bytes().to_vec();
        field.extend((better.len() as u16 + 5).to_le_bytes());
        field.push(1);
        field.extend(crc_of(old).to_le_bytes());
        field.extend(better);
        field
    };
    assert_eq!(name_of(Raw { extra: extra(b"caff_", "caff\u{e8}".as_bytes()), ..raw(b"caff_") }), "caff\u{e8}");
    assert_eq!(name_of(Raw { extra: extra(b"other", "caff\u{e8}".as_bytes()), ..raw(b"caff_") }), "caff_");
    assert_eq!(name_of(Raw { extra: extra(b"caff_", b"caff\xe8"), ..raw(b"caff_") }), "caff_");

    let too_long = archive(&[raw(&[b'a'; 5000])]);
    assert!(matches!(entries(&too_long), Err(ArchiveError::Name { why: "it is too long", .. })));
}

#[test]
fn folders_are_told_from_files() {
    let raw = |name: &str| Raw::stored(name, b"");
    let archive = archive(&[
        raw("a/"),
        raw("b\\"),
        Raw { attributes: FOLDER_ATTRIBUTE, ..raw("c") },
        // From Unix, where these bits mean something else.
        Raw { attributes: FOLDER_ATTRIBUTE, made_by: 3 << 8 | VERSION, ..raw("d") },
        Raw { attributes: FOLDER_ATTRIBUTE, ..Raw::stored("e", b"file") },
        raw("./"),
        raw("//"),
    ]);
    let found: Vec<(String, bool)> = entries(&archive).unwrap().into_iter().map(|entry| (entry.name, entry.is_dir)).collect();
    let expected = [("a", true), ("b", true), ("c", true), ("d", false), ("e", false), ("/", true)];
    assert_eq!(found, expected.map(|(name, is_dir)| (name.to_string(), is_dir)));
}

#[test]
fn times_are_those_of_ms_dos() {
    let second_up = |second| Some(Timestamp { second, ..WHEN });
    for (time, back) in [
        (Some(WHEN), Some(WHEN)),
        // In steps of two seconds.
        (second_up(59), second_up(58)),
        (Some(Timestamp { year: 2107, month: 12, day: 31, ..WHEN }), Some(Timestamp { year: 2107, month: 12, day: 31, ..WHEN })),
        (None, Some(Timestamp::EPOCH)),
        (Some(Timestamp { year: 1979, ..WHEN }), Some(Timestamp::EPOCH)),
        (Some(Timestamp { year: 2108, ..WHEN }), Some(Timestamp::EPOCH)),
    ] {
        let (day, of_day) = to_dos(time);
        assert_eq!(from_dos(day, of_day), back, "{time:?}");
    }
    // What is no date: nothing, the thirtieth of February, a minute 60.
    for (day, of_day) in [(0, 0), (40 << 9 | 2 << 5 | 30, 0), (40 << 9 | 1 << 5 | 1, 60 << 5), (40 << 9 | 13 << 5 | 1, 0), (0x21, 0xFFFF)] {
        assert_eq!(from_dos(day, of_day), None);
    }
}

/// A program on DuffOS has a stack of 256 KiB, of which its window takes some.
/// The tables of deflate have to be somewhere else.
#[test]
fn a_small_stack_is_enough() {
    let run = || {
        let data = Numbers::new(4).data(300_000);
        let files: [Given; 3] = [("a", Some(&data)), ("b", None), ("c", Some(&data))];
        assert_holds(&mut &written(&files)[..], &files);
    };
    std::thread::Builder::new().stack_size(160 * 1024).spawn(run).unwrap().join().unwrap();
}

/// Archives made of pieces of real ones, and of nothing.
#[test]
fn whatever_the_bytes_are_there_is_an_answer() {
    let mut numbers = Numbers::new(11);
    let data = numbers.data(3000);
    let whole = archive(&[Raw::stored("a", b"hello"), Raw::deflated("b/c", &data), Raw { comment: vec![b'x'; 40], ..Raw::stored("d", b"") }]);
    let mut read = 0;
    for _ in 0..30_000 {
        let mut mixed = whole.clone();
        for _ in 0..1 + numbers.below(4) {
            let at = numbers.below(mixed.len());
            match numbers.below(5) {
                0 => mixed[at] = numbers.next() as u8,
                1 => mixed[at] = [0, 0xFF][numbers.below(2)],
                2 => {
                    let to = numbers.below(mixed.len());
                    let count = numbers.below(60).min(mixed.len() - at.max(to));
                    mixed.copy_within(at..at + count, to);
                }
                3 => {
                    mixed.drain(at..(at + numbers.below(30)).min(whole.len()).min(mixed.len()));
                }
                _ => {
                    let end = mixed.len();
                    mixed[end.saturating_sub(1 + numbers.below(200))] ^= 1 << numbers.below(8);
                }
            }
        }
        if let Ok(found) = entries(&mixed) {
            read += 1;
            for entry in &found {
                let _ = unpack(&mut &mixed[..], entry);
            }
        }
    }
    assert!((1000..29_000).contains(&read), "{read}");
}
