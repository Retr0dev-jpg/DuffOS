//! What becomes of values: how they are converted, joined and compared, and
//! what a place makes of what is put into it. The expectations are what the
//! reference interpreter of the specification answered.

use super::asm::*;
use super::*;
use crate::code::op;

fn things() -> Bytes {
    all(&[
        &def_name("NUMB", &int(0x4321)),
        &def_name("TEXT", &text("hello")),
        &def_name("BUFF", &buffer(&[0x10, 0x20, 0x30, 0x40, 0x50, 0x60])),
        &def_name("NONE", &buffer(&[])),
        &def_name("PACK", &package(&[&int(7), &text("seven")])),
        &device("DEVI", &[]),
    ])
}

/// What an expression is worth where the things above are.
fn worth_with(expression: &[u8]) -> Result<Value, Why> {
    let mut bench = Bench::new(&[&things(), &method("MAIN", 0, &[&give(expression)])]);
    bench.run("MAIN", &[]).map_err(|error| error.why)
}

/// What one of them is after a statement.
fn after(statement: &[u8], look: &str) -> Result<Value, Why> {
    let mut bench = Bench::new(&[&things(), &method("MAIN", 0, &[statement, &give(&name(look))])]);
    bench.run("MAIN", &[]).map_err(|error| error.why)
}

#[test]
fn numbers_are_as_wide_as_the_first_table_says() {
    let ones = op(op::NOT, &[ZERO, NOWHERE]);
    assert_eq!(worth(&ones), number(u64::MAX));
    assert_eq!(worth_narrow(&ones), number(0xffff_ffff));
    assert_eq!(worth_narrow(ONES), number(0xffff_ffff));
    let shifted = op(op::SHIFT_LEFT, &[ONE, &int(32), NOWHERE]);
    assert_eq!(worth(&shifted), number(1 << 32));
    assert_eq!(worth_narrow(&shifted), number(0));
    let sum = op(op::ADD, &[ONES, &int(2), NOWHERE]);
    assert_eq!((worth(&sum), worth_narrow(&sum)), (number(1), number(1)));
    let hex = op(op::TO_HEX_STRING, &[&int(0x12), NOWHERE]);
    assert_eq!((worth(&hex), worth_narrow(&hex)), (words("0000000000000012"), words("00000012")));
    let whole = op(op::TO_BUFFER, &[&int(0x1234), NOWHERE]);
    assert_eq!(worth(&whole), bytes(&[0x34, 0x12, 0, 0, 0, 0, 0, 0]));
    assert_eq!(worth_narrow(&whole), bytes(&[0x34, 0x12, 0, 0]));
    let truth = op(op::LEQUAL, &[ONE, ONE]);
    assert_eq!(worth_narrow(&truth), number(0xffff_ffff));
    // Also those that come from outside.
    let add = method("MAIN", 1, &[&give(&op(op::LEQUAL, &[&arg(0), ONE]))]);
    let mut bench = Bench::with(1, Limits::default(), &[&add]);
    assert_eq!(bench.run("MAIN", &[number(0x1_0000_0001)]), Ok(number(0xffff_ffff)));
    let size = op(op::SIZE_OF, &[&int(5)]);
    assert_eq!((worth(&size), worth_narrow(&size)), (number(8), number(4)));
}

#[test]
fn a_text_and_a_buffer_can_stand_where_a_number_is_needed() {
    let plus_one = |value: &[u8]| worth(&op(op::ADD, &[value, ONE, NOWHERE]));
    // A text is hexadecimal, with or without what says so.
    assert_eq!(plus_one(&text("1f")), number(0x20));
    assert_eq!(plus_one(&text("0x1f")), number(0x20));
    assert_eq!(plus_one(&text("12 apples")), number(0x13));
    assert_eq!(plus_one(&text("apples")), number(0xb));
    assert_eq!(plus_one(&text("people")), number(1));
    assert_eq!(plus_one(&buffer(&[1, 2])), number(0x202));
    // Only `ToInteger` reads it as people write it.
    assert_eq!(worth(&op(op::TO_INTEGER, &[&text("12"), NOWHERE])), number(12));
    let empty = answer(&[&give(&op(op::ADD, &[&buffer(&[]), ONE, NOWHERE]))]);
    assert_eq!(empty, Err(Why::BadValue("an empty buffer where a number is needed")));
    let things = op(op::ADD, &[&name("PACK"), ONE, NOWHERE]);
    assert_eq!(worth_with(&things), Err(Why::WrongKind { wanted: "a number", found: "a package" }));
    let devices = op(op::ADD, &[&name("DEVI"), ONE, NOWHERE]);
    assert_eq!(worth_with(&devices), Err(Why::WrongKind { wanted: "a number", found: "a name" }));
}

