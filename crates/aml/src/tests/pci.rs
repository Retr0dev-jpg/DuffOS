//! From a pin of a device to a line of the computer, and the questions with a
//! UUID.

use super::asm::*;
use super::*;
use crate::code::op;
use crate::{Line, PCI_ROOT, PciRoot, Uuid};

const PCIE: u64 = 0x080a_d041;

/// One interrupt that goes by its level, the kind of descriptor being the
/// large one.
fn interrupt(flags: u8, gsi: u8) -> Bytes {
    buffer(&[0x89, 6, 0, flags, 1, gsi, 0, 0, 0, 0x79, 0])
}

fn entry(address: u64, pin: u64, source: &[u8], index: &[u8]) -> Bytes {
    package(&[&int(address), &int(pin), source, index])
}

/// A link device with its choice in the variable `\WIRE`.
fn link(called: &str, inside: &[&[u8]]) -> Bytes {
    // The number is at the fifth byte of the descriptor.
    let set = op(op::STORE, &[&op(op::DEREF_OF, &[&op(op::INDEX, &[&arg(0), &int(5), NOWHERE])]), &name("\\WIRE")]);
    let current = [store(&interrupt(9, 0), &local(0)), store(&name("\\WIRE"), &op(op::INDEX, &[&local(0), &int(5), NOWHERE])), give(&local(0))].concat();
    device(called, &[&def_name("_HID", &int(0x0f0c_d041)), &method("_SRS", 1, &[&set]), &method("_CRS", 0, &[&current]), &inside.concat()])
}

fn table() -> Bytes {
    let status = |value: u64| def_name("_STA", &int(value));
    let choices = buffer(&[0x89, 14, 0, 9, 3, 5, 0, 0, 0, 10, 0, 0, 0, 11, 0, 0, 0, 0x79, 0]);
    let routes = package(&[
        &entry(0x1_ffff, 0, ZERO, &int(17)),
        &entry(0x1_ffff, 1, &name("LNKA"), ZERO),
        // The function has no business there, but some tables name one.
        &entry(0x2_0001, 0, &name("LNKA"), ZERO),
        // The other way round, and a name that is a text.
        &entry(0x3_ffff, 0, ZERO, &name("LNKA")),
        &entry(0x3_ffff, 1, &text("\\_SB.PCI0.LNKA"), ZERO),
        // Nothing that anybody could use.
        &entry(0x4_ffff, 0, &name("GONE"), ZERO),
        &entry(0x4_ffff, 1, &name("OFF_"), ZERO),
        &entry(0x4_ffff, 2, &name("LNKA"), &int(1)),
        &entry(0x4_ffff, 3, &text("no name"), ZERO),
        &package(&[&int(0x5_ffff), ZERO]),
        &text("nothing"),
        &entry(0x5_ffff, 0, ZERO, ONES),
        &entry(0x1c_ffff, 0, ZERO, &int(19)),
        &entry(0x1c_ffff, 1, ZERO, &int(20)),
        &entry(0x1c_ffff, 2, ZERO, &int(21)),
        &entry(0x1c_ffff, 3, ZERO, &int(22)),
    ]);
    all(&[
        &def_name("\\WIRE", ZERO),
        &scope("\\_SB", &[
            &device("PCI0", &[
                &def_name("_HID", &int(PCIE)),
                &def_name("_BBN", &int(0)),
                &def_name("_PRT", &routes),
                &link("LNKA", &[&def_name("_PRS", &choices)]),
                &device("OFF_", &[&status(0), &def_name("_CRS", &interrupt(9, 5))]),
                &device("RP01", &[
                    &def_name("_ADR", &int(0x1c_0000)),
                    &def_name("_PRT", &package(&[&entry(0xffff, 0, ZERO, &int(33)), &entry(0xffff, 1, ZERO, &int(34))])),
                    &device("CARD", &[&def_name("_ADR", ZERO)]),
                ]),
                // The table is for two boards, and this is the second.
                &device("RP2A", &[&status(0), &def_name("_ADR", &int(0x1c_0001))]),
                &device("RP2B", &[&def_name("_ADR", &int(0x1c_0001)), &device("DOWN", &[&def_name("_ADR", &int(0x3_0002))])]),
                &device("BAD_", &[&def_name("_ADR", &int(0x1d_0000)), &def_name("_PRT", &text("none"))]),
            ]),
            &device("PCI1", &[&def_name("_HID", &text("PNP0A03")), &def_name("_SEG", ONE), &def_name("_BBN", &int(0x80))]),
            // The buses it passes on are 0x40 to 0x7f, and `_BBN` is wrong.
            &device("PCI2", &[
                &def_name("_HID", &text("ACPI0016")),
                &def_name("_CID", &int(PCIE)),
                &def_name("_BBN", ZERO),
                &def_name("_CRS", &buffer(&[0x88, 13, 0, 2, 12, 0, 0, 0, 0x40, 0, 0x7f, 0, 0, 0, 0x40, 0, 0x79, 0])),
            ]),
            &device("PCI3", &[&def_name("_HID", &int(PCIE)), &status(0)]),
            &device("PCI4", &[&def_name("_HID", &int(PCIE)), &def_name("_BBN", &int(0x100))]),
        ]),
    ])
}

