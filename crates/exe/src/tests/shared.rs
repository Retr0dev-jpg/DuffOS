//! What several runs of a program have together, and what makes two files the same one.

use super::*;

/// What [`Program::visit_rest`] hands out for a file, and the constants of it.
fn seen(file: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let program = parse(file).unwrap().program;
    let mut rest = Vec::new();
    program.visit_rest(file, |bytes| rest.extend_from_slice(bytes));
    (rest, program.constants().flat_map(|part| &file[part.file_range()]).copied().collect())
}

/// How many bytes say where the parts are.
const LAYOUT_BYTES: usize = 3 * 5 * 8;

#[test]
fn code_and_constants_are_shared_and_data_is_not() {
    let file = program();
    let program = parse(&file).unwrap().program;
    let shared: Vec<&Segment> = program.constants().collect();
    assert_eq!(shared, [&program.segments()[0], &program.segments()[1]]);
    let (rest, constants) = seen(&file);
    assert_eq!(constants, file[0x400..0x600]);
    assert_eq!(rest[LAYOUT_BYTES..], [&file[..0x400], &file[0x600..]].concat());
}

/// The linker wants to write to it until the program runs, so there are addresses in it.
#[test]
fn a_table_of_addresses_is_not_shared() {
    let file = program_with(|parts, _| {
        parts[2].memory_size = 0x100;
        parts.push(Part { kind: elf::PT_GNU_RELRO, memory_size: 0x1000, ..parts[2] });
    });
    let program = parse(&file).unwrap().program;
    assert!(!program.segments()[2].writable);
    assert_eq!(program.constants().count(), 2);
}

/// One byte that is another one, wherever it is, makes another program.
#[test]
fn every_byte_of_a_file_counts() {
    let file = program();
    let own = seen(&file);
    for at in 0..file.len() {
        let mut other = file.clone();
        other[at] ^= 1;
        if parse(&other).is_ok() {
            assert_ne!(seen(&other), own, "byte {at}");
        }
    }
    // One that is longer differs in the rest.
    let mut longer = file.clone();
    longer.push(0);
    assert_ne!(seen(&longer), own);
}

/// The same bytes in the same places, and another sentence about which of them are code.
#[test]
fn where_the_parts_are_counts_as_well() {
    let file = program();
    let other = program_with(|parts, _| parts[1].memory_size = 0x200);
    assert_ne!(seen(&file).0[..LAYOUT_BYTES], seen(&other).0[..LAYOUT_BYTES]);
}

#[test]
fn parts_that_lie_across_each_other_in_the_file_are_left_out_once() {
    let file = program_with(|parts, _| {
        // The constants begin in the code, and there is a third part inside both.
        parts[1].offset = 0x480;
        parts[1].address = IMAGE_BASE + 0x1480;
        parts.push(load(R, 0x490, IMAGE_BASE + 0x9490, 0x10, 0x10));
    });
    let (rest, _) = seen(&file);
    let layout = 4 * 5 * 8;
    assert_eq!(rest[layout..], [&file[..0x400], &file[0x580..]].concat());
}
