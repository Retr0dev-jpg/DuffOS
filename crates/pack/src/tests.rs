//! Tests of the package format: the sum against the examples of the
//! standard, a package written and read back, and every way a package can
//! be wrong.

use super::*;

fn hex(sum: &Sum) -> String {
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Reads from a package that is in memory, the way a file is read.
fn from(package: &[u8]) -> impl FnMut(u64, &mut [u8]) -> bool + '_ {
    move |offset, into| {
        let start = offset as usize;
        match package.get(start..start + into.len()) {
            Some(bytes) => {
                into.copy_from_slice(bytes);
                true
            }
            None => false,
        }
    }
}

fn read(package: &[u8]) -> Result<Head, PackError> {
    read_head(package.len() as u64, from(package))
}

/// The head, and every file held against its sum.
fn read_all(package: &[u8]) -> Result<Head, PackError> {
    let head = read(package)?;
    let mut room = [0u8; 7];
    for file in &head.files {
        check_sum(file, from(package), &mut room)?;
    }
    Ok(head)
}

fn clock() -> Description {
    Description {
        id: "clock".into(),
        name: "Clock".into(),
        version: "1.0.0".into(),
        program: "clock.app".into(),
        about: "Shows the time.".into(),
        needs: Vec::new(),
    }
}

const PROGRAM: &[u8] = b"\x7fELF, as far as this test goes";
const NOTES: &[u8] = b"What is new in this version.\n";

fn package() -> Vec<u8> {
    build(&clock(), &[("clock.app", PROGRAM), ("docs/notes.txt", NOTES)]).unwrap()
}

/// A package with one file of the given name, made without any check.
fn with_name(name: &str) -> Vec<u8> {
    let mut package = head(&description_text(&clock()), &[("clock.app", 3, Sha256::of(b"abc")), (name, 1, Sha256::of(b"x"))]);
    package.extend_from_slice(b"abcx");
    package
}

/// A package with this description, made without any check.
fn with_description(text: &str) -> Vec<u8> {
    let mut package = head(text, &[("clock.app", 3, Sha256::of(b"abc"))]);
    package.extend_from_slice(b"abc");
    package
}

