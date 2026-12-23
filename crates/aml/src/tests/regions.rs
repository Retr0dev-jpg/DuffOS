//! Regions and their fields: which accesses a table causes, one by one. What
//! is expected in memory is what the reference interpreter did with the same
//! table, shown by its own log of accesses.

use super::asm::*;
use super::*;
use crate::code::op;
use crate::testing::Access;
use crate::{Fault, Space};

const PCI_1F: Space = Space::PciConfig { bus: 0, device: 0x1f, function: 0 };

/// What was done to the computer since the last call: `r4 0x10000 = 0x0` for
/// four bytes that were read, `w` for those that were written.
fn done(bench: &mut Bench) -> Vec<String> {
    let line = |access: Access| format!("{}{} {:#x} = {:#x}", if access.write { "w" } else { "r" }, access.bytes, access.address, access.value);
    bench.host.log.drain(..).map(line).collect()
}

/// A region of 18 bytes with fields of all kinds.
fn table() -> Bytes {
    all(&[
        &def_name("FADR", &int(0x1_0000)),
        &def_name("FLEN", &int(0x12)),
        &region("MEMO", 0, &name("FADR"), &name("FLEN")),
        &fields("MEMO", DWORD, &[&named("AAAA", 12), &named("BBBB", 40), &unnamed(4), &named("BANK", 8), &named("DDDD", 64), &named("EEEE", 16), &named("FFFF", 16), &named("GGGG", 1)]),
        &fields("MEMO", QWORD, &[&unnamed(12), &named("QQQQ", 60), &named("WIDE", 72)]),
        &fields("MEMO", ANY, &[&named("ANY1", 12), &named("ANY2", 20), &named("ANY3", 32)]),
        &fields("MEMO", BYTE, &[&unnamed(8), &access_as(WORD), &unnamed(16), &named("AS32", 32), &named("AS08", 8)]),
        &bank_fields("MEMO", "BANK", &int(5), WORD | WITH_ONES, &[&unnamed(32), &named("KKKK", 4), &named("LLLL", 20)]),
        &bank_fields("MEMO", "BANK", &int(0x105), WORD, &[&named("OVER", 4)]),
        &region("REGS", 0, &int(0x70), &int(4)),
        &fields("REGS", BYTE, &[&named("INDX", 8), &named("DATA", 8), &named("SHRT", 4), &unnamed(4), &named("DAT2", 8)]),
        &index_fields("INDX", "DATA", BYTE | WITH_ZEROS, &[&unnamed(128), &unnamed(3), &named("IIII", 7), &named("JJJJ", 8)]),
        &index_fields("INDX", "DATA", WORD, &[&unnamed(128), &unnamed(3), &named("XXXX", 7), &named("YYYY", 8)]),
        &index_fields("SHRT", "DAT2", BYTE, &[&unnamed(128), &named("NONE", 8)]),
        &method("LOOK", 0, &[&give(&name("EEEE"))]),
    ])
}

fn write(bench: &mut Bench, field: &str, value: Value) -> Result<Vec<String>, Why> {
    let text = &format!("W{}", &field[field.len() - 4..][..3]);
    bench.load(&[&method(text, 1, &[&store(&arg(0), &name(field))])]);
    bench.host.log.clear();
    bench.run(text, &[value]).map_err(|error| error.why).map(|_| done(bench))
}

fn read(bench: &mut Bench, field: &str) -> (Result<Value, Why>, Vec<String>) {
    bench.host.log.clear();
    let value = bench.run(field, &[]).map_err(|error| error.why);
    (value, done(bench))
}

