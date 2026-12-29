//! Tests: files as a linker writes them, and files that are damaged in
//! every way the loader has to survive.

use duffos_abi::layout::{HEAP_BASE, IMAGE_BASE, PAGE_SIZE, STACK_TOP, USER_BASE, USER_END};

use super::*;

mod movable;
mod shared;

const R: u32 = 4;
const W: u32 = 2;
const X: u32 = 1;

/// Where the test files keep what their program headers point at.
const BODY_AT: usize = 0x400;

/// One program header of a test file.
#[derive(Clone, Copy)]
struct Part {
    kind: u32,
    flags: u32,
    offset: u64,
    address: u64,
    file_size: u64,
    memory_size: u64,
}

fn load(flags: u32, offset: u64, address: u64, file_size: u64, memory_size: u64) -> Part {
    Part {
        kind: elf::PT_LOAD,
        flags,
        offset,
        address,
        file_size,
        memory_size,
    }
}

/// A note as it lies in a file.
fn note_bytes(name: &[u8], kind: u32, contents: &[u8]) -> Vec<u8> {
    let mut note = Vec::new();
    note.extend_from_slice(&(name.len() as u32).to_le_bytes());
    note.extend_from_slice(&(contents.len() as u32).to_le_bytes());
    note.extend_from_slice(&kind.to_le_bytes());
    note.extend_from_slice(name);
    note.resize(note.len().next_multiple_of(4), 0);
    note.extend_from_slice(contents);
    note.resize(note.len().next_multiple_of(4), 0);
    note
}

/// A test file: the header, the program headers, and from [`BODY_AT`] on
/// the `body`.
fn file_with(entry: u64, parts: &[Part], body: &[u8]) -> Vec<u8> {
    assert!(64 + parts.len() * 56 <= BODY_AT);
    let mut file = vec![0u8; BODY_AT];
    file[..4].copy_from_slice(&elf::MAGIC);
    file[4] = 2;
    file[5] = 1;
    file[6] = 1;
    file[16..18].copy_from_slice(&2u16.to_le_bytes());
    file[18..20].copy_from_slice(&62u16.to_le_bytes());
    file[20..24].copy_from_slice(&1u32.to_le_bytes());
    file[24..32].copy_from_slice(&entry.to_le_bytes());
    file[32..40].copy_from_slice(&64u64.to_le_bytes());
    file[52..54].copy_from_slice(&64u16.to_le_bytes());
    file[54..56].copy_from_slice(&56u16.to_le_bytes());
    file[56..58].copy_from_slice(&(parts.len() as u16).to_le_bytes());
    for (index, part) in parts.iter().enumerate() {
        let at = 64 + index * 56;
        file[at..at + 4].copy_from_slice(&part.kind.to_le_bytes());
        file[at + 4..at + 8].copy_from_slice(&part.flags.to_le_bytes());
        file[at + 8..at + 16].copy_from_slice(&part.offset.to_le_bytes());
        file[at + 16..at + 24].copy_from_slice(&part.address.to_le_bytes());
        file[at + 32..at + 40].copy_from_slice(&part.file_size.to_le_bytes());
        file[at + 40..at + 48].copy_from_slice(&part.memory_size.to_le_bytes());
    }
    file.extend_from_slice(body);
    file
}

/// A sound program as a linker lays it out: code, constants, data with room
/// for more than the file holds, and the note. `change` may spoil the
/// program headers before the file is written.
fn program_with(change: impl FnOnce(&mut Vec<Part>, &mut u64)) -> Vec<u8> {
    program_of(1, change)
}

/// The same, built against another version of the contract.
fn program_of(version: u32, change: impl FnOnce(&mut Vec<Part>, &mut u64)) -> Vec<u8> {
    let text = format!("abi = {version}\nid = test\nname = Test Program\nversion = 1.2\n");
    let note = note_bytes(NOTE_NAME, NOTE_TYPE, text.as_bytes());
    let mut body = vec![0xCCu8; 0x300];
    body.extend_from_slice(&note);
    let at = BODY_AT as u64;
    let mut parts = vec![
        load(R | X, at, IMAGE_BASE + at, 0x100, 0x100),
        load(R, at + 0x100, IMAGE_BASE + 0x1000 + at + 0x100, 0x100, 0x100),
        load(R | W, at + 0x200, IMAGE_BASE + 0x2000 + at + 0x200, 0x100, 0x5000),
        Part {
            kind: elf::PT_NOTE,
            flags: R,
            offset: at + 0x300,
            address: 0,
            file_size: note.len() as u64,
            memory_size: note.len() as u64,
        },
    ];
    let mut entry = IMAGE_BASE + at + 0x10;
    change(&mut parts, &mut entry);
    file_with(entry, &parts, &body)
}

