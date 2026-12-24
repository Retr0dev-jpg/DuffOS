//! Tests of programs that can run at any address: what the linker writes, and files that lie
//! about it in every way there is.

use duffos_abi::layout::{IMAGE_BASE, PAGE_SIZE, USER_BASE, USER_END};

use super::*;
use crate::elf::u64_at;

/// The parts of the test program. The first of its bytes are at these places in the file, and
/// at these addresses, counted from its beginning.
const CODE: (u64, u64) = (0x400, 0x400);
const CONSTANTS: (u64, u64) = (0x500, 0x1500);
const TABLES: (u64, u64) = (0x700, 0x2700);
const DATA: (u64, u64) = (0x800, 0x3800);
/// How much the file holds of the constants, and of each of the others.
const CONSTANT_BYTES: u64 = 0x200;
const PART_BYTES: u64 = 0x100;
/// How much memory the data takes.
const DATA_MEMORY: u64 = 0x1800;
/// Where the table is that says what is left to be done, and room for how much of it.
const DYNAMIC_AT: u64 = 0x900;
const DYNAMIC_ROOM: u64 = 0x200;
const NOTE_AT: u64 = 0xB00;
/// Where the two lists are among the constants: 8 entries of the one, 40 of the other.
const FULL: (u64, u64) = CONSTANTS;
const FULL_ROOM: u64 = 8 * 24;
const SHORT: (u64, u64) = (CONSTANTS.0 + FULL_ROOM, CONSTANTS.1 + FULL_ROOM);

const NULL: u64 = 0;
const NEEDED: u64 = 1;
const RELA: u64 = 7;
const RELA_BYTES: u64 = 8;
const RELA_ENTRY: u64 = 9;
const RELA_COUNT: u64 = 0x6FFF_FFF9;
const RELR_BYTES: u64 = 35;
const RELR: u64 = 36;
const RELR_ENTRY: u64 = 37;
const RELATIVE: u64 = 8;

/// A program that can run at any address, as a linker lays it out.
#[derive(Clone)]
struct Movable {
    /// Where an address goes, what is to be done, and the address.
    full: Vec<[u64; 3]>,
    short: Vec<u64>,
    dynamic: Vec<(u64, u64)>,
    parts: Vec<Part>,
}

impl Movable {
    /// One with these lists, and what its linker says of them.
    fn with(full: &[[u64; 3]], short: &[u64]) -> Self {
        let mut dynamic = vec![(0x6FFF_FFFB, 0x0800_0001), (30, 8), (21, 0)];
        if !full.is_empty() {
            let bytes = full.len() as u64 * 24;
            dynamic.extend([(RELA, FULL.1), (RELA_BYTES, bytes), (RELA_ENTRY, 24), (RELA_COUNT, full.len() as u64)]);
        }
        if !short.is_empty() {
            dynamic.extend([(RELR, SHORT.1), (RELR_BYTES, short.len() as u64 * 8), (RELR_ENTRY, 8)]);
        }
        // The tables of symbols, with nothing in them.
        dynamic.extend([(6, 0x100), (11, 24), (5, 0x200), (10, 1), (0x6FFF_FEF5, 0x300), (4, 0x340), (NULL, 0)]);
        let part = |kind, flags, offset, address, bytes| Part {
            kind,
            flags,
            offset,
            address,
            file_size: bytes,
            memory_size: bytes,
        };
        let parts = vec![
            load(R | X, CODE.0, CODE.1, PART_BYTES, PART_BYTES),
            load(R, CONSTANTS.0, CONSTANTS.1, CONSTANT_BYTES, CONSTANT_BYTES),
            load(R | W, TABLES.0, TABLES.1, PART_BYTES, PART_BYTES),
            load(R | W, DATA.0, DATA.1, PART_BYTES, DATA_MEMORY),
            part(elf::PT_GNU_RELRO, R, TABLES.0, TABLES.1, 0x900),
            part(elf::PT_DYNAMIC, R | W, DYNAMIC_AT, 0x2900, DYNAMIC_ROOM),
        ];
        Self { full: full.to_vec(), short: short.to_vec(), dynamic, parts }
    }

