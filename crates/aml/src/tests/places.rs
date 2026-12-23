//! References, arguments and what a method leaves behind.

use super::asm::*;
use super::*;
use crate::code::op;

fn index(of: &[u8], at: u64) -> Bytes {
    op(op::INDEX, &[of, &int(at), NOWHERE])
}

fn deref(of: &[u8]) -> Bytes {
    op(op::DEREF_OF, &[of])
}

fn ref_of(of: &[u8]) -> Bytes {
    op(op::REF_OF, &[of])
}

/// What `MAIN` answers beside a method `CHNG` with these statements, which
/// takes one argument.
fn with_change(change: &[&[u8]], main: &[&[u8]]) -> Result<Value, Why> {
    let mut bench = Bench::new(&[
        &def_name("NUMB", &int(1)),
        &def_name("TEXT", &text("hello")),
        &def_name("BUFF", &buffer(&[1, 2, 3])),
        &def_name("PACK", &package(&[&int(7), &package(&[&int(8), &int(9)])])),
        &method("CHNG", 1, change),
        &method("MAIN", 0, main),
    ]);
    bench.run("MAIN", &[]).map_err(|error| error.why)
}

fn list(numbers: &[u64]) -> Value {
    Value::Package(numbers.iter().copied().map(number).collect())
}

#[test]
fn a_method_can_change_what_it_was_given_in_its_place() {
    let change = [&store(&int(0x41), &index(&arg(0), 1))[..]];
    assert_eq!(with_change(&change, &[&call("CHNG", &[&name("BUFF")]), &give(&name("BUFF"))]), Ok(bytes(&[1, 0x41, 3])));
    assert_eq!(with_change(&change, &[&call("CHNG", &[&name("TEXT")]), &give(&name("TEXT"))]), Ok(words("hAllo")));
    assert_eq!(with_change(&change, &[&call("CHNG", &[&name("PACK")]), &give(&name("PACK"))]), Ok(list(&[7, 0x41])));
    let of_local = [&store(&name("BUFF"), &local(0))[..], &call("CHNG", &[&local(0)]), &give(&local(0))];
    assert_eq!(with_change(&change, &of_local), Ok(bytes(&[1, 0x41, 3])));
    // Through a method in between as well.
    let mut bench = Bench::new(&[
        &method("CHNG", 1, &change),
        &method("PASS", 1, &[&call("CHNG", &[&arg(0)])]),
        &method("MAIN", 0, &[&store(&buffer(&[1, 2, 3]), &local(0)), &call("PASS", &[&local(0)]), &give(&local(0))]),
    ]);
    assert_eq!(bench.get("MAIN"), bytes(&[1, 0x41, 3]));
}

#[test]
fn a_method_that_puts_something_else_into_its_argument_changes_only_that() {
    let change = [&store(&int(5), &arg(0))[..], &give(&arg(0))];
    assert_eq!(with_change(&change, &[&call("CHNG", &[&name("BUFF")]), &give(&name("BUFF"))]), Ok(bytes(&[1, 2, 3])));
    assert_eq!(with_change(&change, &[&give(&call("CHNG", &[&name("BUFF")]))]), Ok(number(5)));
}

#[test]
fn an_argument_that_is_a_reference_to_an_object_stands_for_it() {
    let change = [&store(&text("abc"), &arg(0))[..]];
    // The object becomes what is stored, as with `CopyObject`.
    assert_eq!(with_change(&change, &[&call("CHNG", &[&ref_of(&name("NUMB"))]), &give(&name("NUMB"))]), Ok(words("abc")));
    let of_local = [&store(ONE, &local(0))[..], &call("CHNG", &[&ref_of(&local(0))]), &give(&local(0))];
    assert_eq!(with_change(&change, &of_local), Ok(words("abc")));
    // Only a package takes the place of a package, or a `CopyObject`.
    let to_package = [&call("CHNG", &[&ref_of(&name("PACK"))])[..], &give(&name("PACK"))];
    assert_eq!(with_change(&change, &to_package), Err(Why::WrongKind { wanted: "a package", found: "a text" }));
    assert_eq!(with_change(&[&store(&package(&[ONE]), &arg(0))], &to_package), Ok(list(&[1])));
    assert_eq!(with_change(&[&op(op::COPY_OBJECT, &[&text("abc"), &arg(0)])], &to_package), Ok(words("abc")));
    let package_in = [&store(&package(&[ONE]), &arg(0))[..]];
    let to_number = with_change(&package_in, &[&call("CHNG", &[&ref_of(&name("NUMB"))])]);
    assert_eq!(to_number, Err(Why::WrongKind { wanted: "a number, a text or a buffer", found: "a package" }));
    let behind_it = [&store(&int(5), &deref(&arg(0)))[..]];
    assert_eq!(with_change(&behind_it, &[&call("CHNG", &[&ref_of(&name("NUMB"))]), &give(&name("NUMB"))]), Ok(number(5)));
    // A reference to a part is only a value like others.
    assert_eq!(with_change(&change, &[&call("CHNG", &[&index(&name("PACK"), 0)]), &give(&deref(&index(&name("PACK"), 0)))]), Ok(number(7)));
    // So is one in a local.
    let in_local = [&store(&ref_of(&name("NUMB")), &local(0))[..], &store(&int(9), &local(0)), &give(&name("NUMB"))];
    assert_eq!(with_change(&change, &in_local), Ok(number(1)));
}