fn program() -> Vec<u8> {
    program_with(|_, _| {})
}

fn error_of(file: &[u8]) -> ExeError {
    parse(file).expect_err("the file should have been refused")
}

#[test]
fn a_sound_program_is_read() {
    let file = program();
    let image = parse(&file).unwrap();
    assert_eq!(image.program.entry, IMAGE_BASE + 0x410);
    let segments = image.program.segments();
    assert_eq!(segments.len(), 3);
    assert_eq!(
        segments[0],
        Segment {
            address: IMAGE_BASE + 0x400,
            memory_size: 0x100,
            file_offset: 0x400,
            file_size: 0x100,
            writable: false,
            executable: true,
            relocated: false,
        }
    );
    assert!(!segments[1].writable && !segments[1].executable);
    assert!(segments[2].writable && !segments[2].executable);
    assert_eq!(segments[2].memory_size, 0x5000);
    assert_eq!(segments[2].file_size, 0x100);
    // The data starts in the middle of a page and ends in the middle of one.
    assert_eq!(segments[2].first_page(), IMAGE_BASE + 0x2000);
    assert_eq!(segments[2].pages(), 6);
    assert_eq!(image.program.pages(), 1 + 1 + 6);
    assert_eq!(image.manifest.get("id"), Some("test"));
    assert_eq!(image.manifest.name(), Some("Test Program"));
    assert_eq!(image.manifest.number("abi"), Some(1));
    assert!(has_signature(&file));
}

/// A program whose data comes in two parts, as a linker writes them: first
/// what only had to be writable while the program was relocated, then the
/// rest. `covered` is what the linker says of the first part.
fn program_with_relocated_data(covered: (u64, u64)) -> Vec<u8> {
    program_with(|parts, _| {
        let at = BODY_AT as u64;
        parts.push(load(R | W, at + 0x200, IMAGE_BASE + 0x8000 + at + 0x200, 0x100, 0xA00));
        parts.push(Part {
            kind: elf::PT_GNU_RELRO,
            flags: R,
            offset: at + 0x200,
            address: covered.0,
            file_size: 0x100,
            memory_size: covered.1,
        });
    })
}

#[test]
fn what_was_writable_only_to_be_relocated_is_not_writable() {
    let start = IMAGE_BASE + 0x8000 + 0x600;
    let image_of = |covered| {
        let file = program_with_relocated_data(covered);
        let image = parse(&file).unwrap();
        (image.program.segments()[2].writable, image.program.segments()[3].writable)
    };
    // The linker's own layout: the mark covers the part exactly.
    assert_eq!(image_of((start, 0xA00)), (true, false));
    // A mark that covers more covers the part as well.
    assert_eq!(image_of((start - 0x600, 0x1000)), (true, false));
    // A part that is covered only at its beginning or at its end stays
    // writable: the rest of it has to be.
    assert_eq!(image_of((start, 0x9FF)), (true, true));
    assert_eq!(image_of((start + 1, 0xA00)), (true, true));
    // Addresses that do not fit into a number mark nothing.
    assert_eq!(image_of((start, u64::MAX)), (true, true));
    // The mark is about data: it never makes the other parts writable, and
    // code stays what it was.
    let file = program_with_relocated_data((IMAGE_BASE, 0x10_0000));
    let image = parse(&file).unwrap();
    assert!(image.program.segments().iter().all(|segment| !segment.writable));
    assert!(image.program.segments()[0].executable);
}

#[test]
fn what_build_writes_is_read_back() {
    let code = [0x90u8, 0x90, 0xEB, 0xFE];
    let mut file = vec![0xAAu8; BUILT_HEADER_BYTES + 64];
    let length = build(&code, "abi = 1\nname = self-test\n", &mut file).unwrap();
    assert_eq!(length, BUILT_HEADER_BYTES + code.len());
    let image = parse(&file[..length]).unwrap();
    assert_eq!(image.program.entry, IMAGE_BASE);
    assert_eq!(image.program.segments().len(), 1);
    let segment = image.program.segments()[0];
    assert!(segment.executable && !segment.writable);
    assert_eq!(&file[segment.file_offset..segment.file_offset + segment.file_size], &code);
    assert_eq!(image.manifest.name(), Some("self-test"));

    // No room for the file, no code, a manifest that does not fit.
    assert_eq!(build(&code, "abi = 1\n", &mut [0u8; 100]), None);
    assert_eq!(build(&[], "abi = 1\n", &mut file), None);
    let long = "x".repeat(BUILT_HEADER_BYTES);
    assert_eq!(build(&code, &long, &mut file), None);
}