    /// One with a few addresses in each of the lists.
    fn sound() -> Self {
        Self::with(
            &[[TABLES.1, RELATIVE, 0x410], [DATA.1 + 1, RELATIVE, 0x1500]],
            &[TABLES.1 + 8, 0b1_0111, DATA.1 + 0x10],
        )
    }

    /// The same with something else in the table of what is left to be done: in the place of
    /// the entry that has this tag, or in front of the end.
    fn saying(mut self, tag: u64, value: u64) -> Self {
        match self.dynamic.iter_mut().find(|(other, _)| *other == tag) {
            Some(entry) => entry.1 = value,
            None => self.dynamic.insert(self.dynamic.len() - 1, (tag, value)),
        }
        self
    }

    /// The same without the entries that have this tag.
    fn not_saying(mut self, tag: u64) -> Self {
        self.dynamic.retain(|(other, _)| *other != tag);
        self
    }

    fn file(&self) -> Vec<u8> {
        self.file_that_says("abi = 1\nid = test\nname = Anywhere\n", CODE.1 + 0x10)
    }

    /// The file with this in its note, which starts there.
    fn file_that_says(&self, note: &str, entry: u64) -> Vec<u8> {
        let note = note_bytes(NOTE_NAME, NOTE_TYPE, note.as_bytes());
        let mut parts = self.parts.clone();
        parts.push(Part {
            kind: elf::PT_NOTE,
            flags: R,
            offset: NOTE_AT,
            address: 0,
            file_size: note.len() as u64,
            memory_size: note.len() as u64,
        });
        let mut body = vec![0xCCu8; (NOTE_AT as usize) - BODY_AT];
        let mut put = |at: u64, room: u64, numbers: &mut dyn Iterator<Item = u64>| {
            for (index, number) in numbers.enumerate() {
                let place = at + index as u64 * 8;
                assert!(place + 8 <= at + room, "the test program has no room for that much");
                body[place as usize - BODY_AT..][..8].copy_from_slice(&number.to_le_bytes());
            }
        };
        put(FULL.0, FULL_ROOM, &mut self.full.iter().flatten().copied());
        put(SHORT.0, CONSTANT_BYTES - FULL_ROOM, &mut self.short.iter().copied());
        put(DYNAMIC_AT, DYNAMIC_ROOM, &mut self.dynamic.iter().flat_map(|&(tag, value)| [tag, value]));
        // Every address in the parts that are written to: some place in the program.
        put(TABLES.0, PART_BYTES, &mut (0..PART_BYTES / 8).map(|index| 0x1_0000 + index));
        put(DATA.0, PART_BYTES, &mut (0..PART_BYTES / 8).map(|index| 0x2_0000 + index));
        body.extend(note);
        let mut file = file_with(entry, &parts, &body);
        file[16..18].copy_from_slice(&3u16.to_le_bytes());
        file
    }

    /// What comes of loading it.
    fn load(&self, base: u64) -> Result<(Vec<u8>, Program, usize), ExeError> {
        let mut file = self.file();
        let mut program = parse(&file)?.program;
        let count = relocate(&mut file, &mut program, base)?;
        Ok((file, program, count))
    }

    fn error(&self) -> ExeError {
        self.load(IMAGE_BASE).expect_err("the program should have been refused")
    }
}

const DAMAGED: ExeError = ExeError::BadHeader("the list of the addresses that depend on where it is loaded");

#[test]
fn a_program_that_can_run_anywhere_is_read() {
    let file = Movable::sound().file();
    let image = parse(&file).unwrap();
    assert!(image.program.is_movable());
    assert_eq!(image.manifest.name(), Some("Anywhere"));
    // As long as nobody has said where it goes, its addresses count from its beginning.
    assert_eq!(image.program.entry, 0x410);
    assert_eq!(image.program.end(), 0x5000);
    let parts: Vec<_> = image.program.segments().iter().map(|part| (part.address, part.writable, part.executable)).collect();
    // The tables of addresses are read-only once they are right.
    assert_eq!(parts, [(0x400, false, true), (0x1500, false, false), (0x2700, false, false), (0x3800, true, false)]);
    let relocated: Vec<_> = image.program.segments().iter().map(|part| part.relocated).collect();
    assert_eq!(relocated, [false, false, true, true]);
    // One that is linked to its address is not such a program.
    assert!(!parse(&program()).unwrap().program.is_movable());
}