fn low(gsi: u32) -> Result<Option<Line>, Why> {
    Ok(Some(Line { gsi, level: true, active_low: true }))
}

#[test]
fn the_buses_begin_where_the_tables_say() {
    let mut bench = Bench::new(&[&table()]);
    let roots = bench.machine.pci_roots(&mut bench.host);
    let roots: Vec<(String, u16, u8)> = roots.iter().map(|root| (bench.machine.path(root.node).to_string(), root.segment, root.bus)).collect();
    // One is not there, and the last has a number that no bus can have.
    assert_eq!(roots, [("\\_SB.PCI0".into(), 0, 0), ("\\_SB.PCI1".into(), 1, 0x80), ("\\_SB.PCI2".into(), 0, 0x40)]);
}

#[test]
fn a_function_has_its_object_below_its_bridges() {
    let mut bench = Bench::new(&[&table()]);
    let root = bench.machine.pci_roots(&mut bench.host)[0];
    let mut at = |way: &[(u8, u8)]| {
        let node = bench.machine.pci_node(&mut bench.host, &root, way)?;
        Some(bench.machine.path(node).to_string())
    };
    assert_eq!(at(&[]).as_deref(), Some("\\_SB.PCI0"));
    assert_eq!(at(&[(0x1c, 0)]).as_deref(), Some("\\_SB.PCI0.RP01"));
    assert_eq!(at(&[(0x1c, 0), (0, 0)]).as_deref(), Some("\\_SB.PCI0.RP01.CARD"));
    // Two are at the same place, and one of them is there.
    assert_eq!(at(&[(0x1c, 1)]).as_deref(), Some("\\_SB.PCI0.RP2B"));
    assert_eq!(at(&[(0x1c, 1), (3, 2)]).as_deref(), Some("\\_SB.PCI0.RP2B.DOWN"));
    assert_eq!((at(&[(1, 0)]), at(&[(0x1c, 2), (0, 0)]), at(&[(0x1c, 0), (0, 0), (0, 0)])), (None, None, None));
}