#[test]
fn a_file_cut_short_anywhere_is_refused() {
    let file = program();
    for length in 0..file.len() {
        assert!(parse(&file[..length]).is_err(), "accepted when cut to {length} bytes");
    }
    assert_eq!(error_of(&[]), ExeError::NotElf);
    assert_eq!(error_of(&file[..10]), ExeError::Truncated("its header is complete"));
    assert_eq!(error_of(&file[..100]), ExeError::Truncated("its program headers end"));
    // The code is there, the data is not.
    assert_eq!(error_of(&file[..0x580]), ExeError::Truncated("one of the parts to load ends"));
    assert_eq!(error_of(&file[..0x710]), ExeError::Truncated("its notes end"));
}

#[test]
fn a_text_file_with_the_name_of_a_program_is_refused() {
    assert_eq!(error_of(b"hello\n"), ExeError::NotElf);
    assert!(!has_signature(b"hello\n"));
    assert!(!has_signature(b"\x7fEL"));
    assert_eq!(error_of(b"MZ\x90\x00 this is a program for another system"), ExeError::NotElf);
    let words = alloc_string(&ExeError::NotElf);
    assert_eq!(words, "the file does not start with the signature of an executable");
}

fn alloc_string(error: &ExeError) -> String {
    format!("{error}")
}

#[test]
fn other_kinds_of_elf_files_are_refused() {
    let sound = program();
    let with = |offset: usize, bytes: &[u8]| {
        let mut file = sound.clone();
        file[offset..offset + bytes.len()].copy_from_slice(bytes);
        file
    };
    assert_eq!(error_of(&with(4, &[1])), ExeError::WrongKind("not a 64-bit executable"));
    assert!(matches!(error_of(&with(5, &[2])), ExeError::WrongKind(_)));
    // ARM64 instead of x86_64.
    assert_eq!(error_of(&with(18, &183u16.to_le_bytes())), ExeError::WrongKind("made for another kind of processor"));
    // A shared object, which is also what a program is that can run anywhere. This one says so
    // and has its parts where they can only be if it is linked to its address.
    assert!(matches!(error_of(&with(16, &3u16.to_le_bytes())), ExeError::OutsideUserSpace { .. }));
    // An object file.
    assert_eq!(error_of(&with(16, &1u16.to_le_bytes())), ExeError::WrongKind("not a program but a part of one"));
    assert!(matches!(error_of(&with(6, &[9])), ExeError::BadHeader(_)));
    assert!(matches!(error_of(&with(52, &32u16.to_le_bytes())), ExeError::BadHeader(_)));
    assert!(matches!(error_of(&with(54, &32u16.to_le_bytes())), ExeError::BadHeader(_)));
    assert_eq!(error_of(&with(56, &0u16.to_le_bytes())), ExeError::NothingToLoad);
    assert!(matches!(error_of(&with(56, &999u16.to_le_bytes())), ExeError::BadHeader(_)));
    // Program headers that would start inside the file header, or far away.
    assert!(matches!(error_of(&with(32, &8u64.to_le_bytes())), ExeError::Truncated(_)));
    assert!(matches!(error_of(&with(32, &u64::MAX.to_le_bytes())), ExeError::Truncated(_)));
}

#[test]
fn sizes_that_lie_are_refused() {
    // More in the file than in memory.
    let file = program_with(|parts, _| parts[0].memory_size = 0x80);
    assert!(matches!(error_of(&file), ExeError::BadHeader(_)));
    // A part that starts after the end of the file, or reaches beyond it.
    let file = program_with(|parts, _| parts[1].offset = 0x10_0000);
    assert!(matches!(error_of(&file), ExeError::Truncated(_)));
    let file = program_with(|parts, _| parts[1].file_size = 0x10_0000);
    assert!(matches!(error_of(&file), ExeError::Truncated(_)));
    // Numbers that wrap around.
    let file = program_with(|parts, _| parts[1].offset = u64::MAX - 0x10);
    assert!(matches!(error_of(&file), ExeError::Truncated(_)));
    let file = program_with(|parts, _| {
        parts[2].address = u64::MAX - 0x1000;
        parts[2].memory_size = 0x5000;
    });
    assert!(matches!(error_of(&file), ExeError::OutsideUserSpace { .. }));
    // An image of terabytes.
    let file = program_with(|parts, _| parts[2].memory_size = HEAP_BASE - IMAGE_BASE - 0x1_0000);
    assert_eq!(error_of(&file), ExeError::TooLarge);
    // A part that nobody could use.
    let file = program_with(|parts, _| parts[1].flags = 0);
    assert!(matches!(error_of(&file), ExeError::BadHeader(_)));
}