#[test]
fn every_address_is_put_right_and_nothing_else_is_touched() {
    let sound = Movable::sound();
    let (_, program, count) = sound.load(IMAGE_BASE).unwrap();
    assert_eq!(count, 2 + 1 + 3 + 1);
    assert_eq!(program.entry, IMAGE_BASE + 0x410);
    assert_eq!(program.end(), IMAGE_BASE + 0x5000);
    let addresses: Vec<u64> = program.segments().iter().map(|part| part.address - IMAGE_BASE).collect();
    assert_eq!(addresses, [0x400, 0x1500, 0x2700, 0x3800]);
    // It has its place now.
    assert!(!program.is_movable());

    let before = sound.file();
    for base in [IMAGE_BASE, USER_BASE, 0x4123_4567_8000, USER_END - 0x5000] {
        let (after, _, _) = sound.load(base).unwrap();
        let expected = [
            // The long list: what stood in these places before does not matter.
            (TABLES.0, base + 0x410),
            (DATA.0 + 1, base + 0x1500),
            // The short one: a place, and one bit for each of those behind it, of which the
            // first, the second and the fourth hold an address. Then one more place.
            (TABLES.0 + 8, base + 0x1_0001),
            (TABLES.0 + 0x10, base + 0x1_0002),
            (TABLES.0 + 0x18, base + 0x1_0003),
            (TABLES.0 + 0x28, base + 0x1_0005),
            (DATA.0 + 0x10, base + 0x2_0002),
        ];
        for (at, address) in expected {
            assert_eq!(u64_at(&after, at as usize), address, "at {at:#x}, loaded at {base:#x}");
        }
        for at in 0..before.len() {
            let is_expected = expected.iter().any(|&(place, _)| (place..place + 8).contains(&(at as u64)));
            assert!(is_expected || after[at] == before[at], "byte {at:#x} has changed, loaded at {base:#x}");
        }
    }
}

#[test]
fn a_program_goes_only_where_programs_are() {
    let sound = Movable::sound();
    for base in [0, 0x40_0000, USER_BASE - PAGE_SIZE, USER_END - 0x4000, USER_END, 0xFFFF_8000_0000_0000, u64::MAX - 0xFFF] {
        assert_eq!(sound.load(base).unwrap_err(), ExeError::OutsideUserSpace { address: base });
    }
    // Rights go by pages, so a program is moved by whole ones.
    assert!(matches!(sound.load(IMAGE_BASE + 8), Err(ExeError::OutsideUserSpace { .. })));
    // One that is linked to its address stays there, with all that is in it.
    let sound = program();
    let mut file = sound.clone();
    let mut program = parse(&file).unwrap().program;
    assert_eq!(relocate(&mut file, &mut program, 0x4123_4567_8000), Ok(0));
    assert_eq!(program.entry, IMAGE_BASE + 0x410);
    assert_eq!(file, sound);
}

#[test]
fn a_program_without_a_single_address_needs_no_lists() {
    let bare = Movable::with(&[], &[]);
    let (file, _, count) = bare.load(IMAGE_BASE).unwrap();
    assert_eq!((count, file), (0, bare.file()));
    // Lists with nothing in them come to the same.
    let empty = bare.saying(RELR, SHORT.1).saying(RELR_BYTES, 0).saying(RELR_ENTRY, 8);
    assert_eq!(empty.load(IMAGE_BASE).unwrap().2, 0);
}