#[test]
fn the_first_of_two_values_says_as_what_they_are_joined_or_compared() {
    let join = |a: &[u8], b: &[u8]| worth_with(&op(op::CONCATENATE, &[a, b, NOWHERE])).unwrap();
    assert_eq!(join(&int(1), &text("2")), bytes(&[1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]));
    assert_eq!(join(&text("a"), &int(0x1f)), words("a000000000000001F"));
    assert_eq!(join(&text("a"), &buffer(&[1, 0xab])), words("a0x01 0xAB"));
    assert_eq!(join(&buffer(&[1]), &text("ab")), bytes(&[1, b'a', b'b', 0]));
    // What cannot be joined says what it is; that is for the log.
    assert_eq!(join(&text("a "), &name("DEVI")), words("a [Device Object]"));
    assert_eq!(join(&text("a "), &name("PACK")), words("a [Package Object]"));

    let equal = |a: &[u8], b: &[u8]| worth(&op(op::LEQUAL, &[a, b])) != number(0);
    assert!(equal(&int(0x12), &text("12")));
    assert!(!equal(&text("12"), &int(0x12)));
    assert!(equal(&text("0000000000000012"), &int(0x12)));
    assert!(equal(&buffer(&[0x12, 0, 0, 0, 0, 0, 0, 0]), &int(0x12)));
    let less = |a: &[u8], b: &[u8]| worth(&op(op::LLESS, &[a, b])) != number(0);
    assert!(less(&text("abc"), &text("abd")) && less(&text("ab"), &text("abc")) && !less(&text("b"), &text("abc")));
    assert!(less(&buffer(&[1, 2]), &buffer(&[1, 3])) && less(&buffer(&[1]), &buffer(&[1, 0])));
}

#[test]
fn an_object_stays_what_it_is_when_something_is_stored_in_it() {
    let store_in = |value: &[u8], object: &str| after(&store(value, &name(object)), object);
    assert_eq!(store_in(&text("12"), "NUMB"), Ok(number(0x12)));
    assert_eq!(store_in(&int(0x12), "TEXT"), Ok(words("0000000000000012")));
    // A buffer keeps its length, only an empty one takes any.
    assert_eq!(store_in(&buffer(&[9]), "BUFF"), Ok(bytes(&[9, 0, 0, 0, 0, 0])));
    assert_eq!(store_in(&buffer(&[9; 9]), "BUFF"), Ok(bytes(&[9; 6])));
    assert_eq!(store_in(&int(0x12), "NONE"), Ok(bytes(&[0x12, 0, 0, 0, 0, 0, 0, 0])));
    assert_eq!(store_in(&package(&[ONE]), "PACK"), Ok(Value::Package(vec![number(1)])));
    assert_eq!(store_in(ONE, "PACK"), Err(Why::WrongKind { wanted: "a package", found: "a number" }));
    assert_eq!(store_in(&package(&[ONE]), "NUMB"), Err(Why::WrongKind { wanted: "a number", found: "a package" }));
    assert_eq!(store_in(ONE, "DEVI"), Err(Why::WrongKind { wanted: "a place for a value", found: "a device" }));

    // The result of a calculation is stored like that too, and answers as it is.
    assert_eq!(after(&op(op::ADD, &[ONE, ONE, &name("TEXT")]), "TEXT"), Ok(words("0000000000000002")));
    assert_eq!(worth_with(&op(op::ADD, &[ONE, ONE, &name("TEXT")])), Ok(number(2)));
}

#[test]
fn an_object_becomes_what_was_copied_or_converted_into_it() {
    let copy = |value: &[u8], object: &str| after(&op(op::COPY_OBJECT, &[value, &name(object)]), object);
    assert_eq!(copy(&text("12"), "NUMB"), Ok(words("12")));
    assert_eq!(copy(&buffer(&[9; 9]), "BUFF"), Ok(bytes(&[9; 9])));
    assert_eq!(copy(ONE, "PACK"), Ok(number(1)));
    assert_eq!(copy(ONE, "DEVI"), Err(Why::WrongKind { wanted: "a place for a value", found: "a device" }));
    assert_eq!(after(&op(op::TO_BUFFER, &[&int(1), &name("NUMB")]), "NUMB"), Ok(bytes(&[1, 0, 0, 0, 0, 0, 0, 0])));
    assert_eq!(after(&op(op::TO_INTEGER, &[&text("12"), &name("TEXT")]), "TEXT"), Ok(number(12)));
    assert_eq!(after(&op(op::TO_DECIMAL_STRING, &[&int(12), &name("NUMB")]), "NUMB"), Ok(words("12")));
    assert_eq!(after(&op(op::TO_HEX_STRING, &[&buffer(&[1, 2]), &name("BUFF")]), "BUFF"), Ok(words("0x01,0x02")));
    assert_eq!(after(&op(op::TO_STRING, &[&buffer(b"ab"), ONES, &name("BUFF")]), "BUFF"), Ok(words("ab")));
    assert_eq!(after(&op(op::FROM_BCD, &[&int(0x12), &name("TEXT")]), "TEXT"), Ok(number(12)));
    // What is of its kind already goes in like a `Store`.
    assert_eq!(after(&op(op::TO_BUFFER, &[&int(0x1234), &name("BUFF")]), "BUFF"), Ok(bytes(&[0x34, 0x12, 0, 0, 0, 0])));
    // An element of a package is copied, not the way to it.
    let first = op(op::INDEX, &[&name("PACK"), ZERO, NOWHERE]);
    assert_eq!(copy(&first, "PACK"), Ok(number(7)));
}