#[test]
fn a_pin_leads_to_a_line() {
    let mut bench = Bench::new(&[&table()]);
    let root = bench.machine.pci_roots(&mut bench.host)[0];
    let mut line = |way: &[(u8, u8)], pin| bench.machine.pci_line(&mut bench.host, &root, way, pin).map_err(|error| error.why);
    assert_eq!(line(&[(1, 0)], 1), low(17));
    // Every function of the device has the same lines.
    assert_eq!(line(&[(1, 7)], 1), low(17));
    // A bridge has lines for what is behind it; the pins it does not name go
    // on to the bus above, and so do those of a bridge that names none. They
    // are turned by the number of the device.
    assert_eq!((line(&[(0x1c, 0), (0, 0)], 1), line(&[(0x1c, 0), (0, 0)], 2)), (low(33), low(34)));
    assert_eq!((line(&[(0x1c, 0), (0, 0)], 3), line(&[(0x1c, 0), (1, 0)], 4)), (low(21), low(19)));
    assert_eq!((line(&[(0x1c, 1), (3, 2)], 1), line(&[(0x1c, 1), (3, 2)], 2)), (low(22), low(19)));
    // One that has no object at all, with another behind it.
    assert_eq!(line(&[(0x1c, 5), (1, 0), (2, 0)], 1), low(22));
    // Nothing is known, or it makes no sense.
    for (way, pin) in [(&[(6, 0)][..], 1), (&[(1, 0)], 0), (&[(1, 0)], 5), (&[(1, 0)], 255), (&[], 1), (&[(5, 0)], 1), (&[(4, 0)], 4)] {
        assert_eq!(line(way, pin), Ok(None), "{way:?} {pin}");
    }
    // Links that are not there. Nobody guesses further up what they could be.
    assert_eq!((line(&[(4, 0)], 1), line(&[(4, 0)], 2)), (Ok(None), Ok(None)));
    assert_eq!(line(&[(0x1d, 0), (0, 0)], 1), Err(Why::WrongKind { wanted: "a package", found: "a text" }));
}

#[test]
fn a_link_that_is_not_set_is_set_once() {
    let mut bench = Bench::new(&[&table()]);
    let root = bench.machine.pci_roots(&mut bench.host)[0];
    let way = [(2, 0)];
    let line = |bench: &mut Bench, way: &[(u8, u8)], pin| bench.machine.pci_line(&mut bench.host, &root, way, pin).map_err(|error| error.why);
    // Ten and eleven are better than five, which an old device may have. The
    // rest is what the table says about its line.
    let high = |gsi| Ok(Some(Line { gsi, level: true, active_low: false }));
    assert_eq!(line(&mut bench, &way, 1), high(10));
    assert_eq!(bench.get("WIRE"), number(10));
    // From then on it stays, also for the others on it.
    bench.load(&[&store(&int(11), &name("WIRE"))]);
    for (way, pin) in [((2, 0), 1), ((1, 0), 2), ((3, 0), 1), ((3, 0), 2)] {
        assert_eq!(line(&mut bench, &[way], pin), high(11), "{way:?} {pin}");
    }
    // It has one interrupt, and the table asks for the second.
    assert_eq!(line(&mut bench, &[(4, 0)], 3), Ok(None));
    assert_eq!(bench.get("WIRE"), number(11));
}

#[test]
fn a_link_says_what_it_can() {
    let status = |value: u64| def_name("_STA", &int(value));
    let one = |inside: &[&[u8]]| {
        let device = device("LNKX", inside);
        let mut bench = Bench::new(&[&def_name("\\WIRE", ZERO), &device, &device_with_route()]);
        let root = PciRoot { node: bench.machine.find("PCI0").unwrap(), segment: 0, bus: 0 };
        let line = bench.machine.pci_line(&mut bench.host, &root, &[(0, 0)], 1).map_err(|error| error.why);
        (line, bench.get("WIRE"))
    };
    fn device_with_route() -> Bytes {
        device("PCI0", &[&def_name("_PRT", &package(&[&entry(0xffff, 0, &name("LNKX"), ZERO)]))])
    }
    let set = method("_SRS", 1, &[&op(op::STORE, &[&op(op::SIZE_OF, &[&arg(0)]), &name("\\WIRE")])]);
    let old = |line: u8| buffer(&[0x23, 0, line, 0x18, 0x79, 0]);
    let line = |gsi| Ok(Some(Line { gsi, level: true, active_low: true }));
    // It is what it is, and nothing can be set.
    assert_eq!(one(&[&def_name("_CRS", &interrupt(0xd, 16))]), (line(16), number(0)));
    // One of two bytes says nothing about how the line is, and a PCI device
    // has only one way.
    let short = buffer(&[0x22, 0, 4, 0x79, 0]);
    assert_eq!(one(&[&def_name("_CRS", &short)]), (line(10), number(0)));
    assert_eq!(one(&[&set, &def_name("_PRS", &short)]), (line(10), number(5)));
    // It is off and remembers a number, which is among those it can have.
    let off = one(&[&status(9), &set, &def_name("_CRS", &old(2)), &def_name("_PRS", &old(0x0e))]);
    assert_eq!(off, (line(9), number(6)));
    // One that it cannot have, and it goes on to say so.
    let other = one(&[&status(9), &set, &def_name("_CRS", &old(0x80)), &def_name("_PRS", &old(0x0e))]);
    assert_eq!(other, (line(10), number(6)));
    // Nobody says what it can have, or it cannot be set: it is off, whatever
    // it remembers.
    assert_eq!(one(&[&status(9), &set, &def_name("_CRS", &old(2))]), (Ok(None), number(0)));
    assert_eq!(one(&[&status(9), &def_name("_CRS", &old(2)), &def_name("_PRS", &old(0x0e))]), (Ok(None), number(0)));
    // It never says what it is. What was set is then believed.
    assert_eq!(one(&[&set, &def_name("_CRS", &old(0)), &def_name("_PRS", &old(0x0e))]), (line(10), number(6)));
    assert_eq!(one(&[&set, &def_name("_PRS", &old(0x0e))]), (line(10), number(6)));
    // Nothing can be had.
    assert_eq!(one(&[]), (Ok(None), number(0)));
    assert_eq!(one(&[&set, &def_name("_PRS", &buffer(&[0x79, 0]))]), (Ok(None), number(0)));
    assert_eq!(one(&[&def_name("_PRS", &old(0x0e))]), (Ok(None), number(0)));
    assert_eq!(one(&[&def_name("_CRS", ONE)]).0, Err(Why::WrongKind { wanted: "a buffer", found: "a number" }));
}