/// The places a short list names, worked out by its definition: one word after the other, and one bit
/// after the other.
fn places_in(short: &[u64]) -> Vec<u64> {
    let mut places = Vec::new();
    let mut base = 0;
    for &entry in short {
        if entry % 2 == 0 {
            places.push(entry);
            base = entry + 8;
        } else {
            places.extend((1..64).filter(|bit| entry >> bit & 1 == 1).map(|bit| base + (bit - 1) * 8));
            base += 63 * 8;
        }
    }
    places
}

#[test]
fn the_short_list_is_read_as_it_is_meant() {
    let start = DATA.1;
    // The data are 32 addresses long, so an odd entry has room for all of them.
    for short in [
        vec![start],
        vec![start, 1],
        vec![start, 0b11],
        vec![start, (1 << 32) - 1],
        vec![start + 0x40, 0b1010_1011, start + 0x90, 0b1101],
        // An odd entry with nothing in it is what a linker fills a list up with.
        vec![start, 0b101, 1, 1, 1],
        // Places need not be multiples of eight, and may follow in the reach of the last entry.
        vec![start + 2, 0b1001, start + 0x24, 0b111],
    ] {
        let program = Movable::with(&[], &short);
        let (file, _, count) = program.load(IMAGE_BASE).unwrap();
        let before = program.file();
        let places = places_in(&short);
        assert_eq!(count, places.len(), "{short:x?}");
        for &place in &places {
            let at = (place - DATA.1 + DATA.0) as usize;
            assert_eq!(u64_at(&file, at), u64_at(&before, at).wrapping_add(IMAGE_BASE), "{short:x?}: {place:#x}");
        }
        let touched = |at: usize| places.iter().any(|&place| (place - DATA.1 + DATA.0..).take(8).any(|byte| byte == at as u64));
        assert!((0..file.len()).all(|at| file[at] == before[at] || touched(at)), "{short:x?}");
    }
}

#[test]
fn an_address_goes_only_into_the_data_of_the_program() {
    let outside = [
        // Code and constants, which nobody may change.
        CODE.1,
        CONSTANTS.1,
        CONSTANTS.1 + CONSTANT_BYTES - 8,
        // In front of a part, and so close to its end that not all of it fits.
        TABLES.1 - 8,
        TABLES.1 - 2,
        TABLES.1 + PART_BYTES - 6,
        TABLES.1 + PART_BYTES,
        // Memory of the data that the file has nothing of.
        DATA.1 + PART_BYTES,
        DATA.1 + PART_BYTES - 4,
        DATA.1 + DATA_MEMORY - 8,
        // Between the parts, behind them, and where the addresses end.
        0,
        0x3000,
        0x5000,
        0x10_0000,
        IMAGE_BASE,
        0xFFFF_8000_0000_0000,
        u64::MAX - 7,
        u64::MAX - 1,
    ];
    for address in outside {
        let full = Movable::with(&[[address, RELATIVE, 0x410]], &[]);
        assert_eq!(full.error(), ExeError::BadPlace { address }, "{address:#x}");
        let short = Movable::with(&[], &[address]);
        assert_eq!(short.error(), ExeError::BadPlace { address }, "{address:#x}");
    }
    // The last place in a part is one.
    for address in [TABLES.1 + PART_BYTES - 8, DATA.1 + PART_BYTES - 8] {
        assert!(Movable::with(&[[address, RELATIVE, 0x410]], &[address]).load(IMAGE_BASE).is_ok());
    }
    // A bit that leads out of the part, one that leads far away, and many.
    let last = TABLES.1 + PART_BYTES - 8;
    assert_eq!(Movable::with(&[], &[last, 0b11]).error(), ExeError::BadPlace { address: last + 8 });
    assert_eq!(Movable::with(&[], &[last, 1 << 63 | 1]).error(), ExeError::BadPlace { address: last + 63 * 8 });
    assert_eq!(Movable::with(&[], &[last, 1, 1, 0b11]).error(), ExeError::BadPlace { address: last + 8 + 2 * 63 * 8 });
    assert_eq!(
        ExeError::BadPlace { address: 0x3000 }.to_string(),
        "it wants an address written at 0x3000, where it has no data"
    );
}

