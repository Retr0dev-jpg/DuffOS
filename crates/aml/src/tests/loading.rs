//! Tables that load others, mutexes and notifications.

use super::asm::*;
use super::*;
use crate::code::op;
use crate::{Path, Space};

/// A table with its header, as a table finds it in memory.
pub fn whole(signature: &[u8; 4], called: &str, body: &[&[u8]]) -> Bytes {
    let body = body.concat();
    let mut table = vec![0; 36];
    table[..4].copy_from_slice(signature);
    table[4..8].copy_from_slice(&(36 + body.len() as u32).to_le_bytes());
    table[8] = 2;
    table[10..15].copy_from_slice(b"MAKER");
    table[16..16 + called.len()].copy_from_slice(called.as_bytes());
    table.extend(body);
    table[9] = 0u8.wrapping_sub(table.iter().fold(0, |sum, &byte| sum.wrapping_add(byte)));
    table
}

/// One with a fault in the middle, a package that names what comes later, and
/// a counter that says how often it was run.
fn extra() -> Bytes {
    let plus_one = op(op::INCREMENT, &[&name("\\CNTR")]);
    whole(b"SSDT", "Extra", &[&def_name("NEW1", &int(0x55)), &plus_one, &store(ONE, &name("NOPE")), &def_name("NEW2", &package(&[&name("NEW1"), &name("NEW3")])), &def_name("NEW3", &int(7))])
}

fn load(from: &[u8], to: &[u8]) -> Bytes {
    op(op::LOAD, &[from, to])
}

#[test]
fn a_table_can_be_loaded_out_of_a_buffer_or_out_of_memory() {
    let extra = extra();
    let size = int(extra.len() as u64);
    for from in ["BUFF", "MEMO", "WHOL"] {
        let mut bench = Bench::new(&[
            &def_name("CNTR", ZERO),
            &def_name("DONE", ZERO),
            &def_name("BUFF", &buffer(&extra)),
            &region("MEMO", 0, &int(0x1_0003), &size),
            &fields("MEMO", BYTE, &[&named("WHOL", 8 * extra.len())]),
            &method("MAIN", 0, &[&store(&load(&name(from), &name("DONE")), &local(0)), &give(&local(0))]),
        ]);
        for (at, &byte) in extra.iter().enumerate() {
            bench.host.set(Space::Memory, 0x1_0003 + at as u64, 1, u64::from(byte));
        }
        let objects = bench.machine.objects();
        assert_eq!(bench.get("MAIN"), number(u64::MAX), "{from}");
        assert_eq!((bench.get("DONE"), bench.get("CNTR")), (number(u64::MAX), number(1)));
        // What it has made stays, and what was wrong in it is no fault of the
        // method that has loaded it.
        assert_eq!(bench.machine.objects(), objects + 3);
        assert_eq!(bench.get("NEW2"), Value::Package(vec![number(0x55), number(7)]));
        assert_eq!(bench.remarks(), ["a statement of a table was passed over: NOPE names nothing (SSDT \"Extra\" at 0x33)"]);
        // Loaded again it is left out, but whoever loads it has what it wants.
        assert_eq!((bench.get("MAIN"), bench.get("CNTR")), (number(u64::MAX), number(1)));
        assert_eq!(bench.machine.objects(), objects + 3);
        assert!(bench.remarks()[0].starts_with("SSDT \"Extra\" has been loaded before, and is not loaded again (\\MAIN, TEST at "));
    }
}

#[test]
fn what_is_no_table_is_not_loaded() {
    let good = extra();
    let mut short = good.clone();
    short[4..8].copy_from_slice(&35u32.to_le_bytes());
    let mut long = good.clone();
    long[4..8].copy_from_slice(&1000u32.to_le_bytes());
    let mut other = good.clone();
    other[..4].copy_from_slice(b"APIC");
    let run = |source: &[u8]| {
        let mut bench = Bench::new(&[
            &def_name("CNTR", ZERO),
            &def_name("NUMB", ONE),
            &region("PORT", 1, &int(0x100), &int(0x1000)),
            &region("MEMO", 0, &int(0x100), &int(0x1000)),
            &method("MAIN", 0, &[&store(source, &local(0)), &give(&load(source, &local(1)))]),
            &method("CONT", 0, &[&load(source, NOWHERE), &give(&name("CNTR"))]),
        ]);
        let answer = bench.run("CONT", &[]).map_err(|error| error.why);
        (answer, bench.remarks())
    };
    assert_eq!(run(&buffer(&good)).0, Ok(number(1)));
    let shorter = Why::BadValue("a table that is shorter than its header");
    assert_eq!(run(&buffer(&short)).0, Err(shorter.clone()));
    assert_eq!(run(&buffer(&[])).0, Err(shorter.clone()));
    assert_eq!(run(&name("MEMO")).0, Err(shorter));
    assert_eq!(run(&buffer(&long)).0, Err(Why::BeyondEnd { index: 999, length: good.len() }));
    assert_eq!(run(&buffer(&other)).0, Err(Why::BadValue("a table is loaded that is no SSDT")));
    assert_eq!(run(&name("PORT")).0, Err(Why::BadValue("a table is loaded from a region that is not in memory")));
    assert_eq!(run(&name("NUMB")).0, Err(Why::WrongKind { wanted: "a buffer or a region of memory", found: "a number" }));
    // Linux takes these two all the same.
    let mut unsigned = good.clone();
    unsigned[..4].fill(0);
    let (answer, remarks) = run(&buffer(&unsigned));
    assert_eq!(answer, Ok(number(1)));
    assert!(remarks[0].starts_with("the checksum of SSDT \"Extra\" is wrong"), "{remarks:?}");
}