/// `_OSC` that gives away `mask` of the third word, says `status` in the first
/// and counts in `\WIRE` how often it was asked in earnest.
fn osc(status: u64, mask: u64) -> Bytes {
    let word = |at: u64, called: &str| op(op::CREATE_DWORD_FIELD, &[&arg(3), &int(at), &name(called)]);
    let grant = [word(8, "CDW3"), op(op::AND, &[&name("CDW3"), &int(mask), &name("CDW3")])].concat();
    let earnest = when(&op(op::LNOT, &[&op(op::AND, &[&name("CDW1"), ONE, NOWHERE])]), &[&op(op::INCREMENT, &[&name("\\WIRE")])]);
    method("_OSC", 4, &[
        &word(0, "CDW1"),
        &earnest,
        &when(&op(op::LGREATER, &[&arg(2), &int(2)]), &[&grant]),
        &op(op::OR, &[&name("CDW1"), &int(status), &name("CDW1")]),
        &give(&arg(3)),
    ])
}

#[test]
fn the_firmware_leaves_what_it_does_not_need() {
    let ask = |inside: &[u8], wanted: &[u32]| {
        let mut bench = Bench::new(&[&def_name("\\WIRE", ZERO), &device("DEVI", &[inside])]);
        let device = bench.machine.find("DEVI").unwrap();
        let answer = bench.machine.negotiate(&mut bench.host, device, &PCI_ROOT, 0x1f, wanted).map_err(|error| error.why);
        (answer, bench.get("WIRE"))
    };
    assert_eq!(ask(&osc(0x10, 0x1e), &[0xff]), (Ok(Some(vec![0x1e])), number(1)));
    assert_eq!(ask(&osc(0, 0x1e), &[0]), (Ok(Some(vec![0])), number(1)));
    assert_eq!(ask(&osc(0, 0), &[]), (Ok(Some(vec![])), number(1)));
    // It knows nothing of this, and is not asked twice.
    for no in [2, 4, 8] {
        assert_eq!(ask(&osc(no, 0x1e), &[0xff]), (Ok(None), number(0)));
    }
    assert_eq!(ask(&[], &[1]), (Ok(None), number(0)));
    // Answers that are none.
    for answer in [ONE.to_vec(), buffer(&[]), buffer(&[0; 11]), buffer(&[0; 4]), buffer(&[0; 16]), text("yes")] {
        assert_eq!(ask(&method("_OSC", 4, &[&give(&answer)]), &[1]).0, Ok(None));
    }
    let (mut bench, _) = tables::loaded(Q35);
    let root = bench.machine.find("\\_SB.PCI0").unwrap();
    assert_eq!(bench.machine.negotiate(&mut bench.host, root, &PCI_ROOT, 0x1f, &[0x1f]).unwrap(), Some(vec![0x1e]));
    let other = Uuid([0; 16]);
    assert_eq!(bench.machine.negotiate(&mut bench.host, root, &other, 0x1f, &[0x1f]).unwrap(), None);
}

