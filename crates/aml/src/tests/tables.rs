//! The tables of QEMU, as its two kinds of computers have them.

use super::asm::all;
use super::*;
use crate::testing::Access;
use crate::{Space, Trigger, Uuid};

pub const Q35: &[u8] = include_bytes!("../../tests/tables/q35-dsdt.aml");
pub const PC: &[u8] = include_bytes!("../../tests/tables/pc-dsdt.aml");

/// A machine that has read a whole table with its header.
fn loaded(table: &'static [u8]) -> (Bench, Loaded) {
    let mut bench = Bench { machine: Machine::new(table[8], Limits::default()), host: FakeHost::new() };
    let loaded = bench.machine.load(&mut bench.host, "DSDT", &table[36..]).unwrap();
    bench.balanced();
    (bench, loaded)
}

#[test]
fn the_tables_of_qemu_are_read_without_a_fault() {
    for (table, objects) in [(Q35, 247), (PC, 344)] {
        let (mut bench, loaded) = loaded(table);
        assert_eq!((loaded.objects, loaded.faults, loaded.more_faults), (objects, vec![], 0));
        assert_eq!(bench.remarks(), [] as [String; 0]);
        // The nine names that are always there, and the root.
        assert_eq!(bench.machine.objects(), objects as usize + 10);
        assert!(bench.machine.held_bytes() < 128 * 1024);
        // Nothing is asked of the computer yet.
        assert!(bench.host.log.is_empty());
    }
}

#[test]
fn the_values_that_switch_the_computer_off_are_found() {
    for table in [Q35, PC] {
        let (mut bench, _) = loaded(table);
        let zeros = Value::Package(vec![number(0), number(0), number(0), number(0)]);
        assert_eq!(bench.get("\\_S5"), zeros);
        assert_eq!(bench.get("\\_S3").elements().unwrap()[..2], [number(1), number(1)]);
    }
}

#[test]
fn each_line_of_a_slot_leads_to_a_device_that_joins_it_to_an_interrupt() {
    for table in [Q35, PC] {
        let (mut bench, _) = loaded(table);
        let routes = bench.get("\\_SB.PCI0._PRT");
        let routes = routes.elements().unwrap();
        assert_eq!(routes.len(), 32 * 4);
        for (at, route) in routes.iter().enumerate() {
            let Some([Value::Integer(address), Value::Integer(pin), Value::Name(link), Value::Integer(0)]) = route.elements() else {
                panic!("{route}");
            };
            assert_eq!((*address, *pin), ((at as u64 / 4) << 16 | 0xffff, at as u64 % 4));
            let ids = bench.machine.ids(&mut bench.host, *link);
            assert_eq!(ids.own.as_deref(), Some("PNP0C0F"));
        }
    }
    // Slots 25 to 29 and 31 have what is on the board, and other lines.
    let (mut bench, _) = loaded(Q35);
    let routes = bench.get("\\_SB.PCI0._PRT");
    let link = |at: usize| match routes.elements().unwrap()[at].elements().unwrap()[2] {
        Value::Name(link) => bench.machine.path(link).to_string(),
        _ => String::new(),
    };
    assert_eq!([link(0), link(1), link(100), link(120)], ["\\_SB.LNKE", "\\_SB.LNKF", "\\_SB.LNKA", "\\_SB.LNKE"]);
}

#[test]
fn the_devices_on_the_board_say_what_they_are() {
    let (mut bench, _) = loaded(Q35);
    let Bench { machine, host } = &mut bench;
    let bridge = machine.find("\\_SB.PCI0").unwrap();
    let ids = machine.ids(host, bridge);
    assert_eq!((ids.own.as_deref(), ids.compatible), (Some("PNP0A08"), vec!["PNP0A03".to_string()]));
    assert_eq!(machine.status(host, bridge), 0xf);
    let keyboard = machine.devices().find(|&device| machine.path(device).to_string().ends_with(".KBD")).unwrap();
    assert!(machine.ids(host, keyboard).has("PNP0303"));
    let ports = machine.evaluate_at(host, keyboard, "_CRS", &[]).unwrap().unwrap();
    assert_eq!(ports, bytes(&[0x47, 1, 0x60, 0, 0x60, 0, 1, 1, 0x47, 1, 0x64, 0, 0x64, 0, 1, 1, 0x22, 2, 0, 0x79, 0]));
    let processors = machine.devices().filter(|&device| matches!(machine.kind(device), Some(Kind::Processor { .. }))).count();
    assert_eq!(processors, 4);
    // A card was put into a slot, and a processor into its place.
    assert_eq!(machine.event_methods(), [(1, Trigger::Edge), (2, Trigger::Edge)]);
}