#[test]
fn a_field_is_read_with_accesses_of_its_width() {
    let mut bench = Bench::new(&[&table()]);
    assert_eq!(bench.host.log, []);
    for at in 0..20 {
        bench.host.set(Space::Memory, 0x1_0000 + at, 1, 0x10 + at);
    }
    let mut check = |field, value: u64, log: &[&str]| {
        let (found, done) = read(&mut bench, field);
        assert_eq!((found, done), (Ok(number(value)), log.iter().map(|line| line.to_string()).collect()), "{field}");
    };
    check("AAAA", 0x110, &["r4 0x10000 = 0x13121110"]);
    check("BBBB", 0x61_5141_3121, &["r4 0x10000 = 0x13121110", "r4 0x10004 = 0x17161514"]);
    check("DDDD", 0x1f1e_1d1c_1b1a_1918, &["r4 0x10008 = 0x1b1a1918", "r4 0x1000c = 0x1f1e1d1c"]);
    check("QQQQ", 0x0181_7161_5141_3121, &["r8 0x10000 = 0x1716151413121110", "r8 0x10008 = 0x1f1e1d1c1b1a1918"]);
    check("ANY3", 0x1716_1514, &["r1 0x10004 = 0x14", "r1 0x10005 = 0x15", "r1 0x10006 = 0x16", "r1 0x10007 = 0x17"]);
    check("AS32", 0x1615_1413, &["r2 0x10002 = 0x1312", "r2 0x10004 = 0x1514", "r2 0x10006 = 0x1716"]);
}

#[test]
fn what_lies_beside_a_field_stays_unless_the_table_says_something_else() {
    let mut bench = Bench::new(&[&table()]);
    let mut check = |field, value: Value, log: &[&str]| {
        let done = write(&mut bench, field, value);
        assert_eq!(done, Ok(log.iter().map(|line| line.to_string()).collect()), "{field}");
    };
    check("AAAA", number(0xabc), &["r4 0x10000 = 0x0", "w4 0x10000 = 0xabc"]);
    check("BBBB", number(0x11_2233_4455), &["r4 0x10000 = 0xabc", "w4 0x10000 = 0x34455abc", "r4 0x10004 = 0x0", "w4 0x10004 = 0x11223"]);
    // All bits of the access are its own: there is nothing to be read before.
    check("DDDD", number(5), &["w4 0x10008 = 0x5", "w4 0x1000c = 0x0"]);
    check("ANY2", number(0x12345), &["r1 0x10001 = 0x5a", "w1 0x10001 = 0x5a", "w1 0x10002 = 0x34", "w1 0x10003 = 0x12"]);
    check("AS08", number(0x12), &["r2 0x10006 = 0x1", "w2 0x10006 = 0x1201"]);
    // What is too much is left out, what is missing is 0.
    check("EEEE", number(0xf_ffff), &["r4 0x10010 = 0x0", "w4 0x10010 = 0xffff"]);
    check("QQQQ", bytes(&[0xff]), &["r8 0x10000 = 0x1201122312345abc", "w8 0x10000 = 0xffabc", "r8 0x10008 = 0x5", "w8 0x10008 = 0x0"]);
}

