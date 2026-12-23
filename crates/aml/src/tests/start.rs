//! How the devices are got ready.

use super::asm::*;
use super::*;
use crate::code::op;

/// Puts a digit behind those that `TRAC` has already, so that the order can be
/// seen.
fn trace(digit: u64) -> Bytes {
    let shifted = op(op::SHIFT_LEFT, &[&name("\\TRAC"), &int(4), NOWHERE]);
    op(op::OR, &[&shifted, &int(digit), &name("\\TRAC")])
}

fn ini(digit: u64) -> Bytes {
    method("_INI", 0, &[&trace(digit)])
}

fn reg(digit: u64) -> Bytes {
    let which = op(op::ADD, &[&arg(0), &int(digit), NOWHERE]);
    let shifted = op(op::SHIFT_LEFT, &[&name("\\TRAC"), &int(4), NOWHERE]);
    method("_REG", 2, &[&when(&arg(1), &[&op(op::OR, &[&shifted, &which, &name("\\TRAC")])])])
}

#[test]
fn the_devices_that_are_there_are_got_ready_from_the_root_down() {
    let status = |value: u64| def_name("_STA", &int(value));
    let mut bench = Bench::new(&[
        &def_name("TRAC", ZERO),
        &scope("\\_SB", &[
            &device("ZZZZ", &[&ini(3), &device("IN_A", &[&ini(4)])]),
            // Not there, and nothing below it either.
            &device("GONE", &[&status(0), &ini(0xa), &device("IN_B", &[&ini(0xb)])]),
            // Not there, and what is below works.
            &device("HALF", &[&status(8), &ini(0xc), &device("IN_C", &[&ini(5)])]),
            // Nobody knows.
            &device("FAIL", &[&method("_STA", 0, &[&give(&name("NOPE"))]), &ini(0xd), &device("IN_D", &[&ini(6)])]),
            &part(op::PROCESSOR, &[&name("CPU0"), &[0], &[0, 0, 0, 0], &[0], &ini(7)]),
            &device("TEXT", &[&method("_STA", 0, &[&give(&text("15"))]), &ini(8)]),
            &device("NONE", &[&method("_STA", 0, &[&store(ONES, &name("\\ASKD"))])]),
            &ini(2),
        ]),
        &scope("\\_TZ", &[&ini(9), &part(op::THERMAL_ZONE, &[&name("ZONE"), &ini(0xe)])]),
        // Nobody runs it there.
        &scope("\\_GPE", &[&ini(0xf)]),
        &def_name("ASKD", ZERO),
        &ini(1),
    ]);
    let started = bench.machine.start(&mut bench.host);
    assert!(started.faults.is_empty(), "{:?}", started.faults);
    assert_eq!(bench.get("TRAC"), number(0x12_3456_789e));
    assert_eq!((started.initialized, started.told, started.more_faults), (10, 0, 0));
    // One without anything that depends on it is not asked.
    assert_eq!(bench.get("ASKD"), number(0));
}

#[test]
fn a_method_that_fails_does_not_keep_the_others_from_running() {
    let bad: Vec<Bytes> = (0..12).map(|at| device(&format!("BA{at:02}"), &[&method("_INI", 0, &[&name("NOPE")])])).collect();
    let mut bench = Bench::new(&[&def_name("TRAC", ZERO), &bad.concat(), &device("GOOD", &[&ini(1)])]);
    let started = bench.machine.start(&mut bench.host);
    assert_eq!((started.initialized, started.faults.len(), started.more_faults), (1, 8, 4));
    assert!(started.faults[0].to_string().starts_with("NOPE names nothing (\\BA00._INI, TEST at "), "{}", started.faults[0]);
    assert_eq!(bench.get("TRAC"), number(1));
}

#[test]
fn all_together_get_only_so_much_time() {
    let slow: Vec<Bytes> = (0..20).map(|at| device(&format!("SL{at:02}"), &[&method("_INI", 0, &[&op(op::SLEEP, &[&int(1800)])])])).collect();
    let mut bench = Bench::new(&[&slow.concat()]);
    let started = bench.machine.start(&mut bench.host);
    // Eight times 1.8 seconds, and the ninth has 0.6 left.
    assert_eq!(started.initialized, 8);
    assert_eq!(started.faults.iter().map(|error| error.why.clone()).collect::<Vec<_>>(), [Why::TooLong, Why::TooLong]);
    assert_eq!(bench.host.now, 15_000 * 10_000);
    // Whoever comes later has all of its time again.
    assert_eq!(bench.machine.limits.time_ms, Limits::default().time_ms);
}