#[test]
fn the_firmware_answers_in_the_buffer_it_was_given() {
    let (mut bench, _) = loaded(Q35);
    // What a system says when it asks who looks after PCI Express: which
    // rules it knows, what it can do, and what it wants to do itself.
    let uuid = |text: &str| asm::buffer(&Uuid::parse(text).unwrap().0);
    let ask = |text: &str, revision: u64| {
        all(&[
            &asm::store(&asm::buffer(&[0, 0, 0, 0, 0x1f, 0, 0, 0, 0xff, 0, 0, 0]), &asm::local(0)),
            &asm::call("\\_SB.PCI0._OSC", &[&uuid(text), &asm::int(revision), &asm::int(3), &asm::local(0)]),
            &asm::give(&asm::local(0)),
        ])
    };
    let pci_express = "33DB4D5B-1FF7-401C-9657-7441C03DD766";
    bench.load(&[
        &asm::method("GOOD", 0, &[&ask(pci_express, 1)]),
        &asm::method("LATE", 0, &[&ask(pci_express, 2)]),
        &asm::method("ELSE", 0, &[&ask("00000000-0000-0000-0000-000000000000", 1)]),
    ]);
    // It gives away four things of the eight, says so with 0x10, and with 8
    // that it does not know the revision.
    assert_eq!(bench.get("GOOD"), bytes(&[0x10, 0, 0, 0, 0x1f, 0, 0, 0, 0x1e, 0, 0, 0]));
    assert_eq!(bench.get("LATE"), bytes(&[0x18, 0, 0, 0, 0x1f, 0, 0, 0, 0x1e, 0, 0, 0]));
    assert_eq!(bench.get("ELSE"), bytes(&[0x04, 0, 0, 0, 0x1f, 0, 0, 0, 0xff, 0, 0, 0]));
}

#[test]
fn the_interrupt_of_a_line_is_what_the_registers_say() {
    // Where the registers for the lines A and E are.
    for (table, chip, link, register) in [(Q35, 0x1f, "\\_SB.LNKE", 0x68), (PC, 1, "\\_SB.LNKA", 0x60)] {
        let (mut bench, _) = loaded(table);
        let chip = Space::PciConfig { bus: 0, device: chip, function: 0 };
        bench.host.set(chip, 0x60, 8, 0x80);
        bench.host.set(chip, 0x68, 4, 0x80);
        let interrupt = |line: u8| bytes(&[0x89, 6, 0, 9, 1, line, 0, 0, 0, 0x79, 0]);
        assert_eq!(bench.get(&format!("{link}._STA")), number(9));
        assert_eq!(bench.get(&format!("{link}._CRS")), interrupt(0));
        // Whoever wants another one writes it, and it is there from then on.
        bench.host.log.clear();
        assert!(bench.run(&format!("{link}._SRS"), &[interrupt(11)]).is_ok());
        assert_eq!(bench.host.log, [Access { write: true, space: chip, address: register, bytes: 1, value: 11 }]);
        assert_eq!(bench.get(&format!("{link}._STA")), number(0xb));
        assert_eq!(bench.get(&format!("{link}._CRS")), interrupt(11));
        assert!(bench.run(&format!("{link}._DIS"), &[]).is_ok());
        assert_eq!(bench.host.get(chip, register, 1), 0x8b);
        assert_eq!(bench.get(&format!("{link}._STA")), number(9));
    }
}

#[test]
fn a_processor_that_was_put_in_is_reported() {
    for (table, ports, processor) in [(Q35, 0xcd8, "\\_SB.CPUS.C002"), (PC, 0xaf00, "\\_SB.CPUS.C002")] {
        let (mut bench, _) = loaded(table);
        // A list of processors with something new about number 2.
        bench.host.set(Space::Io, ports + 4, 1, 0b11);
        bench.host.set(Space::Io, ports + 8, 4, 2);
        assert!(bench.run("\\_GPE._E02", &[]).is_ok());
        let device = bench.machine.find(processor).unwrap();
        assert_eq!(bench.machine.take_notifications(), [(device, 1)]);
        assert_eq!(bench.host.said, ["0x2"]);
        // It says that this has been seen, and touches nothing else there.
        let last = *bench.host.log.last().unwrap();
        assert_eq!(last, Access { write: true, space: Space::Io, address: ports + 4, bytes: 1, value: 0b10 });
        assert_eq!(bench.get(&format!("{processor}._STA")), number(0));
        bench.host.set(Space::Io, ports + 4, 1, 1);
        assert_eq!(bench.get(&format!("{processor}._STA")), number(0xf));
        assert_eq!(bench.remarks(), [] as [String; 0]);
        // A computer where nobody answers at these ports: everything seems to
        // be new, but no processor has such a number.
        let (mut bench, _) = loaded(table);
        assert!(bench.run("\\_GPE._E02", &[]).is_ok());
        assert_eq!((bench.host.said.len(), bench.machine.take_notifications()), (255, vec![]));
    }
}

#[test]
fn the_devices_of_qemu_are_got_ready() {
    let (mut bench, _) = loaded(Q35);
    bench.machine.connect_region(&mut bench.host, 2);
    let started = bench.machine.start(&mut bench.host);
    // One device has something to do, and none wants to hear of a space.
    assert_eq!((started.initialized, started.told, started.faults.len()), (1, 0, 0));
    assert_eq!(bench.host.log, [Access { write: true, space: Space::Io, address: 0xcd8, bytes: 4, value: 0 }]);
    // The timer is there if its registers say something that makes sense. The
    // firmware is kept out while they are read.
    let timer = bench.machine.find("\\_SB.HPET").unwrap();
    assert_eq!(bench.machine.status(&mut bench.host, timer), 0);
    bench.host.set(Space::Memory, 0xfed0_0000, 8, 0x0098_9680_8086_a201);
    assert_eq!(bench.machine.status(&mut bench.host, timer), 0xf);
    assert_eq!((bench.host.locked, bench.host.lock_taken), (4, false));
}