#[test]
fn parts_outside_the_memory_of_a_program_are_refused() {
    let moved = |address: u64| program_with(|parts, _| parts[1].address = address);
    for address in [
        0,
        0x1000,
        0x40_0000,
        USER_BASE - PAGE_SIZE,
        // The memory a program asks for while it runs, and its stack.
        HEAP_BASE,
        STACK_TOP - PAGE_SIZE,
        USER_END - PAGE_SIZE,
        USER_END,
        // The kernel: its heap and its stacks.
        0xFFFF_8000_0000_0000,
        0xFFFF_9000_0000_0000,
        u64::MAX - 0x200,
    ] {
        assert_eq!(error_of(&moved(address)), ExeError::OutsideUserSpace { address }, "{address:#x}");
    }
    // The last byte before the first page that is not the image's any more.
    let file = program_with(|parts, _| {
        parts[2].address = HEAP_BASE - 0x1000;
        parts[2].memory_size = 0x1001;
    });
    assert!(matches!(error_of(&file), ExeError::OutsideUserSpace { .. }));
    let file = program_with(|parts, _| {
        parts[2].address = HEAP_BASE - 0x1000;
        parts[2].memory_size = 0x1000;
    });
    assert!(parse(&file).is_ok());
}

#[test]
fn parts_that_overlap_are_refused() {
    // The same address twice.
    let file = program_with(|parts, _| parts[1].address = parts[0].address);
    assert!(matches!(error_of(&file), ExeError::Overlap { .. }));
    // Another address on the same page: one of the two would get the rights
    // of the other.
    let file = program_with(|parts, _| parts[1].address = parts[0].address + 0x800);
    assert!(matches!(error_of(&file), ExeError::Overlap { .. }));
    // The data grows into the page of the constants above it.
    let file = program_with(|parts, _| {
        parts[1].address = IMAGE_BASE + 0x8000;
        parts[2].memory_size = 0x6000;
    });
    assert!(matches!(error_of(&file), ExeError::Overlap { .. }));
    // Right up to that page is fine.
    let file = program_with(|parts, _| {
        parts[1].address = IMAGE_BASE + 0x8000;
        parts[2].memory_size = 0x5A00;
    });
    assert!(parse(&file).is_ok());
}

#[test]
fn a_part_that_is_writable_and_executable_is_refused() {
    let file = program_with(|parts, _| parts[0].flags = R | W | X);
    assert_eq!(error_of(&file), ExeError::WritableAndExecutable { address: IMAGE_BASE + 0x400 });
    let file = program_with(|parts, _| parts[2].flags = W | X);
    assert!(matches!(error_of(&file), ExeError::WritableAndExecutable { .. }));
}

#[test]
fn execution_must_start_inside_the_code() {
    for entry in [
        0,
        IMAGE_BASE,
        // One byte after the code, in the constants, in the data.
        IMAGE_BASE + 0x500,
        IMAGE_BASE + 0x1510,
        IMAGE_BASE + 0x2610,
        0xFFFF_8000_0000_0000,
    ] {
        let file = program_with(|_, start| *start = entry);
        assert_eq!(error_of(&file), ExeError::BadEntry { address: entry });
    }
    let file = program_with(|_, start| *start = IMAGE_BASE + 0x4FF);
    assert!(parse(&file).is_ok());
}

#[test]
fn what_duffos_does_not_have_is_named() {
    for (kind, word) in [(elf::PT_INTERP, "another program"), (elf::PT_DYNAMIC, "libraries"), (elf::PT_TLS, "thread")] {
        let file = program_with(|parts, _| {
            parts.push(Part {
                kind,
                flags: R,
                offset: 0x400,
                address: 0,
                file_size: 0x10,
                memory_size: 0x10,
            })
        });
        match error_of(&file) {
            ExeError::Needs(what) => assert!(what.contains(word), "{what}"),
            other => panic!("{other:?}"),
        }
    }
    // Headers of other kinds, as linkers add them, are passed over.
    let file = program_with(|parts, _| {
        for kind in [6, 0x6474_E550, 0x6474_E551, 0x6474_E552] {
            parts.push(Part {
                kind,
                flags: R | W | X,
                offset: u64::MAX,
                address: 0,
                file_size: u64::MAX,
                memory_size: u64::MAX,
            });
        }
    });
    assert!(parse(&file).is_ok());
}