#[test]
fn one_of_the_computers_tables_can_be_loaded_by_its_name() {
    let body = [&def_name("DEEP", &int(5))[..], &def_name("TOLD", &name("^MINE"))];
    let table: &'static [u8] = whole(b"OEM1", "Second", &body).leak();
    let ask = |signature: &str, called: &str, below: &str, to: &str, value: &[u8]| {
        give(&op(op::LOAD_TABLE, &[&text(signature), &text("MAKER"), &text(called), &text(below), &text(to), value]))
    };
    let mut bench = Bench { machine: Machine::new(2, Limits::default()), host: FakeHost::new() };
    bench.host.tables = vec![Q35, whole(b"OEM1", "First", &[&def_name("BAD_", ONE)]).leak(), table];
    bench.load(&[
        &def_name("MINE", ONE),
        &device("DEVI", &[&def_name("MINE", ONE), &device("SUB_", &[])]),
        &method("GOOD", 0, &[&ask("OEM1", "Second", "\\DEVI.SUB", "\\DEVI.MINE", &int(0x77))]),
        &method("NONE", 0, &[&ask("OEM1", "Third", "", "", ZERO)]),
        &method("LONG", 0, &[&ask("OEM12", "Second", "", "", ZERO)]),
        &method("LOST", 0, &[&ask("OEM1", "Second", "\\GONE", "", ZERO)]),
    ]);
    assert_eq!((bench.get("NONE"), bench.get("LONG")), (number(0), number(0)));
    assert_eq!(bench.why("LOST"), Why::NotFound(Path::parse("\\GONE").unwrap()));
    assert_eq!(bench.get("GOOD"), number(u64::MAX));
    assert_eq!(bench.get("DEVI.SUB.DEEP"), number(5));
    // What it is told is put there when it is through.
    assert_eq!((bench.get("DEVI.SUB.TOLD"), bench.get("DEVI.MINE"), bench.get("MINE")), (number(1), number(0x77), number(1)));
    assert_eq!(bench.machine.find("BAD"), None);
    // A way without a beginning begins where the table is.
    let mut bench = Bench { machine: Machine::new(2, Limits::default()), host: FakeHost::new() };
    bench.host.tables = vec![table];
    bench.load(&[&def_name("MINE", ONE), &device("DEVI", &[&def_name("MINE", ONE)]), &method("GOOD", 0, &[&ask("OEM1", "Second", "DEVI", "MINE", &int(0x77))])]);
    assert_eq!(bench.get("GOOD"), number(u64::MAX));
    assert_eq!((bench.get("DEVI.MINE"), bench.get("MINE")), (number(0x77), number(1)));
}

#[test]
fn a_loaded_table_can_load_another_and_leave_early() {
    let third = whole(b"SSDT", "Third", &[&def_name("LAST", ONE), &give(ONE), &def_name("NOT_", ONE)]);
    let second = whole(b"SSDT", "Second", &[&load(&buffer(&third), NOWHERE), &def_name("AFTE", ONE)]);
    let program = all(&[&store(&int(5), &local(0)), &load(&buffer(&second), &local(1)), &give(&op(op::ADD, &[&local(0), ONE, NOWHERE]))]);
    let mut bench = Bench::new(&[&method("MAIN", 0, &[&program])]);
    // The method goes on where it was, and with what it had.
    assert_eq!(bench.get("MAIN"), number(6));
    assert_eq!((bench.get("LAST"), bench.get("AFTE")), (number(1), number(1)));
    assert_eq!(bench.machine.find("NOT"), None);
    assert_eq!(bench.remarks(), [] as [String; 0]);
    // The same while a table is loaded from outside.
    let mut bench = Bench::new(&[&load(&buffer(&second), NOWHERE), &def_name("MORE", ONE)]);
    assert_eq!((bench.get("LAST"), bench.get("AFTE"), bench.get("MORE")), (number(1), number(1), number(1)));
}