#[test]
fn the_sum_is_the_one_of_the_standard() {
    assert_eq!(hex(&Sha256::of(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(hex(&Sha256::of(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(
        hex(&Sha256::of(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    let million = vec![b'a'; 1_000_000];
    assert_eq!(hex(&Sha256::of(&million)), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
}

#[test]
fn the_sum_does_not_depend_on_the_pieces() {
    let data: Vec<u8> = (0..1000u32).map(|number| (number * 7 + 3) as u8).collect();
    let whole = Sha256::of(&data);
    // Every length of the first piece, around the length of a block too.
    for first in 0..=200 {
        let mut sum = Sha256::new();
        sum.update(&data[..first]);
        sum.update(&data[first..]);
        assert_eq!(sum.finish(), whole, "first piece of {first} bytes");
    }
    let mut sum = Sha256::new();
    for byte in &data {
        sum.update(core::slice::from_ref(byte));
    }
    assert_eq!(sum.finish(), whole);
    // Every length up to a few blocks gives a sum, and no two the same.
    let sums: Vec<Sum> = (0..=200).map(|length| Sha256::of(&data[..length])).collect();
    for (index, sum) in sums.iter().enumerate() {
        assert!(!sums[..index].contains(sum), "length {index}");
    }
}

#[test]
fn a_package_is_read_as_it_was_written() {
    let package = package();
    assert!(has_signature(&package));
    let head = read_all(&package).unwrap();
    assert_eq!(head.description, clock());
    assert_eq!(head.files.len(), 2);
    assert_eq!(head.bytes, (PROGRAM.len() + NOTES.len()) as u64);
    assert_eq!(head.program().name, "clock.app");
    let bytes = |file: &File| &package[file.offset as usize..(file.offset + file.size) as usize];
    assert_eq!((head.files[0].name.as_str(), bytes(&head.files[0])), ("clock.app", PROGRAM));
    assert_eq!((head.files[1].name.as_str(), bytes(&head.files[1])), ("docs/notes.txt", NOTES));
    // The last file ends where the package ends.
    assert_eq!(head.files[1].offset + head.files[1].size, package.len() as u64);

    // Without a line about the program, and with a file that is empty.
    let plain = Description {
        about: String::new(),
        ..clock()
    };
    let package = build(&plain, &[("Clock.APP", PROGRAM), ("empty", &[])]).unwrap();
    let head = read_all(&package).unwrap();
    assert_eq!(head.description, plain);
    assert_eq!(head.program().name, "Clock.APP");
    assert_eq!(head.files[1].size, 0);
}

#[test]
fn what_is_no_package_is_told_apart() {
    assert_eq!(read(b""), Err(PackError::NotAPackage("the file is empty")));
    assert_eq!(
        read(b"just some words"),
        Err(PackError::NotAPackage("the file does not start with the signature of a package"))
    );
    assert_eq!(
        read(b"DUFFPKG\n\x01\x00"),
        Err(PackError::NotAPackage("the file ends inside the first lines of a package"))
    );
    assert!(!has_signature(b"DUFFPKG"));
    assert!(!has_signature(b"duffpkg\n and more"));
    // Another version of the format.
    for format in [0, 3] {
        let mut package = package();
        package[8] = format;
        assert_eq!(read(&package), Err(PackError::Format(format.into())));
    }
    // A file that cannot be read.
    assert_eq!(read_head(100, |_, _| false), Err(PackError::Unreadable));
}

#[test]
fn a_package_that_was_cut_or_has_more_is_refused() {
    let package = package();
    // Cut at every length: never a head, and never a panic.
    for length in 0..package.len() {
        let error = read(&package[..length]).unwrap_err();
        assert!(
            matches!(error, PackError::NotAPackage(_) | PackError::Length { .. }),
            "cut to {length} bytes: {error}"
        );
    }
    let mut longer = package.clone();
    longer.push(0);
    assert_eq!(
        read(&longer),
        Err(PackError::Length {
            said: package.len() as u64,
            is: package.len() as u64 + 1
        })
    );
    // A file whose length would wrap the sum of the lengths around.
    let mut huge = head(&description_text(&clock()), &[("clock.app", u64::MAX, [0; 32]), ("more", 2, [0; 32])]);
    huge.extend_from_slice(b"abc");
    assert!(matches!(read(&huge), Err(PackError::Length { .. })));
}

#[test]
fn a_changed_byte_is_found() {
    let package = package();
    let head = read(&package).unwrap();
    let data = head.files[0].offset as usize;
    // In the head: the sum of the head, or something the head is held
    // against before its sum is.
    for at in SIGNATURE.len()..data {
        let mut changed = package.clone();
        changed[at] ^= 0x10;
        assert!(read(&changed).is_err(), "byte {at} of the head");
    }
    let mut changed = package.clone();
    changed[30] ^= 1;
    assert_eq!(read(&changed), Err(PackError::HeadSum));
    // In a file: the head is fine, the sum of the file is not.
    for at in data..package.len() {
        let mut changed = package.clone();
        changed[at] ^= 0x10;
        let name = if at < head.files[1].offset as usize { "clock.app" } else { "docs/notes.txt" };
        assert_eq!(read_all(&changed), Err(PackError::FileSum { name: name.into() }), "byte {at}");
    }
    let said = PackError::FileSum {
        name: "clock.app".into(),
    }
    .to_string();
    assert_eq!(said, "it is damaged: the file clock.app in it does not have the sum that the package names for it");
}

#[test]
fn names_that_lead_elsewhere_are_refused() {
    for (name, why) in [
        ("../escape.txt", "it leads out of the folder of the program"),
        ("docs/../../escape.txt", "it leads out of the folder of the program"),
        ("./notes.txt", "it leads out of the folder of the program"),
        ("..", "it leads out of the folder of the program"),
        ("/System/Apps/notepad.app", "it begins at the top of the volume"),
        ("docs//notes.txt", "a name is empty"),
        ("docs/", "a name is empty"),
        ("", "it is empty"),
        ("..\\escape.txt", "it has a character that a name cannot have"),
        ("C:notes.txt", "it has a character that a name cannot have"),
        ("line\nbreak", "it has a character that a name cannot have"),
        ("what?.txt", "it has a character that a name cannot have"),
        (" notes.txt", "a name begins or ends with a blank, or ends with a dot"),
        ("notes.", "a name begins or ends with a blank, or ends with a dot"),
        ("a/b/c/d/e.txt", "it lies in too many folders"),
    ] {
        assert_eq!(check_name(name), Err(why), "{name:?}");
        let error = read(&with_name(name)).unwrap_err();
        assert_eq!(
            error,
            PackError::Name {
                name: name.into(),
                why
            },
            "{name:?}"
        );
    }
    let long = "x".repeat(MAX_PART_BYTES + 1);
    assert_eq!(check_name(&long), Err("a name is too long"));
    assert_eq!(check_name(&format!("{long}/{long}")), Err("it is too long"));
    // What is fine.
    for name in ["clock.app", "docs/notes.txt", "a/b/c/d.txt", "My notes (2).txt", ".hidden", "caf\u{e9}.txt"] {
        assert_eq!(check_name(name), Ok(()), "{name:?}");
    }
    // A name twice, in any spelling, and a file where a folder is.
    for name in ["clock.app", "CLOCK.APP", "clock.app/inside.txt"] {
        let error = read(&with_name(name)).unwrap_err();
        assert!(matches!(error, PackError::Name { why, .. } if why.starts_with("the package holds that name twice")), "{name:?}: {error}");
    }
    // What the user reads names the file and the reason.
    let said = read(&with_name("../escape.txt")).unwrap_err().to_string();
    assert_eq!(
        said,
        "it holds a file whose name cannot be used (\"../escape.txt\": it leads out of the folder of the program)"
    );
    let said = read(&with_name("line\nbreak")).unwrap_err().to_string();
    assert!(said.contains("\"line?break\""), "{said}");
}

#[test]
fn a_description_that_cannot_be_used_is_refused() {
    let good = description_text(&clock());
    assert_eq!(good, "id = clock\nname = Clock\nversion = 1.0.0\nprogram = clock.app\nabout = Shows the time.\n");
    assert!(read(&with_description(&good)).is_ok());
    // Lines that say nothing, and a key of a later version of the tools.
    assert!(read(&with_description(&format!("# made by hand\n\n{good}made-with = 0.5\n"))).is_ok());
    for (text, why) in [
        ("", "it does not name the id"),
        ("id = clock\nname = Clock\nversion = 1.0.0\n", "it does not name the id"),
        ("id = clock\nname = Clock\nversion = 1.0.0\nprogram = clock.app\nid = other\n", "a key is there twice"),
        ("id = clock\nname = Clock\nversion\nprogram = clock.app\n", "a line of it is not"),
        ("id = Clock\nname = Clock\nversion = 1\nprogram = clock.app\n", "the id of the program"),
        ("id = 1clock\nname = Clock\nversion = 1\nprogram = clock.app\n", "the id of the program"),
        ("id = clock\nname = ..\nversion = 1\nprogram = clock.app\n", "the name of the program cannot be"),
        ("id = clock\nname = A/B\nversion = 1\nprogram = clock.app\n", "the name of the program cannot be"),
        ("id = clock\nname = Clock\nversion = 1 0\nprogram = clock.app\n", "the version is not made"),
        ("id = clock\nname = Clock\nversion = 1\nprogram = clock.txt\n", "the file of the program is not"),
        ("id = clock\nname = Clock\nversion = 1\nprogram = bin/clock.app\n", "the file of the program is not"),
        ("id = clock\nname = Clock\nversion = 1\nprogram = .app\n", "the file of the program is not"),
        ("id = clock\nname = Clock\nversion = 1\nprogram = other.app\n", "the file it names as the program is not in the package"),
        ("id = system\nname = Clock\nversion = 1\nprogram = clock.app\n", "this cannot be the id of a program"),
    ] {
        match read(&with_description(text)) {
            Err(PackError::Description(said)) => assert!(said.starts_with(why), "{text:?}: {said}"),
            other => panic!("{text:?}: {other:?}"),
        }
    }
    let long = format!("id = clock\nname = {}\nversion = 1\nprogram = clock.app\n", "N".repeat(MAX_PROGRAM_NAME_BYTES + 1));
    assert!(matches!(read(&with_description(&long)), Err(PackError::Description(said)) if said.contains("too long")));
    // Not text at all.
    let mut package = head("id = clock\n", &[("clock.app", 3, Sha256::of(b"abc"))]);
    package.extend_from_slice(b"abc");
    let at = FIXED_BYTES;
    package[at] = 0xff;
    // The head was changed, so its sum has to be made again.
    let sum_at = package.len() - 3 - SUM_BYTES;
    let sum = Sha256::of(&package[..sum_at]);
    package[sum_at..sum_at + SUM_BYTES].copy_from_slice(&sum);
    assert_eq!(read(&package), Err(PackError::Description("it is not text")));
    // `build` refuses what `read_head` would.
    let nameless = Description {
        name: String::new(),
        ..clock()
    };
    assert!(matches!(build(&nameless, &[("clock.app", PROGRAM)]), Err(PackError::Description(_))));
    assert!(matches!(build(&clock(), &[("other.app", PROGRAM)]), Err(PackError::Description(_))));
    assert!(matches!(build(&clock(), &[("clock.app", PROGRAM), ("../x", &[])]), Err(PackError::Name { .. })));
}

#[test]
fn the_number_of_files_has_limits() {
    let none = head(&description_text(&clock()), &[]);
    assert_eq!(read(&none), Err(PackError::Files(0)));
    assert_eq!(PackError::Files(0).to_string(), "it holds no files");
    let names: Vec<String> = (0..=MAX_FILES).map(|number| format!("f{number}")).collect();
    let mut files: Vec<(&str, u64, Sum)> = names.iter().map(|name| (name.as_str(), 0, Sha256::of(b""))).collect();
    assert_eq!(read(&head(&description_text(&clock()), &files)), Err(PackError::Files(MAX_FILES as u32 + 1)));
    // As many as there may be.
    files.pop();
    files[0].0 = "clock.app";
    assert_eq!(read(&head(&description_text(&clock()), &files)).unwrap().files.len(), MAX_FILES);
}

#[test]
fn versions_are_put_in_order() {
    use core::cmp::Ordering::{Equal, Greater, Less};
    for (first, second, order) in [
        ("1.0.0", "1.0.0", Equal),
        ("1.0.0", "1.1.0", Less),
        ("1.10.0", "1.9.0", Greater),
        ("2", "1.9.9", Greater),
        ("1.2", "1.2.0", Equal),
        ("1.2", "1.2.1", Less),
        ("1.0.0-a", "1.0.0-b", Less),
        ("1.0.a", "1.0.b", Less),
        ("10", "9", Greater),
        ("1.10-beta", "1.9", Greater),
        ("1.9-beta", "1.10", Less),
        ("0.8.0-beta", "0.8.0", Less),
        ("0.8.0-beta.2", "0.8", Less),
        ("0.8.0-beta", "0.7.9", Greater),
        ("0.8.0", "0.8.0+1", Less),
        ("0.8.0", "0.8.0b", Less),
        ("1.010", "1.10", Equal),
        ("1.99999999999999999999", "1.100000000000000000000", Less),
        ("1.beta", "1.1", Greater),
        ("", "0", Greater),
    ] {
        assert_eq!(compare_versions(first, second), order, "{first} and {second}");
        assert_eq!(compare_versions(second, first), order.reverse(), "{second} and {first}");
    }
}

#[test]
fn versions_can_be_sorted() {
    use core::cmp::Ordering::Greater;
    // Names a sort could trip over: numbers, numbers with something behind
    // them, and no numbers.
    let mut all = Vec::new();
    for first in ["", "0", "00", "1", "9", "10", "010", "1a", "9a", "10a", "0-b", "1-b", "1+b", "a", "-", "+1"] {
        for second in ["", ".0", ".9", ".10", ".9-b", ".b"] {
            all.push(format!("{first}{second}"));
        }
    }
    for a in &all {
        for b in &all {
            assert_eq!(compare_versions(a, b), compare_versions(b, a).reverse(), "{a:?} and {b:?}");
            for c in &all {
                if compare_versions(a, b) != Greater && compare_versions(b, c) != Greater {
                    assert_ne!(compare_versions(a, c), Greater, "{a:?}, {b:?} and {c:?}");
                }
            }
        }
    }
}

#[test]
fn a_version_is_a_word() {
    for version in ["0.6.0", "1", "2.0-beta+7", "123456789012345678901234"] {
        assert!(is_version(version), "{version}");
    }
    for version in ["", " ", ".", "..", "-", "1 0", "1/0", "1\\0", "1_0", "0.6.0\n", "è", "1234567890123456789012345"] {
        assert!(!is_version(version), "{version:?}");
    }
}

#[test]
fn ids_are_small_letters_digits_and_dashes() {
    for id in ["clock", "my-clock", "clock2", "c"] {
        assert!(is_id(id), "{id}");
    }
    for id in ["", "Clock", "2clock", "-clock", "my clock", "my_clock", "clock.app", "a-very-long-name-that-goes-on-and-on"] {
        assert!(!is_id(id), "{id}");
    }
}
