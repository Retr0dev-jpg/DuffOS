//! What is wrong in tables that are in use, and what is made of it. Each of
//! these gets a line for the log.

use super::asm::*;
use super::*;
use crate::code::op;

/// What a method with these statements answers, and what is remarked on it.
fn forgiven(statements: &[&[u8]]) -> (Result<Value, Why>, Vec<String>) {
    let mut bench = Bench::new(&[&method("MAIN", 0, statements)]);
    let answer = bench.run("MAIN", &[]).map_err(|error| error.why);
    (answer, bench.remarks())
}

fn one_more(than: &[u8]) -> Bytes {
    op(op::ADD, &[than, ONE, NOWHERE])
}

#[test]
fn a_local_or_an_argument_that_was_never_set_counts_as_0() {
    let (answer, remarks) = forgiven(&[&give(&one_more(&local(3)))]);
    assert_eq!(answer, Ok(number(1)));
    assert_eq!(remarks, ["a value is used before it was set, and counts as 0 (\\MAIN, TEST at 0x2c)"]);
    let mut bench = Bench::new(&[&method("TAKE", 2, &[&give(&one_more(&arg(1)))])]);
    assert_eq!(bench.run("TAKE", &[number(5)]), Ok(number(1)));
    assert_eq!(bench.remarks().len(), 1);
    // An element of a package that is empty is no such thing.
    let empty = part(op::PACKAGE, &[&[2]]);
    let (answer, _) = forgiven(&[&store(&empty, &local(0)), &give(&op(op::DEREF_OF, &[&op(op::INDEX, &[&local(0), ONE, NOWHERE])]))]);
    assert_eq!(answer, Err(Why::NoValue));
}

#[test]
fn a_method_without_return_answers_with_its_last_value() {
    // This is so common that it gets no line.
    assert_eq!(forgiven(&[&store(&int(5), &local(0))]), (Ok(number(5)), vec![]));
    assert_eq!(forgiven(&[&store(&int(5), &local(0)), &op(op::INCREMENT, &[&local(0)])]).0, Ok(number(6)));
    let mut bench = Bench::new(&[&def_name("PACK", &package(&[&int(7)])), &method("MAIN", 0, &[&op(op::INDEX, &[&name("PACK"), ZERO, NOWHERE])])]);
    assert_eq!(bench.get("MAIN"), number(7));
    // One that has none at all is asked for one only by mistake.
    let mut bench = Bench::new(&[&method("NONE", 0, &[NOOP]), &method("MAIN", 0, &[&give(&one_more(&call("NONE", &[])))])]);
    assert_eq!(bench.get("NONE"), Value::Uninit);
    assert_eq!(bench.get("MAIN"), number(1));
    assert_eq!(bench.remarks(), ["a method without a value is asked for one, and gives 0 (\\MAIN, TEST at 0x35)"]);
}

#[test]
fn a_statement_of_a_table_that_fails_is_passed_over() {
    let mut bench = Bench::new(&[]);
    let loaded = bench.load(&[
        &def_name("GOOD", ONE),
        &def_name("GOOD", &int(2)),
        &scope("\\NOPE", &[&def_name("LOST", ONE)]),
        &device("DEVI", &[&def_name("_HID", ONE), &store(ONE, &name("NOPE")), &def_name("_UID", &int(3))]),
        &def_name("LAST", &int(4)),
    ]);
    let faults: Vec<String> = loaded.faults.iter().map(Error::to_string).collect();
    assert_eq!(faults, ["GOOD is there already (TEST at 0x2a)", "\\NOPE names nothing (TEST at 0x31)", "NOPE names nothing (TEST at 0x4d)"]);
    assert_eq!((loaded.objects, loaded.more_faults), (5, 0));
    assert_eq!((bench.get("GOOD"), bench.get("\\DEVI._UID"), bench.get("LAST")), (number(1), number(3), number(4)));
    assert_eq!(bench.machine.find("LOST"), None);
}

#[test]
fn of_many_faults_the_first_ones_are_kept() {
    let mut bench = Bench::new(&[]);
    let loaded = bench.load(&[&store(ONE, &name("NOPE")).repeat(20), &def_name("LAST", ONE)]);
    assert_eq!((loaded.faults.len(), loaded.more_faults, loaded.objects), (8, 12, 1));
}