#[test]
fn more_parts_than_can_be_loaded_are_refused() {
    let many = |count: u64| {
        program_with(|parts, _| {
            for index in 0..count {
                parts.push(load(R, 0x400, IMAGE_BASE + 0x10_0000 + index * 0x1000, 0x10, 0x10));
            }
        })
    };
    assert!(parse(&many(MAX_SEGMENTS as u64 - 3)).is_ok());
    assert_eq!(error_of(&many(MAX_SEGMENTS as u64 - 2)), ExeError::TooManySegments);
    // Parts that take no memory do not count.
    let file = program_with(|parts, _| {
        for _ in 0..8 {
            parts.push(load(R, 0x400, 0, 0, 0));
        }
    });
    assert!(parse(&file).is_ok());
    let file = program_with(|parts, _| parts.retain(|part| part.kind != elf::PT_LOAD));
    assert_eq!(error_of(&file), ExeError::NothingToLoad);
}

/// A program whose note is `note`, as it lies in the file.
fn program_with_note(note: &[u8]) -> Vec<u8> {
    let mut body = vec![0xCCu8; 0x100];
    body.extend_from_slice(note);
    let parts = [
        load(R | X, 0x400, IMAGE_BASE + 0x400, 0x100, 0x100),
        Part {
            kind: elf::PT_NOTE,
            flags: R,
            offset: 0x500,
            address: 0,
            file_size: note.len() as u64,
            memory_size: note.len() as u64,
        },
    ];
    file_with(IMAGE_BASE + 0x400, &parts, &body)
}

#[test]
fn the_note_decides_whether_it_is_a_duffos_program() {
    // An ELF file for x86_64 without the note: a program of another system.
    let file = program_with(|parts, _| parts.retain(|part| part.kind != elf::PT_NOTE));
    assert_eq!(error_of(&file), ExeError::NoNote);
    // Notes of others, and the right name with another type.
    let mut notes = note_bytes(b"GNU\0", 3, &[1, 2, 3, 4, 5]);
    notes.extend(note_bytes(NOTE_NAME, 7, b"abi = 1\n"));
    assert_eq!(error_of(&program_with_note(&notes)), ExeError::NoNote);
    // The note of DuffOS behind another one.
    notes.extend(note_bytes(NOTE_NAME, NOTE_TYPE, b"abi = 1\nname = Late\n"));
    assert_eq!(parse(&program_with_note(&notes)).unwrap().manifest.name(), Some("Late"));
    // An empty note area.
    assert_eq!(error_of(&program_with_note(&[])), ExeError::NoNote);
}

#[test]
fn a_damaged_note_is_refused() {
    let sound = note_bytes(NOTE_NAME, NOTE_TYPE, b"abi = 1\n");
    assert!(parse(&program_with_note(&sound)).is_ok());
    // Lengths that reach beyond the notes.
    let mut note = sound.clone();
    note[4..8].copy_from_slice(&1000u32.to_le_bytes());
    assert!(matches!(error_of(&program_with_note(&note)), ExeError::BadNote(_)));
    let mut note = sound.clone();
    note[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(error_of(&program_with_note(&note)), ExeError::BadNote(_)));
    let mut note = sound.clone();
    note[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(error_of(&program_with_note(&note)), ExeError::BadNote(_)));
    // Text that is not text.
    let note = note_bytes(NOTE_NAME, NOTE_TYPE, &[b'a', 0xFF, 0xFE, b'\n']);
    assert_eq!(error_of(&program_with_note(&note)), ExeError::BadNote("its text is not valid UTF-8"));
    // No version of the contract, or one that is not a number.
    for text in ["", "name = Nameless\n", "abi = one\n", "abi =\n", "abi = -1\n"] {
        let note = note_bytes(NOTE_NAME, NOTE_TYPE, text.as_bytes());
        assert!(matches!(error_of(&program_with_note(&note)), ExeError::BadNote(_)), "{text:?}");
    }
}

#[test]
fn programs_of_every_version_the_system_keeps_are_taken() {
    let of_version = |version: u32| {
        let text = format!("abi = {version}\nname = Of Its Time\n");
        program_with_note(&note_bytes(NOTE_NAME, NOTE_TYPE, text.as_bytes()))
    };
    for version in ABI_OLDEST..=ABI_VERSION {
        assert_eq!(parse(&of_version(version)).unwrap().manifest.number("abi"), Some(version));
    }
    // The first one was version 1, and whatever ran then is to run now.
    assert_eq!(ABI_OLDEST, 1);

    // One that asks for something this system cannot have yet, and one that
    // never was.
    for found in [ABI_VERSION + 1, 4_000_000_000, 0] {
        assert_eq!(error_of(&of_version(found)), ExeError::WrongContract { found });
    }
    assert_eq!(
        ExeError::WrongContract { found: 4711 }.to_string(),
        format!("it was made for a newer DuffOS (system calls of version 4711; this system has {ABI_VERSION})")
    );
    assert_eq!(
        ExeError::WrongContract { found: 0 }.to_string(),
        format!("it was made for version 0 of the system calls, and this system keeps those from {ABI_OLDEST} on")
    );
}