#[test]
fn a_table_that_does_not_end_ends_the_method_too() {
    let endless = whole(b"SSDT", "Loop", &[&def_name("KEPT", ONE), &repeat(ONE, &[])]);
    let table = [&method("MAIN", 0, &[&load(&buffer(&endless), NOWHERE), &give(ONE)])[..], &def_name("GOOD", &int(5))];
    let mut bench = Bench::with(2, Limits { steps: 10_000, ..Limits::default() }, &table);
    assert_eq!(bench.why("MAIN"), Why::TooManySteps);
    assert_eq!((bench.get("KEPT"), bench.get("GOOD")), (number(1), number(5)));
    // One that loads itself, each time with a byte changed, comes to an end as
    // well: 256 of them are different.
    let own = whole(b"SSDT", "Self", &[&def_name("BYTE", &int(5)), &op(op::INCREMENT, &[&name("\\CNTR")]), &op(op::INCREMENT, &[&op(op::INDEX, &[&name("\\BUFF"), &int(42), NOWHERE])]), &load(&name("\\BUFF"), NOWHERE)]);
    let mut bench = Bench::new(&[&def_name("CNTR", ZERO), &def_name("BUFF", &buffer(&own)), &method("MAIN", 0, &[&load(&name("\\BUFF"), NOWHERE)])]);
    assert!(bench.run("MAIN", &[]).is_ok());
    assert_eq!(bench.get("CNTR"), number(256));
}

#[test]
fn a_mutex_is_free_whenever_somebody_wants_it() {
    let acquire = |mutex: &str| op(op::ACQUIRE, &[&name(mutex), &[0xff, 0xff]]);
    let release = |mutex: &str| op(op::RELEASE, &[&name(mutex)]);
    let mut bench = Bench::new(&[
        &op(op::MUTEX, &[&name("LOW_"), &[1]]),
        &op(op::MUTEX, &[&name("HIGH"), &[3]]),
        &def_name("NUMB", ONE),
        &device("DEVI", &[]),
        &method("TWIC", 0, &[&acquire("HIGH"), &give(&acquire("HIGH"))]),
        // One method takes it and another gives it back.
        &method("TAKE", 0, &[&acquire("HIGH")]),
        &method("GIVE", 0, &[&release("HIGH")]),
        &method("MAIN", 0, &[&call("TAKE", &[]), &store(ONE, &name("NUMB")), &call("GIVE", &[]), &give(&int(2))]),
        &method("WRNG", 0, &[&acquire("HIGH"), &acquire("LOW_"), &release("HIGH"), &release("LOW_"), &release("LOW_"), &give(&int(3))]),
        &method("BAD_", 0, &[&acquire("DEVI")]),
    ]);
    assert_eq!(bench.get("TWIC"), number(0));
    assert_eq!(bench.get("MAIN"), number(2));
    assert_eq!(bench.remarks(), [] as [String; 0]);
    // Two things that other systems refuse, and which do no harm here.
    assert_eq!(bench.get("WRNG"), number(3));
    assert_eq!(bench.remarks().len(), 1);
    assert_eq!(bench.why("BAD"), Why::WrongKind { wanted: "a mutex", found: "a device" });
    // The host is not asked for any of these.
    assert_eq!(bench.host.locked, 0);
}

#[test]
fn the_tables_say_what_has_happened_to_a_device() {
    let notify = |device: &[u8], value: u64| op(op::NOTIFY, &[device, &int(value)]);
    let mut bench = Bench::new(&[
        &scope("\\_SB", &[&device("BAT0", &[]), &method("LOCA", 0, &[&device("GONE", &[]), &notify(&name("GONE"), 1)])]),
        &part(op::THERMAL_ZONE, &[&name("ZONE")]),
        &op(op::EVENT, &[&name("EVNT")]),
        &def_name("LIST", &package(&[&name("\\_SB.BAT0")])),
        &method("_GPE.XE02", 0, &[&notify(&name("\\_SB.BAT0"), 0x80), &notify(&name("ZONE"), 0x81), &notify(&name("\\_SB"), 0)]),
        &method("PASS", 1, &[&notify(&arg(0), 0x1_0000_0082)]),
        &method("REFE", 0, &[&call("PASS", &[&op(op::REF_OF, &[&name("ZONE")])]), &notify(&op(op::DEREF_OF, &[&op(op::INDEX, &[&name("LIST"), ZERO, NOWHERE])]), 3)]),
        &method("BAD_", 0, &[&notify(&name("EVNT"), 1)]),
        &method("MANY", 0, &[&repeat(ONE, &[&notify(&name("ZONE"), 1)])]),
    ]);
    let battery = bench.machine.find("\\_SB.BAT0").unwrap();
    let zone = bench.machine.find("ZONE").unwrap();
    let all_devices = bench.machine.find("\\_SB").unwrap();
    assert!(bench.run("_GPE.XE02", &[]).is_ok() && bench.run("REFE", &[]).is_ok());
    assert_eq!(bench.machine.take_notifications(), [(battery, 0x80), (zone, 0x81), (all_devices, 0), (zone, 0x82), (battery, 3)]);
    assert_eq!(bench.machine.take_notifications(), []);
    assert_eq!(bench.why("BAD"), Why::WrongKind { wanted: "a device", found: "an event" });
    // The device is gone with the method.
    assert!(bench.run("\\_SB.LOCA", &[]).is_ok());
    assert_eq!(bench.machine.take_notifications(), []);
    // Nobody listens, and yet there is an end.
    assert_eq!(bench.why("MANY"), Why::TooManySteps);
    assert_eq!(bench.machine.take_notifications().len(), 256);
    assert!(bench.remarks()[0].starts_with("there are too many notifications, and one was lost"));
}