#[test]
fn a_register_is_chosen_before_each_access() {
    let mut bench = Bench::new(&[&table()]);
    let lines = |log: &[&str]| -> Vec<String> { log.iter().map(|line| line.to_string()).collect() };
    let chosen = ["w1 0x70 = 0x10", "w1 0x71 = 0xf8", "w1 0x70 = 0x11", "w1 0x71 = 0x3"];
    assert_eq!(write(&mut bench, "IIII", number(0x7f)), Ok(lines(&chosen)));
    let (value, log) = read(&mut bench, "IIII");
    assert_eq!((value, log), (Ok(number(0x60)), lines(&["w1 0x70 = 0x10", "r1 0x71 = 0x3", "w1 0x70 = 0x11", "r1 0x71 = 0x3"])));
    // The number is that of the byte, however wide the access is.
    let wide = ["w1 0x70 = 0x10", "r1 0x71 = 0x3", "w1 0x70 = 0x10", "w1 0x71 = 0x3", "w1 0x70 = 0x12", "r1 0x71 = 0x3", "w1 0x70 = 0x12", "w1 0x71 = 0x1"];
    assert_eq!(write(&mut bench, "YYYY", number(0x5a)), Ok(lines(&wide)));

    let bank = ["r4 0x10004 = 0x0", "w4 0x10004 = 0x5000000", "w2 0x10004 = 0xfff3"];
    assert_eq!(write(&mut bench, "KKKK", number(3)), Ok(lines(&bank)));
    bench.host.set(Space::Memory, 0x1_0004, 4, 0);
    let bank = [
        "r4 0x10004 = 0x0",
        "w4 0x10004 = 0x5000000",
        "w2 0x10004 = 0x345f",
        "r4 0x10004 = 0x500345f",
        "w4 0x10004 = 0x500345f",
        "w2 0x10006 = 0xff12",
    ];
    assert_eq!(write(&mut bench, "LLLL", number(0x1_2345)), Ok(lines(&bank)));
    bench.host.set(Space::Memory, 0x1_0004, 4, 0);
    let bank = ["r4 0x10004 = 0x0", "w4 0x10004 = 0x5000000", "r2 0x10004 = 0x0", "r4 0x10004 = 0x5000000", "w4 0x10004 = 0x5000000", "r2 0x10006 = 0x500"];
    assert_eq!(read(&mut bench, "LLLL"), (Ok(number(0)), lines(&bank)));

    // The number of a register that its register has no room for would choose
    // another one.
    let too_large = Why::BadValue("the number of a register is too large for the field it goes into");
    assert_eq!(read(&mut bench, "NONE"), (Err(too_large.clone()), vec![]));
    assert_eq!(read(&mut bench, "OVER"), (Err(too_large), vec![]));
    // A register that is wider than the accesses of whoever is behind it: all
    // that is not said is beside the field.
    let wide = |beside: u8| {
        let wide = all(&[&region("PORT", 1, &int(0x70), &int(8)), &fields("PORT", DWORD, &[&named("INDX", 32), &named("DATA", 32)])]);
        Bench::new(&[&wide, &index_fields("INDX", "DATA", BYTE | beside, &[&named("AAAA", 3), &unnamed(5), &named("BBBB", 8)])])
    };
    assert_eq!(write(&mut wide(WITH_ONES), "AAAA", number(2)), Ok(lines(&["w4 0x70 = 0x0", "w4 0x74 = 0xfffffffa"])));
    assert_eq!(write(&mut wide(WITH_ONES), "BBBB", number(2)), Ok(lines(&["w4 0x70 = 0x1", "w4 0x74 = 0xffffff02"])));
    assert_eq!(write(&mut wide(WITH_ZEROS), "AAAA", number(2)), Ok(lines(&["w4 0x70 = 0x0", "w4 0x74 = 0x2"])));
    let mut bench = wide(0);
    bench.host.set(Space::Io, 0x74, 4, 0x1234_5678);
    assert_eq!(write(&mut bench, "AAAA", number(2)), Ok(lines(&["w4 0x70 = 0x0", "r4 0x74 = 0x12345678", "w4 0x70 = 0x0", "w4 0x74 = 0x1234567a"])));
    let mut bench = wide(0);
    bench.host.set(Space::Io, 0x74, 4, 0x1234_5678);
    assert_eq!(read(&mut bench, "BBBB").0, Ok(number(0x78)));
}

#[test]
fn an_access_goes_over_the_end_only_if_it_begins_before_it() {
    let mut bench = Bench::new(&[&table()]);
    // Two bytes are left for an access of four.
    assert_eq!(read(&mut bench, "LOOK"), (Ok(number(0)), vec!["r4 0x10010 = 0x0".to_string()]));
    let remark = bench.remarks().remove(0);
    assert!(remark.starts_with("an access of 4 bytes goes over the end of a region with 18 (\\LOOK, TEST at "), "{remark}");
    assert!(read(&mut bench, "FFFF").0.is_ok());
    assert_eq!(read(&mut bench, "GGGG"), (Err(Why::BeyondEnd { index: 23, length: 18 }), vec![]));
    let wide = ["r8 0x10008 = 0x0", "w8 0x10008 = 0xffffffffffffff00", "r8 0x10010 = 0x0", "w8 0x10010 = 0xffff"];
    assert_eq!(write(&mut bench, "WIDE", bytes(&[0xff; 9])).unwrap(), wide);
    // A region without any bytes, and one at the end of all addresses.
    bench.load(&[
        &region("NULL", 0, &int(0x1000), ZERO),
        &fields("NULL", BYTE, &[&named("NUL1", 8)]),
        &region("LAST", 0, &int(u64::MAX), &int(16)),
        &fields("LAST", BYTE, &[&named("LAS1", 8), &named("LAS2", 8)]),
        &region("HUGE", 0, &int(16), ONES),
        &fields("HUGE", QWORD, &[&named("HUG1", 64)]),
    ]);
    assert_eq!(read(&mut bench, "NUL1").0, Err(Why::BeyondEnd { index: 0, length: 0 }));
    assert_eq!(read(&mut bench, "LAS1").0, Ok(number(0)));
    assert_eq!(read(&mut bench, "LAS2").0, Err(Why::BadValue("a region that goes over the last address")));
    assert_eq!(read(&mut bench, "HUG1").0, Ok(number(0)));
}