#[test]
fn a_short_list_in_disorder_is_refused() {
    let start = DATA.1;
    // Bits with nothing in front of them that they could count from.
    assert_eq!(Movable::with(&[], &[1]).error(), DAMAGED);
    assert_eq!(Movable::with(&[], &[0b11, start]).error(), DAMAGED);
    // The same place twice, and one in front of another.
    assert_eq!(Movable::with(&[], &[start, start]).error(), DAMAGED);
    assert_eq!(Movable::with(&[], &[start + 8, start]).error(), DAMAGED);
    assert_eq!(Movable::with(&[], &[start, 0b11, start + 8]).error(), DAMAGED);
    // Two that have bytes in common.
    assert_eq!(Movable::with(&[], &[start, start + 6]).error(), DAMAGED);
    // An entry that would count from behind the end of all numbers.
    assert_eq!(Movable::with(&[], &[start, 1, u64::MAX - 1]).error(), ExeError::BadPlace { address: u64::MAX - 1 });
}

#[test]
fn what_else_a_linker_leaves_to_be_done_is_refused() {
    let needs = |file: &Movable| match file.error() {
        ExeError::Needs(what) => what,
        other => panic!("{other:?}"),
    };
    let sound = Movable::sound();
    let libraries = "libraries that are linked while it starts";
    // A library, names, and the list of functions that are looked up when they are called.
    for (tag, value) in [(NEEDED, 1), (20, 7), (23, 0x1500), (2, 24), (10, 2)] {
        assert_eq!(needs(&sound.clone().saying(tag, value)), libraries, "{tag}");
    }
    // Code that has to be changed, said in both ways.
    let code = "code that is changed while it starts";
    assert_eq!(needs(&sound.clone().saying(22, 0)), code);
    assert_eq!(needs(&sound.clone().saying(30, 4)), code);
    assert_eq!(needs(&sound.clone().saying(30, 0x10)), "memory of its own for each thread");
    // Functions that are to be called before the program, a name for a library, and numbers
    // that nobody has given out.
    for tag in [12, 13, 14, 25, 26, 27, 32, 17, 1000, 0x7FFF_FFFF, u64::MAX, 1 << 63 | RELA, 1 << 32] {
        assert_eq!(needs(&sound.clone().saying(tag, 0)), "something its linker has left to be done while it starts", "{tag}");
    }
    // Other things that can be done to an address, and the same thing with a symbol.
    for kind in [0, 1, 2, 6, 7, 10, 37, 1 << 32 | RELATIVE, 1 << 63 | RELATIVE, u64::MAX] {
        assert_eq!(needs(&Movable::with(&[[DATA.1, kind, 0x410]], &[])), libraries, "{kind}");
    }
}

#[test]
fn lists_that_are_not_where_they_should_be_are_refused() {
    let sound = Movable::sound();
    let cases = [
        // Outside every part, in memory that the file has nothing of, over the end of a part, and
        // with a length for which there are not enough numbers.
        (RELA, 0x9000),
        (RELA, DATA.1 + PART_BYTES),
        (RELA, CONSTANTS.1 + CONSTANT_BYTES - 24),
        (RELA, 0),
        (RELA, IMAGE_BASE + FULL.1),
        (RELA, u64::MAX - 8),
        (RELA_BYTES, 24 * 1000),
        (RELA_BYTES, u64::MAX / 24 * 24),
        (RELR, 0x9000),
        (RELR, u64::MAX - 8),
        (RELR_BYTES, 0x1000),
        (RELR_BYTES, u64::MAX - 7),
        // Not a number of whole entries.
        (RELA_BYTES, 47),
        (RELR_BYTES, 9),
        // Entries of another size.
        (RELA_ENTRY, 0),
        (RELA_ENTRY, 16),
        (RELA_ENTRY, 1 << 32 | 24),
        (RELR_ENTRY, 0),
        (RELR_ENTRY, 16),
        // Another number of them than there are.
        (RELA_COUNT, 0),
        (RELA_COUNT, 1),
        (RELA_COUNT, 3),
        (RELA_COUNT, u64::MAX),
    ];
    for (tag, value) in cases {
        assert_eq!(sound.clone().saying(tag, value).error(), DAMAGED, "{tag} = {value:#x}");
    }
    // Half of what has to be said.
    for tag in [RELA, RELA_BYTES, RELA_ENTRY, RELR, RELR_BYTES, RELR_ENTRY] {
        assert_eq!(sound.clone().not_saying(tag).error(), DAMAGED, "without {tag}");
    }
    // How many there are need not be said, and nothing counts that comes behind the end.
    assert!(sound.clone().not_saying(RELA_COUNT).load(IMAGE_BASE).is_ok());
    let mut more = sound;
    more.dynamic.push((NEEDED, 1));
    assert!(more.load(IMAGE_BASE).is_ok());
}