#[test]
fn a_program_of_a_later_system_is_told_as_that_whatever_it_is_made_of() {
    // What it needs, or where it wants to lie, a later system may well
    // have: it is the version that says what is wrong here.
    type Change = fn(&mut Vec<Part>);
    type Told = fn(&ExeError) -> bool;
    fn needs(parts: &mut Vec<Part>, kind: u32) {
        parts.insert(0, Part { kind, ..parts[1] });
    }
    let changes: [(Change, Told); 6] = [
        (|parts| needs(parts, elf::PT_TLS), |error| matches!(error, ExeError::Needs(_))),
        (|parts| needs(parts, elf::PT_DYNAMIC), |error| matches!(error, ExeError::Needs(_))),
        (|parts| parts[1].address = HEAP_BASE, |error| matches!(error, ExeError::OutsideUserSpace { .. })),
        (|parts| parts[2].flags = W | X, |error| matches!(error, ExeError::WritableAndExecutable { .. })),
        (|parts| parts[2].memory_size = 2 * MAX_IMAGE_BYTES, |error| *error == ExeError::TooLarge),
        (|parts| parts[0].flags = R, |error| matches!(error, ExeError::BadEntry { .. })),
    ];
    for (index, (change, told)) in changes.into_iter().enumerate() {
        let error_with = |version: u32| error_of(&program_of(version, |parts, _| change(parts)));
        let later = ABI_VERSION + 1;
        assert_eq!(error_with(later), ExeError::WrongContract { found: later }, "change {index}");
        // One that was made for this system, or for none there ever was, is
        // told what is the matter with it.
        for version in [ABI_VERSION, ABI_OLDEST, 0] {
            let error = error_with(version);
            assert!(told(&error), "change {index}, version {version}: {error:?}");
        }
    }
}

#[test]
fn the_manifest_is_read_line_by_line() {
    let manifest = Manifest::new(
        "# what this program is\n\
         abi = 1\n\
         \n\
         Name =  Text Editor  \n\
         id=editor\n\
         this line says nothing\n\
         = no key\n\
         name = Second Name\n\
         opens = .txt, .log\r\n\
         empty =\n",
    );
    assert_eq!(manifest.get("abi"), Some("1"));
    assert_eq!(manifest.get("name"), Some("Text Editor"));
    assert_eq!(manifest.get("NAME"), Some("Text Editor"));
    assert_eq!(manifest.get("id"), Some("editor"));
    assert_eq!(manifest.get("opens"), Some(".txt, .log"));
    assert_eq!(manifest.get("empty"), Some(""));
    assert_eq!(manifest.get("missing"), None);
    assert_eq!(manifest.number("abi"), Some(1));
    assert_eq!(manifest.number("name"), None);
    assert_eq!(manifest.entries().count(), 6);
    assert_eq!(manifest.name(), Some("Text Editor"));
    assert_eq!(Manifest::new("id = clock\n").name(), Some("clock"));
    assert_eq!(Manifest::new("name =\n").name(), None);
}

#[test]
fn a_program_is_opened_in_its_window_or_in_that_of_a_prompt() {
    let where_to = |note: &str| (Manifest::new(note).is_for_the_prompt(), Manifest::new(note).is_for_the_menu());
    assert_eq!(where_to("id = clock\nwindow = 320x170\n"), (false, true));
    assert_eq!(where_to("id = lua\nprompt = yes\n"), (true, true));
    assert_eq!(where_to("id = lua\nprompt = Yes\n"), (true, true));
    // Its own window goes first.
    assert_eq!(where_to("id = both\nprompt = yes\nwindow = 320x170\n"), (false, true));
    assert_eq!(where_to("id = curl\n"), (false, false));
    assert_eq!(where_to("id = curl\nprompt = no\n"), (false, false));
}