#[test]
fn a_field_is_a_number_if_it_fits_into_one() {
    let table = all(&[
        &region("MEMO", 0, &int(0x1000), &int(64)),
        &fields("MEMO", BYTE, &[&named("TINY", 1), &unnamed(7), &named("BIT3", 33), &unnamed(23), &named("BIT6", 64), &named("BIT7", 65), &named("ZERO", 0)]),
        &method("SUM_", 0, &[&give(&op(op::ADD, &[&name("TINY"), &name("BIT6"), NOWHERE]))]),
        &method("COPY", 0, &[&op(op::COPY_OBJECT, &[&int(0x1_0000_0007), &name("BIT3")]), &give(&name("BIT3"))]),
        &method("MORE", 0, &[&op(op::INCREMENT, &[&name("BIT6")])]),
    ]);
    for (revision, wide) in [(1, false), (2, true)] {
        let mut bench = Bench::with(revision, Limits::default(), &[&table]);
        bench.host.set(Space::Memory, 0x1000, 8, 0x0103_5678_1235);
        bench.host.set(Space::Memory, 0x1008, 8, 0x8877_6655_4433_2211);
        bench.host.set(Space::Memory, 0x1010, 8, 0xff);
        assert_eq!(bench.get("TINY"), number(1));
        assert_eq!(bench.get("BIT3"), if wide { number(0x1_0356_7812) } else { bytes(&[0x12, 0x78, 0x56, 3, 1]) });
        assert_eq!(bench.get("BIT6"), if wide { number(0x8877_6655_4433_2211) } else { bytes(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]) });
        assert_eq!(bench.get("BIT7"), bytes(&[0xff, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert_eq!(bench.get("SUM_"), number(if wide { 0x8877_6655_4433_2212 } else { 0x4433_2212 }));
        // The kind of a field does not change, whatever is put into it.
        assert_eq!(bench.get("COPY"), if wide { number(0x1_0000_0007) } else { bytes(&[7, 0, 0, 0, 0]) });
        assert_eq!(bench.get("ZERO"), number(0));
        bench.host.log.clear();
        bench.get("MORE");
        // Read once and written once.
        assert_eq!(bench.host.log.len(), 16);
        assert_eq!(bench.host.get(Space::Memory, 0x1008, 8), if wide { 0x8877_6655_4433_2212 } else { 0x4433_2212 });
    }
}

#[test]
fn each_space_gets_the_accesses_it_can_have() {
    let list = [&unnamed(8)[..], &named("AAAA", 64)];
    let table = |space: u8| device("DEVI", &[&def_name("_ADR", &int(0x1f_0000)), &region("REGI", space, &int(0x41), &int(16)), &fields("REGI", BYTE, &list), &fields("REGI", QWORD, &[&named("BBBB", 64)])]);
    for (code, space, widths) in [
        // Memory is not read across a border that the access has not.
        (0, Space::Memory, &[(0x41, 1), (0x42, 2), (0x44, 4), (0x48, 1)][..]),
        (1, Space::Io, &[(0x41, 4), (0x45, 4)]),
        (2, PCI_1F, &[(0x41, 1), (0x42, 2), (0x44, 4), (0x48, 1)]),
        (3, Space::EmbeddedControl, &[(0x41, 1), (0x42, 1), (0x43, 1), (0x44, 1), (0x45, 1), (0x46, 1), (0x47, 1), (0x48, 1)]),
        (5, Space::Cmos, &[(0x41, 1), (0x42, 1), (0x43, 1), (0x44, 1), (0x45, 1), (0x46, 1), (0x47, 1), (0x48, 1)]),
    ] {
        let mut bench = Bench::new(&[&table(code)]);
        for at in 0..17 {
            bench.host.set(space, 0x41 + at, 1, at + 1);
        }
        assert_eq!(bench.get("DEVI.BBBB"), number(0x0807_0605_0403_0201));
        let found: Vec<(u64, u8)> = bench.host.log.iter().inspect(|access| assert_eq!(access.space, space)).map(|access| (access.address, access.bytes)).collect();
        assert_eq!(found, widths);
        assert_eq!(bench.get("DEVI.AAAA"), number(0x0908_0706_0504_0302));
        // Written the same way: each byte is where it was read.
        assert!(write(&mut bench, "\\DEVI.BBBB", number(0x1122_3344_5566_7788)).is_ok());
        assert_eq!(bench.host.get(space, 0x41, 8), 0x1122_3344_5566_7788);
    }
    for (code, name) in [(4, "a region on the SMBus"), (9, "a region on a serial bus"), (0x7f, "a region of fixed hardware"), (0xff, "a region of a kind that only the maker knows")] {
        let mut bench = Bench::new(&[&table(code)]);
        assert_eq!(read(&mut bench, "DEVI.AAAA"), (Err(Why::Unsupported(name)), vec![]));
    }
}

#[test]
fn the_host_can_refuse_an_access() {
    let faults = [(Fault::NoSuchSpace, "there is no way to it"), (Fault::Refused, "a table has no business there"), (Fault::TimedOut, "it does not answer")];
    for (fault, words) in faults {
        let mut bench = Bench::new(&[&table(), &method("BOTH", 0, &[&store(ONE, &name("FADR")), &store(ONE, &name("AAAA")), &store(&int(2), &name("FADR"))])]);
        bench.host.faults.push((Space::Memory, fault));
        let error = bench.run("AAAA", &[]).unwrap_err();
        assert_eq!(error.why, Why::Access { space: Space::Memory, address: 0x1_0000, fault });
        assert!(error.to_string().starts_with(&format!("memory 0x10000: {words}")), "{error}");
        // The method ends where that happened.
        assert!(bench.run("BOTH", &[]).is_err());
        assert_eq!(bench.get("FADR"), number(1));
    }
    // A table that is loaded goes on behind it.
    let mut bench = Bench::new(&[&table()]);
    bench.host.faults.push((Space::Memory, Fault::Refused));
    let loaded = bench.load(&[&store(&name("AAAA"), &name("FADR")), &def_name("KEPT", ONE)]);
    assert_eq!((loaded.faults.len(), loaded.objects), (1, 1));
}

#[test]
fn a_region_may_lie_where_something_says_that_comes_later() {
    let mut bench = Bench::new(&[
        &region("EARL", 0, &name("BASE"), &call("SIZE", &[])),
        &fields("EARL", BYTE, &[&named("EAR1", 8)]),
        &def_name("BASE", &int(0x2000)),
        &region("RIGH", 0, &name("BASE"), &int(4)),
        &fields("RIGH", BYTE, &[&named("RIG1", 8)]),
        &store(&int(0x3000), &name("BASE")),
        // The address of the last one is in a field of the one before it.
        &region("POIN", 0, &int(0x100), &int(4)),
        &fields("POIN", DWORD, &[&named("POI1", 32)]),
        &region("THER", 0, &op(op::ADD, &[&name("POI1"), &int(0x10), NOWHERE]), &int(4)),
        &fields("THER", BYTE, &[&named("THE1", 8)]),
        &method("SIZE", 0, &[&give(&int(4))]),
    ]);
    // What can be worked out is worked out where it stands, and that reads the
    // field. So a later change of the name does not matter.
    assert_eq!(done(&mut bench), ["r4 0x100 = 0x0"]);
    assert_eq!(read(&mut bench, "RIG1").1, ["r1 0x2000 = 0x0"]);
    assert_eq!(read(&mut bench, "EAR1").1, ["r1 0x3000 = 0x0"]);
    assert_eq!(read(&mut bench, "THE1").1, ["r1 0x10 = 0x0"]);
    // From then on it stays there.
    bench.load(&[&store(&int(0x4000), &name("BASE"))]);
    assert_eq!(read(&mut bench, "EAR1").1, ["r1 0x3000 = 0x0"]);

    // The name comes with another table, or not at all.
    let mut bench = Bench::new(&[&region("EARL", 0, &name("BASE"), &int(4)), &fields("EARL", BYTE, &[&named("EAR1", 8)])]);
    assert_eq!(bench.why("EAR1"), Why::NotFound(crate::Path::parse("BASE").unwrap()));
    bench.load(&[&def_name("BASE", &int(0x5000))]);
    assert_eq!(read(&mut bench, "EAR1").1, ["r1 0x5000 = 0x0"]);
}

#[test]
fn a_method_can_have_a_region_of_its_own() {
    let body = [
        &store(&int(0x20), &local(0))[..],
        &region("MINE", 1, &op(op::ADD, &[&arg(0), &local(0), NOWHERE]), &int(8)),
        &fields("MINE", BYTE, &[&named("MIN1", 8), &named("MIN2", 8)]),
        &store(&int(0x77), &local(0)),
        &store(&int(0x99), &arg(0)),
        &store(ONE, &name("MIN1")),
        &give(&name("MIN2")),
    ];
    let mut bench = Bench::new(&[&method("MAIN", 1, &body)]);
    assert_eq!(bench.run("MAIN", &[number(0x400)]), Ok(number(0xff)));
    assert_eq!(done(&mut bench), ["w1 0x420 = 0x1", "r1 0x421 = 0xff"]);
    assert_eq!(bench.run("MAIN", &[number(0x500)]), Ok(number(0xff)));
    assert_eq!(done(&mut bench), ["w1 0x520 = 0x1", "r1 0x521 = 0xff"]);
}

#[test]
fn a_device_behind_bridges_is_found_through_them() {
    let config = |seg: &str| all(&[&region(seg, 2, &int(0x40), &int(4)), &fields(seg, DWORD, &[&named("REG_", 32)])]);
    let address = |device: u64, function: u64| def_name("_ADR", &int(device << 16 | function));
    let host_bridge = |inside: &[&[u8]]| {
        scope("\\_SB", &[&device("PCI0", &[&def_name("_HID", &int(0x080a_d041)), &def_name("_CID", &int(0x030a_d041)), &method("_BBN", 0, &[&give(&int(0x20))]), &inside.concat()])])
    };
    let bridge = |inside: &[&[u8]]| device("BRDG", &[&address(0x1c, 4), &inside.concat()]);
    let below = |bus, device, function| Space::PciConfig { bus, device, function };
    let mut bench = Bench::new(&[&host_bridge(&[
        &config("HOST"),
        // Its place on the bus is worked out by a method, from a field.
        &region("NVS_", 0, &int(0x8000), &int(4)),
        &fields("NVS_", DWORD, &[&named("WHER", 32)]),
        &device("MOVE", &[&method("_ADR", 0, &[&give(&name("WHER"))]), &config("PCFG")]),
        &bridge(&[
            &config("PCFG"),
            &device("CARD", &[&address(0, 1), &config("PCFG"), &device("PORT", &[&def_name("_UID", ONE), &config("PCFG")])]),
            &device("NEXT", &[&address(3, 0), &device("DEEP", &[&address(5, 7), &config("PCFG")])]),
        ]),
    ])]);
    bench.host.set(Space::Memory, 0x8000, 4, 0x19_0002);
    // The first bridge leads to bus 0x31, the second to 0x32.
    let bridges = [below(0x20, 0x1c, 4), below(0x31, 3, 0)];
    for (at, bridge) in bridges.into_iter().enumerate() {
        bench.host.set(bridge, 0x0e, 1, if at == 0 { 0x81 } else { 1 });
        bench.host.set(bridge, 0x18, 4, 0x00ff_0030 | (0x31 + at as u64) << 8);
    }
    // What is behind the first one is a device, and no bridge.
    bench.host.set(below(0x31, 0, 1), 0x0e, 1, 0);
    for (path, space) in [
        ("REG", below(0x20, 0, 0)),
        ("MOVE.REG", below(0x20, 0x19, 2)),
        ("BRDG.REG", below(0x20, 0x1c, 4)),
        ("BRDG.CARD.REG", below(0x31, 0, 1)),
        // This one says of itself that it is no function of the bus.
        ("BRDG.CARD.PORT.REG", below(0x31, 0, 1)),
        ("BRDG.NEXT.DEEP.REG", below(0x32, 5, 7)),
    ] {
        bench.host.set(space, 0x40, 4, 0x1234_5678);
        assert_eq!(bench.get(&format!("\\_SB.PCI0.{path}")), number(0x1234_5678), "{path}");
        let last = bench.host.log.last().unwrap();
        assert_eq!((last.space, last.address, last.bytes), (space, 0x40, 4), "{path}");
        // The way is asked for once.
        bench.host.log.clear();
        bench.get(&format!("\\_SB.PCI0.{path}"));
        assert_eq!(bench.host.log.len(), 1);
    }

    // What cannot be there is not taken for what is at another place.
    let check = |table: Bytes, path: &str, why: Why| {
        let mut bench = Bench::new(&[&table]);
        assert_eq!(bench.why(path), why);
        assert!(bench.host.log.iter().all(|access| access.address < 0x40));
    };
    let card = device("CARD", &[&address(0, 0), &config("PCFG")]);
    check(host_bridge(&[&bridge(&[&card])]), "\\_SB.PCI0.BRDG.CARD.REG", Why::BadValue("a device behind a bridge that is not there"));
    let everywhere = device("CARD", &[&address(3, 0xffff), &config("PCFG")]);
    check(host_bridge(&[&everywhere]), "\\_SB.PCI0.CARD.REG", Why::BadValue("an _ADR that is no place on a PCI bus"));
    check(host_bridge(&[&def_name("_SEG", ONE), &config("PCFG")]), "\\_SB.PCI0.REG", Why::Unsupported("a PCI segment other than the first"));
    // Outside of any bridge it is on the first bus.
    let mut bench = Bench::new(&[&device("CARD", &[&address(2, 1), &config("PCFG")])]);
    bench.get("CARD.REG");
    assert_eq!(bench.host.log[0].space, below(0, 2, 1));
}

#[test]
fn a_region_can_be_one_of_the_computers_tables() {
    let mut table = vec![0x55; 44];
    table[..4].copy_from_slice(b"OEM1");
    table[10..16].copy_from_slice(b"MAKER\0");
    table[16..24].copy_from_slice(b"NAMED\0\0\0");
    let other = [&b"OEM1"[..], &[0; 40]].concat();
    let (table, other): (&'static [u8], &'static [u8]) = (table.leak(), other.leak());
    let of = |seg: &str, signature: &str, maker: &str, called: &str| op(op::DATA_REGION, &[&name(seg), &text(signature), &text(maker), &text(called)]);
    let mut bench = Bench { machine: Machine::new(2, Limits::default()), host: FakeHost::new() };
    bench.host.tables = vec![Q35, &[1, 2, 3], other, table];
    bench.load(&[
        &of("TABL", "OEM1", "MAKER", ""),
        &fields("TABL", DWORD, &[&unnamed(288), &named("LAST", 64), &named("BEHI", 32)]),
        &of("NAMD", "OEM1", "", "NAMED"),
        &fields("NAMD", BYTE, &[&named("SIGN", 32)]),
        &of("NONE", "OEM1", "MAKER", "NAME"),
        &fields("NONE", BYTE, &[&named("NON1", 32)]),
        &method("IN_M", 0, &[&of("TABL", "DSDT", "", ""), &fields("TABL", BYTE, &[&unnamed(32), &named("SIZE", 32)]), &give(&name("SIZE"))]),
        &method("WRIT", 0, &[&store(ZERO, &name("SIGN"))]),
    ]);
    assert_eq!(bench.get("LAST"), number(0x5555_5555_5555_5555));
    assert_eq!(bench.get("SIGN"), number(0x314d_454f));
    assert_eq!(bench.why("BEHI"), Why::BeyondEnd { index: 47, length: 44 });
    assert_eq!(bench.why("NON1"), Why::BadValue("this computer has no such table"));
    assert_eq!(bench.get("IN_M"), number(Q35.len() as u64));
    assert_eq!(bench.why("WRIT"), Why::BadValue("a table of the computer can only be read"));
    assert_eq!(bench.host.log, []);
}

#[test]
fn fields_can_be_behind_fields_but_not_without_end() {
    let step = |from: &str, to: &str| index_fields(from, from, BYTE, &[&named(to, 8)]);
    let names = ["LEV0", "LEV1", "LEV2", "LEV3", "LEV4", "LEV5"];
    let mut table = all(&[&region("PORT", 1, &int(0x70), &int(1)), &fields("PORT", BYTE, &[&named("LEV0", 8)])]);
    names.windows(2).take(4).for_each(|two| table.extend(step(two[0], two[1])));
    let mut bench = Bench::new(&[&table]);
    bench.host.set(Space::Io, 0x70, 1, 0);
    assert_eq!(bench.get("LEV4"), number(0));
    assert_eq!(bench.host.log.len(), 16);
    assert_eq!(bench.load(&[&step("LEV4", "LEV5")]).faults[0].why, Why::TooDeep);
    // Only fields of regions lead to others, and only regions have fields.
    let bad = |table: Bytes| Bench::new(&[&table_of_things()]).load(&[&table]).faults[0].why.clone();
    fn table_of_things() -> Bytes {
        all(&[&def_name("NUMB", ONE), &region("PORT", 1, &int(0x70), &int(2)), &fields("PORT", BYTE, &[&named("INDX", 8)])])
    }
    assert_eq!(bad(fields("NUMB", BYTE, &[&named("AAAA", 8)])), Why::WrongKind { wanted: "a region", found: "a value" });
    assert_eq!(bad(index_fields("INDX", "NUMB", BYTE, &[])), Why::WrongKind { wanted: "a field of a region", found: "a value" });
    assert_eq!(bad(bank_fields("INDX", "INDX", ONE, BYTE, &[])), Why::WrongKind { wanted: "a region", found: "a field of a region" });
    assert_eq!(bad(fields("PORT", 6, &[&named("AAAA", 8)])), Why::BadValue("a field with a width of access that is not known"));
    let wide = all(&[&fields("PORT", BYTE, &[&named("DATA", 72)]), &index_fields("INDX", "DATA", BYTE, &[&named("AAAA", 8)])]);
    let mut bench = Bench::new(&[&table_of_things(), &wide]);
    assert_eq!(bench.why("AAAA"), Why::BadValue("the register for the data of others has more than 64 bits"));
}

#[test]
fn the_firmware_is_kept_out_where_the_table_wants_it() {
    let table = all(&[
        &region("PORT", 1, &int(0x70), &int(2)),
        &fields("PORT", BYTE | LOCK, &[&named("SAFE", 8)]),
        &fields("PORT", BYTE, &[&unnamed(8), &named("FREE", 8)]),
        &method("BOTH", 0, &[&op(op::ACQUIRE, &[&name("\\_GL"), &[0xff, 0xff]]), &store(ONE, &name("SAFE")), &name("SAFE"), &op(op::RELEASE, &[&name("\\_GL")])]),
        &method("TAKE", 0, &[&give(&op(op::ACQUIRE, &[&name("\\_GL"), &[0x64, 0]]))]),
        &method("LEAV", 0, &[&op(op::ACQUIRE, &[&name("\\_GL"), &[0xff, 0xff]]), &op(op::ACQUIRE, &[&name("\\_GL"), &[0xff, 0xff]]), &name("NOPE")]),
    ]);
    let mut bench = Bench::new(&[&table]);
    assert_eq!(bench.get("SAFE"), number(0xff));
    assert_eq!((bench.host.locked, bench.host.lock_taken), (1, false));
    bench.get("FREE");
    assert_eq!(bench.host.locked, 1);
    // Whoever has it already does not take it again.
    assert!(bench.run("BOTH", &[]).is_ok());
    assert_eq!((bench.host.locked, bench.host.lock_taken), (2, false));
    // A method that forgets it does not keep it, nor one that fails.
    assert_eq!(bench.get("TAKE"), number(0));
    assert_eq!((bench.host.locked, bench.host.lock_taken), (3, false));
    assert!(bench.run("LEAV", &[]).is_err());
    assert_eq!((bench.host.locked, bench.host.lock_taken), (4, false));
    // Nor is it left when the host refuses what it was taken for.
    bench.host.faults.push((Space::Io, Fault::TimedOut));
    assert!(bench.run("SAFE", &[]).is_err());
    assert_eq!((bench.host.locked, bench.host.lock_taken), (5, false));
    bench.host.faults.clear();

    bench.host.lock_refused = true;
    bench.host.log.clear();
    assert_eq!(read(&mut bench, "SAFE"), (Err(Why::LockedOut), vec![]));
    assert_eq!(bench.get("TAKE"), number(u64::MAX));
    assert!(bench.run("FREE", &[]).is_ok());
}