#[test]
fn the_table_itself_has_to_be_there_once() {
    let sound = Movable::sound();
    let table = sound.parts.iter().position(|part| part.kind == elf::PT_DYNAMIC).unwrap();
    let mut without = sound.clone();
    without.parts.remove(table);
    assert_eq!(without.error(), DAMAGED);
    let mut twice = sound.clone();
    twice.parts.push(sound.parts[table]);
    assert_eq!(twice.error(), DAMAGED);
    // It ends before its last entry, or behind the end of the file.
    let mut short = sound.clone();
    short.parts[table].file_size = 0x40;
    assert_eq!(short.error(), DAMAGED);
    let mut none = sound.clone();
    none.parts[table].file_size = 0;
    assert_eq!(none.error(), DAMAGED);
    for (offset, size) in [(0x10_0000, 0x100), (DYNAMIC_AT, 0x10_0000), (u64::MAX - 8, 0x100), (DYNAMIC_AT, u64::MAX)] {
        let mut outside = sound.clone();
        (outside.parts[table].offset, outside.parts[table].file_size) = (offset, size);
        assert!(matches!(outside.error(), ExeError::Truncated(_)), "{offset:#x}, {size:#x}");
    }
    // A program that is linked to its address has none of it.
    let mut fixed = sound.file();
    fixed[16..18].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(error_of(&fixed), ExeError::Needs("libraries that are linked while it starts"));
}

#[test]
fn the_parts_of_a_program_that_moves_are_looked_at_like_those_of_others() {
    let with = |change: fn(&mut Vec<Part>)| {
        let mut file = Movable::sound();
        change(&mut file.parts);
        file.error()
    };
    let kernel = 0xFFFF_8000_0000_0000;
    assert!(matches!(with(|parts| parts[0].address = 0xFFFF_8000_0000_0000), ExeError::OutsideUserSpace { address } if address == kernel));
    assert!(matches!(with(|parts| parts[0].address = u64::MAX - 0x50), ExeError::OutsideUserSpace { .. }));
    // One that is linked for a place in the memory of a program and says that it can move.
    assert!(matches!(with(|parts| parts[3].address = IMAGE_BASE + 0x3800), ExeError::OutsideUserSpace { .. }));
    // It would take no more memory than others, and there is a hole in it that no place has room for.
    assert_eq!(with(|parts| parts[3].address = MAX_IMAGE_BYTES), ExeError::TooLarge);
    assert_eq!(with(|parts| parts[3].memory_size = MAX_IMAGE_BYTES), ExeError::TooLarge);
    assert_eq!(with(|parts| parts[0].flags = R | W | X), ExeError::WritableAndExecutable { address: 0x400 });
    assert!(matches!(with(|parts| parts[1].address = 0x2100), ExeError::Overlap { .. }));
    assert_eq!(with(|parts| parts[0].flags = R), ExeError::BadEntry { address: 0x410 });
    // The largest one there can be, at the last place there is for it.
    let mut large = Movable::sound();
    large.parts[3].memory_size = MAX_IMAGE_BYTES - DATA.1;
    assert!(large.load(USER_END - MAX_IMAGE_BYTES).is_ok());
}