#[test]
fn a_fault_in_a_method_that_a_table_calls_does_not_end_the_table() {
    let mut bench = Bench::new(&[]);
    let deep = [&store(ONE, &local(0))[..], &give(&package(&[&one_more(&name("NOPE"))]))];
    let loaded = bench.load(&[
        &method("FAIL", 1, &[&when(ONE, &deep)]),
        &device("DEVI", &[&def_name("LOST", &one_more(&call("FAIL", &[ONE]))), &def_name("KEPT", ONE)]),
        &def_name("LAST", ONE),
    ]);
    assert_eq!(loaded.faults.len(), 1);
    assert_eq!(loaded.faults[0].spot.as_ref().unwrap().method.as_deref(), Some("\\FAIL"));
    let there = ["\\DEVI.LOST", "\\DEVI.KEPT", "\\LAST"].map(|name| bench.machine.find(name).is_some());
    assert_eq!(there, [false, true, true]);
}

#[test]
fn a_byte_that_begins_nothing_is_passed_over() {
    let (answer, remarks) = forgiven(&[&store(&int(5), &local(0)), &[0x02], &[0x5b, 0x7f], &op(op::INCREMENT, &[&local(0)]), &give(&local(0))]);
    assert_eq!(answer, Ok(number(6)));
    assert_eq!(remarks, ["the opcode 0x02 is not known and was passed over (\\MAIN, TEST at 0x2f)", "the opcode 0x5b7f is not known and was passed over (\\MAIN, TEST at 0x30)"]);
    // In the middle of something nobody can say what was meant.
    assert_eq!(forgiven(&[&give(&one_more(&[0x02]))]).0, Err(Why::UnknownOpcode(2)));
    // Of a table only that is lost and not all that follows.
    let mut bench = Bench::new(&[]);
    let loaded = bench.load(&[&def_name("LOST", &one_more(&all(&[&[0x02], &int(5)]))), &def_name("LAST", &int(4))]);
    assert_eq!((loaded.objects, loaded.faults.len()), (1, 1));
    assert_eq!(bench.get("LAST"), number(4));
}

#[test]
fn a_part_that_is_longer_than_what_it_is_in_ends_with_it() {
    // An `If` that says it has 32 bytes, in a method that has five more.
    let (answer, remarks) = forgiven(&[&[0xa0, 32], ONE, &give(&int(7))]);
    assert_eq!(answer, Ok(number(7)));
    assert_eq!(remarks, ["a part ends 27 bytes behind the end of what it is in, and ends with it (\\MAIN, TEST at 0x2b)"]);
    // One that says it is shorter than its own length is beyond repair.
    assert_eq!(forgiven(&[&[0xa0, 0], ONE, &give(ONE)]).0, Err(Why::BadLength));
}

#[test]
fn a_package_keeps_as_many_elements_as_it_says_and_a_buffer_all_its_bytes() {
    let (answer, remarks) = forgiven(&[&give(&part(op::PACKAGE, &[&[1], &int(3), &int(4)]))]);
    assert_eq!(answer, Ok(Value::Package(vec![number(3)])));
    assert_eq!(remarks, ["a package has more than its 1 elements, and keeps those (\\MAIN, TEST at 0x2c)"]);
    assert_eq!(forgiven(&[&give(&part(op::BUFFER, &[ONE, &[3, 4]]))]), (Ok(bytes(&[3, 4])), vec![]));
}

#[test]
fn letters_that_cannot_be_in_a_name_are_replaced() {
    let mut bench = Bench::new(&[&op(op::NAME, &[b"Ab c", &int(4)]), &method("MAIN", 0, &[&give(b"Ab c")])]);
    assert_eq!(bench.machine.path(bench.machine.devices().next().unwrap_or(crate::ROOT)).to_string(), "\\");
    assert_eq!(bench.get("MAIN"), number(4));
    assert_eq!(bench.remarks()[0], "letters that cannot be in a name were replaced: A*** (TEST at 0x24)");
}

#[test]
fn a_plain_value_can_be_used_as_a_scope() {
    let mut bench = Bench::new(&[&def_name("OLD", ONE), &scope("OLD_", &[&def_name("BELO", &int(2))])]);
    assert_eq!(bench.get("\\OLD.BELO"), number(2));
    assert_eq!(bench.remarks(), ["OLD is a value, and is used as a scope (TEST at 0x2a)"]);
    let loaded = bench.load(&[&op(op::MUTEX, &[&name("LOCK"), &[0]]), &scope("LOCK", &[])]);
    assert_eq!(loaded.faults[0].why, Why::WrongKind { wanted: "a scope", found: "a mutex" });
}