#[test]
fn a_local_and_an_element_of_a_package_become_whatever_is_put_there() {
    assert_eq!(answer(&[&store(ONE, &local(0)), &store(&text("x"), &local(0)), &give(&local(0))]), Ok(words("x")));
    let second = op(op::INDEX, &[&name("PACK"), ONE, NOWHERE]);
    assert_eq!(after(&store(&buffer(&[1]), &second), "PACK"), Ok(Value::Package(vec![number(7), bytes(&[1])])));
}

#[test]
fn one_byte_of_a_buffer_or_a_text_takes_the_lowest_of_what_it_gets() {
    let third = |of: &str| op(op::INDEX, &[&name(of), &int(2), NOWHERE]);
    assert_eq!(after(&store(&int(0x1ff), &third("BUFF")), "BUFF"), Ok(bytes(&[0x10, 0x20, 0xff, 0x40, 0x50, 0x60])));
    assert_eq!(after(&store(&int(0x158), &third("TEXT")), "TEXT"), Ok(words("heXlo")));
    assert_eq!(after(&store(&text("xyz"), &third("BUFF")), "BUFF"), Ok(bytes(&[0x10, 0x20, b'x', 0x40, 0x50, 0x60])));
    assert_eq!(after(&store(&name("PACK"), &third("BUFF")), "BUFF"), Err(Why::WrongKind { wanted: "a number", found: "a package" }));
}

#[test]
fn a_part_of_a_buffer_can_have_a_name_and_bits_of_its_own() {
    let field = |code, takes: &[&[u8]], value: &[u8]| {
        let made = op(code, &[&name("BUFF"), &takes.concat(), &name("MADE")]);
        after(&all(&[&made, &store(value, &name("MADE"))]), "BUFF")
    };
    assert_eq!(field(op::CREATE_WORD_FIELD, &[ONE], &int(0xabcd)), Ok(bytes(&[0x10, 0xcd, 0xab, 0x40, 0x50, 0x60])));
    assert_eq!(field(op::CREATE_BIT_FIELD, &[&int(9)], ONE), Ok(bytes(&[0x10, 0x22, 0x30, 0x40, 0x50, 0x60])));
    // Bits across the borders of bytes, with their neighbours left alone.
    assert_eq!(field(op::CREATE_FIELD, &[&int(4), &int(9)], ONES), Ok(bytes(&[0xf0, 0x3f, 0x30, 0x40, 0x50, 0x60])));
    // What is missing is 0, what is too much is left out.
    assert_eq!(field(op::CREATE_DWORD_FIELD, &[ONE], &buffer(&[1])), Ok(bytes(&[0x10, 1, 0, 0, 0, 0x60])));
    assert_eq!(field(op::CREATE_BYTE_FIELD, &[ONE], &buffer(&[1, 2])), Ok(bytes(&[0x10, 1, 0x30, 0x40, 0x50, 0x60])));
    // It has to lie in the buffer, and to have bits.
    assert_eq!(field(op::CREATE_DWORD_FIELD, &[&int(3)], ONE), Err(Why::BeyondEnd { index: 7, length: 6 }));
    assert_eq!(field(op::CREATE_BYTE_FIELD, &[ONES], ONE), Err(Why::BeyondEnd { index: 1 << 61, length: 6 }));
    assert_eq!(field(op::CREATE_FIELD, &[ONE, ZERO], ONE), Err(Why::BadValue("a field without any bits")));
    // What is no buffer has one made of it, and stays what it is.
    let of_text = all(&[&op(op::CREATE_BYTE_FIELD, &[&name("TEXT"), ONE, &name("MADE")]), &store(ONE, &name("MADE"))]);
    assert_eq!(after(&of_text, "TEXT"), Ok(words("hello")));
    assert_eq!(after(&of_text, "MADE"), Ok(number(1)));
    let of_package = op(op::CREATE_BYTE_FIELD, &[&name("PACK"), ONE, &name("MADE")]);
    assert_eq!(after(&of_package, "PACK"), Err(Why::WrongKind { wanted: "a buffer", found: "a package" }));
}