/// A small generator of numbers that look random and are the same in every
/// run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// What must hold for everything [`parse`] lets through.
fn check_image(file: &[u8], image: &Image<'_>) {
    assert!(!image.program.segments().is_empty());
    let (start, end) = if image.program.is_movable() { (0, MAX_IMAGE_BYTES) } else { (USER_BASE, HEAP_BASE) };
    let mut starts_in_code = false;
    for (index, segment) in image.program.segments().iter().enumerate() {
        assert!(segment.address >= start);
        assert!(segment.address + segment.memory_size <= end);
        assert!(segment.memory_size > 0);
        assert!(segment.file_size as u64 <= segment.memory_size);
        assert!(segment.file_offset + segment.file_size <= file.len());
        assert!(!(segment.writable && segment.executable));
        for other in &image.program.segments()[..index] {
            assert!(segment.first_page() >= other.end_page() || other.first_page() >= segment.end_page());
        }
        starts_in_code |= segment.executable
            && image.program.entry >= segment.address
            && image.program.entry < segment.address + segment.memory_size;
    }
    assert!(starts_in_code);
    assert!(image.program.pages() * PAGE_SIZE <= MAX_IMAGE_BYTES);
    assert!(image.manifest.number("abi").is_some_and(|version| (ABI_OLDEST..=ABI_VERSION).contains(&version)));
}

#[test]
fn damaged_files_never_get_past_the_checks() {
    let sound = program();
    let mut numbers = Numbers(0x2545_F491_4F6C_DD1D);
    let mut accepted = 0;
    for round in 0..200_000 {
        let mut file = sound.clone();
        // A few bytes of the headers and of the note are changed: to any
        // value, or to one of those that sit at the edges.
        for _ in 0..1 + round % 4 {
            let random = numbers.next();
            let place = match random % 3 {
                0 => (random >> 8) as usize % 64,
                1 => 64 + (random >> 8) as usize % (4 * 56),
                _ => 0x700 + (random >> 8) as usize % (file.len() - 0x700),
            };
            file[place] = match (random >> 40) % 6 {
                0 => 0,
                1 => 0xFF,
                2 => 0x80,
                3 => 0x7F,
                _ => (random >> 48) as u8,
            };
        }
        if round % 7 == 0 {
            let length = numbers.next() as usize % (file.len() + 1);
            file.truncate(length);
        }
        if let Ok(image) = parse(&file) {
            check_image(&file, &image);
            accepted += 1;
        }
    }
    // Most changes hit a byte that does not matter, or keep the file sound.
    assert!(accepted > 1000, "only {accepted} of the files were accepted");
}

#[test]
fn every_single_byte_of_the_headers_can_be_anything() {
    let sound = program();
    for place in 0..64 + 4 * 56 {
        for value in [0u8, 1, 2, 0x7F, 0x80, 0xFE, 0xFF] {
            let mut file = sound.clone();
            file[place] = value;
            if let Ok(image) = parse(&file) {
                check_image(&file, &image);
            }
        }
    }
}

/// Reads the note of a file the way a program reads it from the disk, part
/// by part. Returns what was found and how many bytes were asked for.
fn note_of(file: &[u8], room: &mut [u8]) -> (Result<String, NoteError>, usize) {
    let mut asked = 0;
    let found = read_note(
        file.len() as u64,
        |offset, into| {
            asked += into.len();
            let part = usize::try_from(offset)
                .ok()
                .and_then(|start| Some(start..start.checked_add(into.len())?))
                .and_then(|range| file.get(range));
            match part {
                Some(bytes) => {
                    into.copy_from_slice(bytes);
                    true
                }
                None => false,
            }
        },
        room,
    )
    .map(|manifest| manifest.text().to_string());
    (found, asked)
}

#[test]
fn the_note_is_read_without_the_rest_of_the_file() {
    let file = program();
    let mut room = [0u8; MAX_NOTE_BYTES];
    let (text, asked) = note_of(&file, &mut room);
    assert_eq!(text.unwrap(), parse(&file).unwrap().manifest.text());
    // The header, the table of the parts, the notes: far less than the file.
    assert!(asked < 0x200, "{asked} bytes were asked for");
    assert!(file.len() > 0x700);

    // What `build` writes is read back.
    let mut built = vec![0u8; BUILT_HEADER_BYTES + 64];
    let length = build(&[0x90, 0xEB, 0xFE], "abi = 1\nname = self-test\n", &mut built).unwrap();
    let (text, _) = note_of(&built[..length], &mut room);
    assert_eq!(text.unwrap(), "abi = 1\nname = self-test\n");

    // The note of DuffOS behind the notes of others.
    let mut notes = note_bytes(b"GNU\0", 3, &[1, 2, 3, 4, 5]);
    notes.extend(note_bytes(NOTE_NAME, NOTE_TYPE, b"abi = 1\nname = Late\nicon = notepad\n"));
    let (text, _) = note_of(&program_with_note(&notes), &mut room);
    assert_eq!(Manifest::new(&text.unwrap()).get("icon"), Some("notepad"));

    // Room for exactly the notes is enough; less is not.
    let (text, _) = note_of(&program_with_note(&notes), &mut room[..notes.len()]);
    assert!(text.is_ok());
    let (text, _) = note_of(&program_with_note(&notes), &mut room[..notes.len() - 1]);
    assert_eq!(text, Err(NoteError::NotAProgram(ExeError::BadNote("it is longer than a note may be"))));
}