/// Loads a file that may hold anything. Whatever is wrong with it, nothing may be written but into
/// what it says itself is data, and what comes out must be sound.
fn load_anything(sound: &[u8], file: &mut [u8]) -> bool {
    let before = file.to_vec();
    let Ok(image) = parse(&before) else {
        return false;
    };
    check_image(&before, &image);
    let mut program = image.program;
    let may_change: Vec<_> = program
        .segments()
        .iter()
        .filter(|part| part.relocated)
        .map(|part| part.file_offset..part.file_offset + part.file_size)
        .collect();
    let base = 0x4123_4567_8000;
    let result = relocate(file, &mut program, base);
    assert_eq!(file.len(), before.len());
    for (at, (new, old)) in file.iter().zip(&before).enumerate() {
        assert!(new == old || may_change.iter().any(|part| part.contains(&at)), "byte {at:#x} was written to: {result:?}");
    }
    if result.is_ok() && image.program.is_movable() {
        assert_eq!(program.entry, image.program.entry + base);
        assert!(program.end() <= USER_END && program.segments().iter().all(|part| part.address >= base));
    }
    result.is_ok() && sound.len() == before.len()
}

#[test]
fn whatever_a_file_says_nothing_is_written_outside_its_data() {
    let sound = Movable::sound().file();
    let mut numbers = Numbers(0x9E37_79B9_7F4A_7C15);
    let mut loaded = 0;
    for round in 0..200_000 {
        let mut file = sound.clone();
        for _ in 0..1 + round % 4 {
            let random = numbers.next();
            // The headers, the lists, and the table that says what is left to be done.
            let (from, bytes) = match random % 4 {
                0 => (0, 64 + 7 * 56),
                1 => (FULL.0, FULL_ROOM),
                2 => (SHORT.0, 0x40),
                _ => (DYNAMIC_AT, DYNAMIC_ROOM),
            };
            let place = (from + (random >> 8) % bytes) as usize;
            if random >> 40 & 1 == 0 {
                file[place] = [0, 1, 7, 8, 0x7F, 0x80, 0xF8, 0xFF][(random >> 41) as usize % 8];
            } else {
                // A whole number: near an address of the program, or at the end of all numbers.
                let near = [0, 0x400, 0x1500, 0x2700, 0x2800, 0x3800, 0x3900, 0x5000, u64::MAX, 1 << 63][(random >> 41) as usize % 10];
                let number = near.wrapping_add(random >> 50 & 0x1F).wrapping_sub(0x10);
                let place = place / 8 * 8;
                file[place..place + 8].copy_from_slice(&number.to_le_bytes());
            }
        }
        if round % 9 == 0 {
            let length = numbers.next() as usize % (file.len() + 1);
            file.truncate(length);
        }
        loaded += usize::from(load_anything(&sound, &mut file));
    }
    assert!(loaded > 5_000, "only {loaded} of the files were loaded");
}

#[test]
fn every_single_number_of_the_lists_can_be_anything() {
    let sound = Movable::sound().file();
    let places = (0..64 + 7 * 56).step_by(4).chain((FULL.0..FULL.0 + 48).step_by(8).map(|at| at as usize));
    let places = places.chain((SHORT.0..SHORT.0 + 24).step_by(8).map(|at| at as usize));
    let places = places.chain((DYNAMIC_AT..DYNAMIC_AT + DYNAMIC_ROOM).step_by(8).map(|at| at as usize));
    for place in places {
        let edges = [0, 1, 2, 7, 8, 24, 0x3FF, 0x400, 0x27FF, 0x2800, 0x38F8, 0x3900, 0x5000, 0xA00, 0xB00];
        let edges = edges.into_iter().chain([1 << 31, 1 << 32, 1 << 47, 1 << 63, u64::MAX, u64::MAX - 7, u64::MAX - 8, IMAGE_BASE]);
        for value in edges {
            let mut file = sound.clone();
            file[place..place + 8].copy_from_slice(&value.to_le_bytes());
            load_anything(&sound, &mut file);
        }
    }
}