#[test]
fn a_field_of_64_bits_is_a_buffer_where_numbers_have_32() {
    let program = [
        &store(&buffer(&[1, 2, 3, 4, 5, 6, 7, 8]), &local(0)),
        &op(op::CREATE_QWORD_FIELD, &[&local(0), ZERO, &name("MADE")]),
        &give(&name("MADE")),
    ];
    let mut bench = Bench::with(1, Limits::default(), &[&method("MAIN", 0, &program.map(Vec::as_slice))]);
    assert_eq!(bench.get("MAIN"), bytes(&[1, 2, 3, 4, 5, 6, 7, 8]));
}

#[test]
fn match_finds_the_first_element_that_both_comparisons_are_true_for() {
    let list = package(&[&int(5), &int(7), &text("7"), &int(9), &buffer(&[7])]);
    let find = |first: (u8, &[u8]), second: (u8, &[u8]), from: u64| {
        answer(&[&give(&op(op::MATCH, &[&list, &[first.0], first.1, &[second.0], second.1, &int(from)]))])
    };
    let any = (0, ZERO);
    let seven = int(7);
    let nowhere = Ok(number(u64::MAX));
    assert_eq!(find((1, &seven), any, 0), Ok(number(1)));
    // It goes on behind the first one, and a text that says 7 is one too.
    assert_eq!(find((1, &seven), any, 2), Ok(number(2)));
    assert_eq!(find((1, &seven), any, 3), Ok(number(4)));
    assert_eq!(find((2, &int(6)), any, 1), nowhere);
    assert_eq!(find((3, &seven), any, 0), Ok(number(0)));
    assert_eq!(find((4, &int(8)), any, 0), Ok(number(3)));
    assert_eq!(find((5, &seven), any, 0), Ok(number(3)));
    assert_eq!(find((4, &int(6)), (3, &int(8)), 0), Ok(number(1)));
    assert_eq!(find((4, &int(8)), (3, &int(6)), 0), nowhere);
    assert_eq!(find(any, any, 5), Err(Why::BeyondEnd { index: 5, length: 5 }));
    assert_eq!(find((6, ZERO), any, 0), Err(Why::BadValue("Match has six comparisons, and this is none of them")));
}

#[test]
fn resources_are_joined_with_one_end() {
    let join = |a: &[u8], b: &[u8]| answer(&[&give(&op(op::CONCATENATE_RESOURCES, &[&buffer(a), &buffer(b), NOWHERE]))]);
    let (irq, end) = ([0x22, 1, 0], [0x79, 0x5a]);
    let memory = [0x86, 1, 0, 0xff];
    // The sum is not worked out again: 0 says so.
    assert_eq!(join(&[&irq[..], &end].concat(), &[&memory[..], &end].concat()), Ok(bytes(&[&irq[..], &memory, &[0x79, 0]].concat())));
    assert_eq!(join(&[], &[&irq[..], &end].concat()), Ok(bytes(&[&irq[..], &[0x79, 0]].concat())));
    assert!(join(&irq, &end).is_err());
    assert!(join(&[0x86, 9, 0, 1], &end).is_err());
}

#[test]
fn what_cannot_be_worked_out_is_an_error() {
    let (one, none) = (int(1), Err(Why::BadValue("a division by 0")));
    assert_eq!(worth_with(&op(op::DIVIDE, &[&one, ZERO, NOWHERE, NOWHERE])), none);
    assert_eq!(worth_with(&op(op::MOD, &[&one, ZERO, NOWHERE])), none);
    assert_eq!(worth_with(&op(op::FROM_BCD, &[&int(0xa), NOWHERE])), Err(Why::BadValue("a decimal digit above 9")));
    assert_eq!(worth_narrow(&op(op::TO_BCD, &[&int(99_999_999), NOWHERE])), number(0x9999_9999));
    let mut bench = Bench::with(1, Limits::default(), &[&method("MAIN", 0, &[&give(&op(op::TO_BCD, &[&int(100_000_000), NOWHERE]))])]);
    assert_eq!(bench.why("MAIN"), Why::BadValue("a number with too many decimal digits"));
    assert_eq!(worth_with(&op(op::SIZE_OF, &[&name("DEVI")])), Err(Why::WrongKind { wanted: "something with a size", found: "a name" }));
}