#[test]
fn numbers_with_64_bits_are_cut_where_they_have_32() {
    let mut bench = Bench::with(1, Limits::default(), &[&method("MAIN", 0, &[&give(&int(0x1_2345_6789))])]);
    assert_eq!(bench.get("MAIN"), number(0x2345_6789));
    assert_eq!(bench.remarks(), ["the number 0x123456789 was cut to 32 bits (\\MAIN, TEST at 0x2c)"]);
}

#[test]
fn nobody_waits_longer_than_makes_sense() {
    let mut bench = Bench::new(&[&method("MAIN", 0, &[&op(op::SLEEP, &[&int(60_000)]), &op(op::STALL, &[&int(5000)]), &op(op::STALL, &[&int(300)])])]);
    bench.get("MAIN");
    assert_eq!(bench.host.waited_us, [2_000_000, 1000, 300]);
    assert_eq!(bench.remarks(), ["a sleep of 60000 ms was cut to 2000 (\\MAIN, TEST at 0x2b)", "a stall of 5000 us was cut to 1000 (\\MAIN, TEST at 0x30)"]);
}

#[test]
fn an_alias_of_nothing_is_left_out() {
    let mut bench = Bench::new(&[&op(op::ALIAS, &[&name("NOPE"), &name("ALSO")]), &def_name("LAST", ONE)]);
    assert_eq!(bench.machine.find("ALSO"), None);
    assert_eq!(bench.remarks(), ["ALSO was to be another name for NOPE, which names nothing (TEST at 0x24)"]);
}

#[test]
fn a_loop_can_make_the_same_object_each_time() {
    let round = [&def_name("MADE", &local(0))[..], &op(op::INCREMENT, &[&local(0)])];
    let (answer, remarks) = forgiven(&[&store(ZERO, &local(0)), &repeat(&op(op::LLESS, &[&local(0), &int(3)]), &round), &give(&name("MADE"))]);
    assert_eq!(answer, Ok(number(2)));
    assert_eq!(remarks, ["MADE is made a second time by the same method, and is made anew (\\MAIN, TEST at 0x34)"]);
    // Another name for something is made anew, not the thing it stands for.
    let round = [&op(op::ALIAS, &[&name("KEPT"), &name("ALSO")])[..], &op(op::INCREMENT, &[&local(0)])];
    let program = [&def_name("KEPT", &int(7))[..], &repeat(&op(op::LLESS, &[&local(0), &int(3)]), &round), &store(&int(8), &name("ALSO")), &give(&name("KEPT"))];
    assert_eq!(forgiven(&program).0, Ok(number(8)));
    // What somebody else has made is not touched.
    let mut bench = Bench::new(&[&def_name("KEEP", ONE), &method("MAIN", 0, &[&def_name("\\KEEP", &int(2))])]);
    assert!(matches!(bench.why("MAIN"), Why::Exists(_)));
    assert_eq!(bench.get("KEEP"), number(1));
}

#[test]
fn a_result_can_go_into_what_nobody_has() {
    let nobodys = op(op::INDEX, &[&package(&[ONE]), ZERO, NOWHERE]);
    let (answer, remarks) = forgiven(&[&store(&int(5), &nobodys), &give(ONE)]);
    assert_eq!(answer, Ok(number(1)));
    assert_eq!(remarks, ["a result goes into a value that nobody has (\\MAIN, TEST at 0x2b)"]);
    // Old tables have a number where they want no result.
    assert_eq!(forgiven(&[&store(&int(5), ONE), &give(ONE)]), (Ok(number(1)), vec![]));
}

#[test]
fn each_place_gets_one_line() {
    let mut bench = Bench::new(&[&method("MAIN", 0, &[&give(&one_more(&local(3)))])]);
    for _ in 0..5 {
        bench.get("MAIN");
    }
    assert_eq!(bench.remarks().len(), 1);
    bench.get("MAIN");
    assert_eq!(bench.remarks().len(), 0);
    // And there are not more of them than somebody might read.
    let many = store(&local(3), &local(0)).repeat(1000);
    bench.load(&[&method("MANY", 0, &[&many])]);
    bench.get("MANY");
    assert_eq!(bench.remarks().len(), 255);
}