#[test]
fn devices_are_told_when_their_regions_can_be_used() {
    let own = |space: u8| region("REGI", space, ZERO, &int(16));
    let mut bench = Bench::new(&[
        &def_name("TRAC", ZERO),
        &scope("\\_SB", &[
            &device("EC0_", &[&def_name("_HID", &int(0x090c_d041)), &reg(0)]),
            &device("USER", &[&reg(1), &own(3)]),
            &device("PCI_", &[&reg(2), &own(2)]),
            // It has no region that this could be about.
            &device("NONE", &[&reg(4), &own(0)]),
            &ini(0xf),
            &device("LAST", &[&ini(0xe)]),
        ]),
    ]);
    // Before the start it is only noted: `\_SB._INI` comes first.
    let told = bench.machine.connect_region(&mut bench.host, 3).told + bench.machine.connect_region(&mut bench.host, 2).told;
    assert_eq!((told, bench.get("TRAC")), (0, number(0)));
    let started = bench.machine.start(&mut bench.host);
    assert_eq!((started.initialized, started.told), (2, 3));
    assert_eq!(bench.get("TRAC"), number(0xf_344e));
    // Afterwards at once, and each device once.
    assert_eq!(bench.machine.connect_region(&mut bench.host, 3).told, 0);
    bench.load(&[&store(ZERO, &name("TRAC")), &device("LATE", &[&reg(0), &own(5)])]);
    assert_eq!(bench.get("TRAC"), number(0));
    assert_eq!(bench.machine.connect_region(&mut bench.host, 5).told, 1);
    assert_eq!(bench.get("TRAC"), number(5));
    // A table that comes later finds it all there.
    bench.load(&[&device("MORE", &[&reg(0), &own(3)]), &device("BAD_", &[&method("_REG", 2, &[&name("NOPE")]), &own(2)])]);
    assert_eq!(bench.get("TRAC"), number(0x53));
    assert!(bench.remarks()[0].starts_with("NOPE names nothing (\\BAD._REG, TEST at "));
}

#[test]
fn regions_are_found_before_a_method_changes_what_their_address_is_made_of() {
    let mut bench = Bench::new(&[
        &region("EARL", 0, &name("BASE"), &int(4)),
        &fields("EARL", BYTE, &[&named("EAR1", 8)]),
        &region("NEVE", 0, &name("NOPE"), &int(4)),
        &def_name("BASE", &int(0x2000)),
        &scope("\\_SB", &[&method("_INI", 0, &[&store(&int(0x3000), &name("BASE"))])]),
    ]);
    let started = bench.machine.start(&mut bench.host);
    assert_eq!((started.initialized, started.faults.len()), (1, 1));
    // The log has to say which region that is.
    assert_eq!(started.faults[0].to_string(), "NOPE names nothing (TEST at 0x45)");
    assert_eq!(bench.get("BASE"), number(0x3000));
    bench.get("EAR1");
    assert_eq!(bench.host.log[0].address, 0x2000);
}

#[test]
fn a_table_that_comes_while_the_devices_are_started_is_not_forgotten() {
    let more = loading::whole(b"SSDT", "More", &[&device("MORE", &[&region("REGI", 2, ZERO, &int(16)), &reg(0)])]);
    let mut bench = Bench::new(&[
        &def_name("TRAC", ZERO),
        &def_name("BUFF", &buffer(&more)),
        &device("DEVI", &[&method("_INI", 0, &[&op(op::LOAD, &[&name("BUFF"), NOWHERE])])]),
    ]);
    bench.machine.connect_region(&mut bench.host, 2);
    let started = bench.machine.start(&mut bench.host);
    assert_eq!((started.initialized, started.told, started.faults.len()), (1, 1, 0));
    assert_eq!(bench.get("TRAC"), number(2));
}