#[test]
fn a_processor_is_told_in_the_new_way_or_in_the_old_one() {
    // What it is told comes to stand in `\WIRE`.
    let old = method("_PDC", 1, &[&op(op::COPY_OBJECT, &[&arg(0), &name("\\WIRE")])]);
    let tell = |inside: &[&[u8]]| {
        let mut bench = Bench::new(&[&def_name("\\WIRE", ZERO), &part(op::PROCESSOR, &[&name("CPU0"), &[0], &[0, 0, 0, 0], &[0], &inside.concat()])]);
        let processor = bench.machine.find("CPU0").unwrap();
        (bench.machine.tell_processor(&mut bench.host, processor, 0x1b).unwrap(), bench.get("WIRE"))
    };
    let word = bytes(&[1, 0, 0, 0, 1, 0, 0, 0, 0x1b, 0, 0, 0]);
    assert_eq!(tell(&[&osc(0, 0), &old]), (true, number(1)));
    assert_eq!(tell(&[&osc(4, 0), &old]), (true, word.clone()));
    assert_eq!(tell(&[&old]), (true, word.clone()));
    // The new way fails, and the old one works.
    assert_eq!(tell(&[&method("_OSC", 4, &[&name("NOPE")]), &old]), (true, word));
    assert_eq!(tell(&[]), (false, number(0)));
    let mut bench = Bench::new(&[&device("CPU0", &[&method("_OSC", 4, &[&name("NOPE")])])]);
    let processor = bench.machine.find("CPU0").unwrap();
    assert!(bench.machine.tell_processor(&mut bench.host, processor, 0x1b).is_err());
}

#[test]
fn what_a_maker_has_added_can_be_asked_for() {
    // As a touchpad has it: function 1 gives the place of its description.
    let uuid = Uuid::parse("3CDFF6F7-4267-4555-AD05-B30A3D8938DE").unwrap();
    let is = |argument: u8, value: &[u8]| op(op::LEQUAL, &[&arg(argument), value]);
    let known = when(&is(0, &buffer(&uuid.0)), &[&when(&is(2, ZERO), &[&give(&buffer(&[3]))]), &when(&is(2, ONE), &[&give(&int(0x20))])]);
    let mut bench = Bench::new(&[
        &device("TPD0", &[&method("_DSM", 4, &[&known, &give(&buffer(&[0]))])]),
        // It knows more than it admits, and one that answers with a number.
        &device("SHY_", &[&method("_DSM", 4, &[&give(&buffer(&[2]))])]),
        &device("NUMB", &[&method("_DSM", 4, &[&give(&int(0x21))])]),
        &device("NONE", &[]),
    ]);
    let nothing = || Value::Package(vec![]);
    let Bench { machine, host } = &mut bench;
    let touchpad = machine.find("TPD0").unwrap();
    assert_eq!(machine.dsm(host, touchpad, &uuid, 1, 1, nothing()), Ok(Some(number(0x20))));
    assert_eq!(machine.dsm(host, touchpad, &uuid, 1, 2, nothing()), Ok(Some(bytes(&[0]))));
    let mut functions = |device: &str, uuid: &Uuid| {
        let device = machine.find(device).unwrap();
        machine.dsm_functions(host, device, uuid, 1).unwrap()
    };
    assert_eq!((functions("TPD0", &uuid), functions("TPD0", &PCI_ROOT)), (3, 0));
    assert_eq!((functions("SHY_", &uuid), functions("NUMB", &uuid), functions("NONE", &uuid)), (0, 0x21, 0));
}