#[test]
fn a_file_that_ends_too_early_is_refused_wherever_it_ends() {
    let sound = Movable::sound().file();
    for length in 0..sound.len() {
        assert!(!load_anything(&sound, &mut sound[..length].to_vec()), "loaded when cut to {length} bytes");
    }
}

#[test]
fn a_file_whose_parts_are_the_same_bytes_is_no_way_out() {
    // The lists lie in data here, so that they change themselves while they are read.
    let mut own = Movable::with(&[[FULL.1 + 24, RELATIVE, 0], [FULL.1, RELATIVE, 0]], &[SHORT.1 + 8, SHORT.1 + 0x10, 0b111]);
    own.parts[1].flags = R | W;
    let mut file = own.file();
    load_anything(&own.file(), &mut file);
    // And the data are the whole file, headers and all.
    let mut all = Movable::sound();
    all.parts[2].offset = 0;
    all.parts[2].address = 0x2000;
    all.parts[2].file_size = 0xA00;
    all.parts[2].memory_size = 0x1000;
    let mut file = all.file();
    assert!(load_anything(&all.file(), &mut file));
}

/// What the note of a library says.
const LIBRARY_NOTE: &str = "abi = 1\nid = test\nname = For all\nlibrary = yes\n";
/// Where its table is, and how long.
const HEAD_AT: u64 = 0x40;
const HEAD_BYTES: u32 = 0x80;

/// A library with this in front of its table, and the table at this address.
fn library_with(magic: u64, bytes: u32, entry: u64) -> Vec<u8> {
    let mut file = Movable::sound().file_that_says(LIBRARY_NOTE, entry);
    let head = [&magic.to_le_bytes()[..], &3u32.to_le_bytes(), &bytes.to_le_bytes()].concat();
    file[(TABLES.0 + HEAD_AT) as usize..][..head.len()].copy_from_slice(&head);
    file
}

#[test]
fn a_library_is_read_with_the_head_of_its_table() {
    let mut file = library_with(MAGIC, HEAD_BYTES, TABLES.1 + HEAD_AT);
    let (image, head) = parse_library(&file).unwrap();
    assert_eq!(head, LibraryHead { magic: MAGIC, interface: 3, bytes: HEAD_BYTES });
    assert_eq!(image.manifest.get("id"), Some("test"));
    // It gets its place as a program does, and the table goes with it.
    let mut library = image.program;
    relocate(&mut file, &mut library, 0x4800_0000_0000).unwrap();
    assert_eq!(library.entry, 0x4800_0000_0000 + TABLES.1 + HEAD_AT);
}

#[test]
fn a_program_is_no_library_and_a_library_no_program() {
    let library = library_with(MAGIC, HEAD_BYTES, TABLES.1 + HEAD_AT);
    assert_eq!(parse(&library).unwrap_err(), ExeError::WrongKind("a library that programs share"));
    for program in [Movable::sound().file(), program()] {
        assert_eq!(parse_library(&program).unwrap_err(), ExeError::WrongKind("a program to be started"));
    }
}

#[test]
fn a_library_has_its_table_where_nobody_writes() {
    let is_refused = |file: &[u8], address| {
        assert_eq!(parse_library(file).unwrap_err(), ExeError::BadTable { address });
    };
    let good = TABLES.1 + HEAD_AT;
    is_refused(&library_with(MAGIC + 1, HEAD_BYTES, good), good);
    // Behind the end of its part, in front of its own end, and longer than any part.
    for bytes in [(PART_BYTES - HEAD_AT) as u32 + 1, 15, 0, u32::MAX] {
        is_refused(&library_with(MAGIC, bytes, good), good);
    }
    assert!(parse_library(&library_with(MAGIC, (PART_BYTES - HEAD_AT) as u32, good)).is_ok());
    // Not where it says that it starts: a little beside it, in the code, in what is written to, nowhere.
    for address in [good + 1, good + 8, CODE.1, DATA.1, 0, u64::MAX, TABLES.1 + PART_BYTES - 8] {
        is_refused(&library_with(MAGIC, HEAD_BYTES, address), address);
    }
}