#[test]
fn a_reference_shows_what_is_there_now() {
    let program = [&store(&ref_of(&name("NUMB")), &local(0))[..], &store(&int(9), &name("NUMB")), &give(&deref(&local(0)))];
    assert_eq!(with_change(&[], &program), Ok(number(9)));
    let twice = [&store(&ref_of(&name("NUMB")), &local(0))[..], &store(&ref_of(&local(0)), &local(1)), &give(&deref(&deref(&local(1))))];
    assert_eq!(with_change(&[], &twice), Ok(number(1)));
    // A text can be the name of something.
    assert_eq!(with_change(&[], &[&give(&deref(&text("NUMB")))]), Ok(number(1)));
    assert_eq!(with_change(&[], &[&give(&deref(&text("\\_REV")))]), Ok(number(2)));
    assert!(matches!(with_change(&[], &[&give(&deref(&text("ELSE")))]), Err(Why::NotFound(_))));
    assert_eq!(with_change(&[], &[&give(&deref(&int(5)))]), Err(Why::WrongKind { wanted: "a reference", found: "a number" }));
}

#[test]
fn a_part_of_a_part_can_be_changed() {
    let inner = index(&deref(&index(&name("PACK"), 1)), 0);
    let changed = with_change(&[], &[&store(&int(0x77), &inner), &give(&name("PACK"))]);
    assert_eq!(changed, Ok(Value::Package(vec![number(7), list(&[0x77, 9])])));
    let counted = with_change(&[], &[&op(op::INCREMENT, &[&inner]), &give(&deref(&inner))]);
    assert_eq!(counted, Ok(number(9)));
    assert_eq!(with_change(&[], &[&give(&index(&name("PACK"), 2))]), Err(Why::BeyondEnd { index: 2, length: 2 }));
    assert_eq!(with_change(&[], &[&give(&index(&name("NUMB"), 0))]), Err(Why::WrongKind { wanted: "a buffer, a text or a package", found: "a number" }));
}

#[test]
fn a_copy_does_not_change_with_what_it_was_copied_from() {
    let mut main = vec![store(&name("PACK"), &local(0)), store(&int(0x77), &index(&local(0), 0)), give(&name("PACK"))];
    let as_it_was = Ok(Value::Package(vec![number(7), list(&[8, 9])]));
    let run = |main: &[Bytes]| with_change(&[], &main.iter().map(Vec::as_slice).collect::<Vec<_>>());
    assert_eq!(run(&main), as_it_was);
    main[1] = store(&int(0x77), &index(&deref(&index(&local(0), 1)), 0));
    assert_eq!(run(&main), as_it_was);
    // Also in the other direction, and for what is put into a package.
    let into = [store(&name("BUFF"), &index(&name("PACK"), 0)), store(&int(0x77), &index(&name("BUFF"), 0)), give(&deref(&index(&name("PACK"), 0)))];
    assert_eq!(run(&into), Ok(bytes(&[1, 2, 3])));
    // A package that is put into itself is a copy as well, and so has an end.
    let itself = [store(&name("PACK"), &index(&name("PACK"), 0)), give(&deref(&index(&deref(&index(&name("PACK"), 0)), 0)))];
    assert_eq!(run(&itself), Ok(number(7)));
}