#[test]
fn what_carries_no_note_is_told_apart_from_what_cannot_be_read() {
    let mut room = [0u8; MAX_NOTE_BYTES];
    // A text file, an empty file, a program of another system.
    for (file, error) in [
        (b"hello\n".to_vec(), ExeError::NotElf),
        (Vec::new(), ExeError::NotElf),
        (program_with(|parts, _| parts.retain(|part| part.kind != elf::PT_NOTE)), ExeError::NoNote),
        (program_with_note(&note_bytes(b"GNU\0", 3, &[1, 2, 3])), ExeError::NoNote),
        (program()[..40].to_vec(), ExeError::Truncated("its header is complete")),
        (program()[..100].to_vec(), ExeError::Truncated("its program headers end")),
        (program()[..0x710].to_vec(), ExeError::Truncated("its notes end")),
    ] {
        assert_eq!(note_of(&file, &mut room).0, Err(NoteError::NotAProgram(error)), "{} bytes", file.len());
    }
    assert_eq!(
        NoteError::NotAProgram(ExeError::NotElf).to_string(),
        "it is not a DuffOS program: the file does not start with the signature of an executable"
    );

    // A file that cannot be read at all, and one that fails further in.
    let file = program();
    assert_eq!(read_note(file.len() as u64, |_, _| false, &mut room), Err(NoteError::Unreadable));
    let mut reads = 0;
    let found = read_note(
        file.len() as u64,
        |offset, into| {
            reads += 1;
            let start = offset as usize;
            into.copy_from_slice(&file[start..start + into.len()]);
            reads < 3
        },
        &mut room,
    );
    assert_eq!(found, Err(NoteError::Unreadable));
    assert_eq!(NoteError::Unreadable.to_string(), "the file cannot be read");
}

#[test]
fn notes_that_are_longer_than_notes_may_be_are_refused_both_ways() {
    let mut room = vec![0u8; 2 * MAX_NOTE_BYTES];
    // As long as a note may be: read both ways.
    let text = format!("abi = 1\nname = Long\nicon = {}\n", "x".repeat(3900));
    let notes = note_bytes(NOTE_NAME, NOTE_TYPE, text.as_bytes());
    assert!(notes.len() <= MAX_NOTE_BYTES);
    let file = program_with_note(&notes);
    assert_eq!(parse(&file).unwrap().manifest.name(), Some("Long"));
    assert_eq!(note_of(&file, &mut room).0.unwrap(), text);
    // Longer: no program, whoever reads it.
    let text = format!("abi = 1\nname = Long\nicon = {}\n", "x".repeat(MAX_NOTE_BYTES));
    let file = program_with_note(&note_bytes(NOTE_NAME, NOTE_TYPE, text.as_bytes()));
    let error = ExeError::BadNote("it is longer than a note may be");
    assert_eq!(error_of(&file), error);
    assert_eq!(note_of(&file, &mut room).0, Err(NoteError::NotAProgram(error)));
}

#[test]
fn a_damaged_file_never_gives_another_note_than_the_whole_reader_finds() {
    let sound = program();
    let mut room = [0u8; MAX_NOTE_BYTES];
    let mut numbers = Numbers(0x2545_F491_4F6C_DD1D);
    for round in 0..20_000 {
        let mut file = sound.clone();
        for _ in 0..1 + round % 3 {
            // The headers and the notes are what this reader looks at.
            let place = match numbers.next() % 3 {
                0 => numbers.next() as usize % (64 + 4 * 56),
                1 => 0x700 + numbers.next() as usize % (file.len() - 0x700),
                _ => numbers.next() as usize % file.len(),
            };
            file[place] = (numbers.next() >> 48) as u8;
        }
        if round % 5 == 0 {
            let length = numbers.next() as usize % (file.len() + 1);
            file.truncate(length);
        }
        // Whatever the file holds, nothing goes wrong; and a file the whole
        // reader takes has the note this reader finds.
        let (found, _) = note_of(&file, &mut room);
        if let Ok(image) = parse(&file) {
            assert_eq!(found.as_deref(), Ok(image.manifest.text()), "round {round}");
        }
    }
}