#[test]
fn a_reference_outlives_the_method_it_comes_from_as_the_value_it_led_to() {
    let of_local = [&store(&int(5), &local(0))[..], &give(&ref_of(&local(0)))];
    let look = [&give(&deref(&call("CHNG", &[ONE])))[..]];
    assert_eq!(with_change(&of_local, &look), Ok(number(5)));
    // The same for an object that goes with the method.
    let of_object = [&def_name("MADE", &buffer(&[4, 5]))[..], &give(&index(&name("MADE"), 1))];
    assert_eq!(with_change(&of_object, &look), Ok(number(5)));
    let in_package = [&store(&int(5), &local(0))[..], &store(&package(&[ZERO]), &local(1)), &store(&ref_of(&local(0)), &index(&local(1), 0)), &give(&local(1))];
    let look_in = [&store(&call("CHNG", &[ONE]), &local(0))[..], &give(&deref(&deref(&index(&local(0), 0))))];
    assert_eq!(with_change(&in_package, &look_in), Ok(number(5)));
}

#[test]
fn a_reference_that_has_lost_what_it_led_to_is_an_error() {
    // The object is gone with its method, the reference is in another one.
    let mut bench = Bench::new(&[
        &def_name("KEEP", &package(&[ZERO])),
        &method("LOSE", 0, &[&def_name("MADE", &buffer(&[1])), &store(&ref_of(&name("MADE")), &index(&name("KEEP"), 0))]),
        &method("MAIN", 0, &[&call("LOSE", &[]), &give(&deref(&deref(&index(&name("KEEP"), 0))))]),
        &method("SLOT", 0, &[&store(ONE, &local(0)), &store(&ref_of(&local(0)), &index(&name("KEEP"), 0))]),
        &method("OTHR", 0, &[&store(ONE, &local(0)), &call("SLOT", &[]), &give(&deref(&deref(&index(&name("KEEP"), 0))))]),
    ]);
    assert_eq!(bench.why("MAIN"), Why::Gone);
    assert_eq!(bench.why("OTHR"), Why::Gone);
    // A package that is answered with has it as what it is.
    assert!(matches!(bench.get("KEEP").elements(), Some([Value::Reference(_)])));
}

#[test]
fn a_reference_in_a_circle_is_an_error() {
    let circle = [&store(&ref_of(&local(0)), &local(0))[..], &op(op::ADD, &[&local(0), ONE, NOWHERE])];
    assert_eq!(answer(&circle), Err(Why::TooDeep));
    let kind = [&store(&ref_of(&local(0)), &local(0))[..], &give(&op(op::OBJECT_TYPE, &[&local(0)]))];
    assert_eq!(answer(&kind), Err(Why::TooDeep));
    let mut through = Bench::new(&[&method("LOOP", 1, &[&store(&ref_of(&arg(0)), &arg(0)), &store(ONE, &arg(0))]), &method("MAIN", 0, &[&call("LOOP", &[ONE])])]);
    assert_eq!(through.why("MAIN"), Why::TooDeep);
}

#[test]
fn the_type_of_a_thing_is_that_of_what_it_leads_to() {
    let type_of = |thing: &[u8]| with_change(&[], &[&give(&op(op::OBJECT_TYPE, &[thing]))]);
    let types = [("NUMB", 1), ("TEXT", 2), ("BUFF", 3), ("PACK", 4), ("\\_SB_", 6), ("CHNG", 8), ("\\_GL_", 9)];
    for (thing, kind) in types {
        assert_eq!(type_of(&name(thing)), Ok(number(kind)), "{thing}");
        assert_eq!(type_of(&ref_of(&name(thing))), Ok(number(kind)), "{thing}");
    }
    assert_eq!(type_of(DEBUG), Ok(number(16)));
    // Something that was never set has none.
    assert_eq!(type_of(&local(3)), Ok(number(0)));
    assert_eq!(type_of(&index(&name("BUFF"), 0)), Ok(number(14)));
    assert_eq!(type_of(&index(&name("PACK"), 1)), Ok(number(4)));
}

#[test]
fn what_goes_into_the_log_of_the_tables_is_shown() {
    let mut bench = Bench::new(&[
        &device("DEVI", &[]),
        &method("MAIN", 0, &[&store(&text("a\"b"), DEBUG), &op(op::ADD, &[ONE, ONE, DEBUG]), &store(&package(&[ONE, &buffer(&[1, 2])]), DEBUG), &store(&name("DEVI"), DEBUG)]),
    ]);
    bench.get("MAIN");
    assert_eq!(bench.host.said, ["\"a\\\"b\"", "0x2", "(0x1, {01 02})", "\\DEVI"]);
}
