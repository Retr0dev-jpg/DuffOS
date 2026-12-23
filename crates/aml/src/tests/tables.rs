//! The tables of QEMU, as its two kinds of computers have them.

use super::asm::all;
use super::*;
use crate::testing::Access;
use crate::{Line, PciRoot, Resource, Role, Space, Trigger, Uuid};

pub const Q35: &[u8] = include_bytes!("../../tests/tables/q35-dsdt.aml");
pub const PC: &[u8] = include_bytes!("../../tests/tables/pc-dsdt.aml");

/// A machine that has read a whole table with its header.
pub fn loaded(table: &'static [u8]) -> (Bench, Loaded) {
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

/// A resource in a few words, for the lists below.
fn short(resource: &Resource) -> String {
    let writable = |writable| if writable { "" } else { " fixed" };
    match *resource {
        Resource::Irq { gsi, level, active_low, shared, wakes } => {
            assert!(!wakes && !active_low && level == shared);
            format!("irq {gsi}{}", if level { " level" } else { "" })
        }
        Resource::Dma { channel, request: None } => format!("dma {channel}"),
        Resource::Io { base, length } => format!("io {base:#x}+{length:#x}"),
        Resource::Memory { base, length, writable: can } => format!("memory {base:#x}+{length:#x}{}", writable(can)),
        Resource::Window { kind, base, length, translation: 0 } => format!("window {kind:?} {base:#x}+{length:#x}"),
        Resource::Bus { first, count } => format!("bus {first}+{count}"),
        _ => format!("{resource:?}"),
    }
}

#[test]
fn every_device_of_qemu_says_what_it_takes_up() {
    let common = [
        ("HPET", "memory 0xfed00000+0x400 fixed"),
        ("PCI0.FWCF", "io 0x510+0xc"),
        ("KBD", "io 0x60+0x1, io 0x64+0x1, irq 1"),
        ("MOU", "irq 12"),
        ("RTC", "io 0x70+0x8, irq 8"),
    ];
    // The memory above 4 GiB depends on how much there was when the table was
    // read out.
    let bridge = |above: &str| {
        format!(
            "bus 0+256, io 0xcf8+0x8, window Io 0x0+0xcf8, window Io 0xd00+0xf300, window Memory 0xa0000+0x20000, \
             window Memory 0x20000000+0xdec00000, window Memory 0x100000000+{above}"
        )
    };
    let q35 = [
        ("PCI0", bridge("0x800000000")),
        ("LNKA", "irq 11 level".into()),
        ("LNKH", "irq 10 level".into()),
        ("GSIA", "irq 16 level".into()),
        ("GSID", "irq 19 level".into()),
        ("GSIH", "irq 23 level".into()),
        ("PCI0.PRES", "io 0xcd8+0xc".into()),
        ("PCI0.GPE0", "io 0x20+0x10".into()),
        ("PCI0.PHPR", "io 0xcc0+0x18".into()),
    ];
    let pc = [
        ("PCI0", bridge("0x80000000")),
        ("LNKA", "irq 11 level".into()),
        ("LNKD", "irq 10 level".into()),
        ("LNKS", "irq 9 level".into()),
        ("PCI0.PRES", "io 0xaf00+0xc".into()),
        ("PCI0.GPE0", "io 0xafe0+0x4".into()),
        ("PCI0.PHPR", "io 0xae00+0x18".into()),
        ("FDC0", "io 0x3f2+0x4, io 0x3f7+0x1, irq 6, dma 2".into()),
    ];
    for (table, devices, chip, count) in [(Q35, &q35[..], 0x1f, 25), (PC, &pc[..], 1, 15)] {
        let (mut bench, _) = loaded(table);
        let chip = Space::PciConfig { bus: 0, device: chip, function: 0 };
        // As the firmware of QEMU sets them.
        bench.host.set(chip, 0x60, 4, 0x0a0a_0b0b);
        bench.host.set(chip, 0x68, 4, 0x0a0a_0b0b);
        let Bench { machine, host } = &mut bench;
        let mut found = 0;
        for device in machine.devices().collect::<Vec<_>>() {
            let resources = machine.resources(host, device).unwrap();
            if resources.is_empty() {
                continue;
            }
            found += 1;
            let path = machine.path(device).to_string();
            let text = resources.iter().map(short).collect::<Vec<_>>().join(", ");
            let is = |name: &str| path == format!("\\_SB.{name}") || !name.contains('.') && path.ends_with(&format!(".{name}")) && path.contains("PCI0.S");
            let known = common.iter().map(|&(name, text)| (name, text.to_string())).chain(devices.iter().cloned()).find(|(name, _)| is(name));
            match known {
                Some((_, known)) => assert_eq!(text, known, "{path}"),
                // The others are links, one of up to eight like those above.
                None => {
                    let (kind, number) = path.strip_prefix("\\_SB.").unwrap().split_at(3);
                    let number = usize::from(number.as_bytes()[0] - b'A');
                    let line = if kind == "GSI" { 16 + number } else { [11, 11, 10, 10][number % 4] };
                    assert!(matches!(kind, "GSI" | "LNK"), "{path}");
                    assert_eq!(text, format!("irq {line} level"), "{path}");
                }
            }
        }
        assert_eq!(found, count);
    }
}

#[test]
fn every_pin_of_qemu_leads_to_a_line() {
    // With I/O APICs: lines 20 to 23 in turn for the slots of cards, 16 to 19
    // for what is on the board.
    let (mut bench, _) = loaded(Q35);
    assert!(bench.run("\\_PIC", &[number(1)]).is_ok());
    let Bench { machine, host } = &mut bench;
    let roots = machine.pci_roots(host);
    assert_eq!(roots, [PciRoot { node: machine.find("\\_SB.PCI0").unwrap(), segment: 0, bus: 0 }]);
    host.log.clear();
    for device in 0..32 {
        for pin in 1..=4 {
            let turn = u32::from(device) + u32::from(pin) - 1;
            let gsi = match device {
                0..=24 => 20 + turn % 4,
                30 => 20 + u32::from(pin) - 1,
                _ => 16 + u32::from(pin) - 1,
            };
            let line = machine.pci_line(host, &roots[0], &[(device, 0)], pin).unwrap();
            assert_eq!(line, Some(Line { gsi, level: true, active_low: false }), "{device} {pin}");
        }
    }
    // Nothing had to be asked or set for that.
    assert!(host.log.is_empty());
    // Behind a bridge that the table does not know the pins are turned: the
    // first of slot 5 is the second of the bridge.
    let behind = machine.pci_line(host, &roots[0], &[(2, 0), (5, 0)], 1);
    assert_eq!(behind, machine.pci_line(host, &roots[0], &[(2, 0)], 2));

    // The old kind: four links, switched off here, which are set when they are
    // needed for the first time.
    let (mut bench, _) = loaded(PC);
    let Bench { machine, host } = &mut bench;
    let chip = Space::PciConfig { bus: 0, device: 1, function: 0 };
    host.set(chip, 0x60, 4, 0x8080_8080);
    let root = machine.pci_roots(host)[0];
    let mut gsi = |device, pin| machine.pci_line(host, &root, &[(device, 0)], pin).unwrap().map(|line| line.gsi);
    assert_eq!(gsi(1, 1), Some(9));
    for device in 2..32 {
        for pin in 1..=4 {
            assert_eq!(gsi(device, pin), Some(10), "{device} {pin}");
        }
    }
    assert_eq!(bench.host.get(chip, 0x60, 4), 0x0a0a_0a0a);
}

#[test]
fn the_devices_of_qemu_have_their_parts() {
    for table in [Q35, PC] {
        let (mut bench, _) = loaded(table);
        let Bench { machine, host } = &mut bench;
        let types: Vec<Option<(u8, u8)>> = (0..=5).map(|state| machine.sleep_type(host, state).unwrap().map(|found| (found.a, found.b))).collect();
        assert_eq!(types, [None, None, None, Some((1, 1)), Some((2, 2)), Some((0, 0))]);
        // Nobody has a battery, a screen or a zone, and nothing is said that
        // would not be understood.
        let mut processors = 0;
        for device in machine.devices().collect::<Vec<_>>() {
            let role = machine.role(host, device);
            processors += u32::from(role == Role::Processor);
            assert!(matches!(role, Role::Processor | Role::Other), "{}", machine.path(device));
            assert_eq!(machine.wake(host, device), Ok(None));
        }
        assert_eq!(processors, 4);
        let processor = machine.find("\\_SB.CPUS.C000").unwrap();
        assert_eq!(machine.tell_processor(host, processor, 0x1b), Ok(false));
        assert_eq!(machine.idle_states(host, processor).unwrap().len(), 1);
    }
}

#[test]
fn every_device_of_qemu_says_whether_it_is_there() {
    for (table, slot, off, ports) in [(Q35, 0x1f, "\\_SB.LNKH", 0xcdc), (PC, 1, "\\_SB.LNKD", 0xaf04)] {
        let (mut bench, _) = loaded(table);
        let chip = Space::PciConfig { bus: 0, device: slot, function: 0 };
        bench.host.set(chip, 0x60, 4, if slot == 1 { 0x8a0a_0b0b } else { 0x0a0a_0b0b });
        bench.host.set(chip, 0x68, 4, 0x8a0a_0b0b);
        // No processor is there as far as the ports know, and the timer is.
        bench.host.set(Space::Io, ports, 1, 0);
        bench.host.set(Space::Memory, 0xfed0_0000, 8, 0x0098_9680_8086_a201);
        let Bench { machine, host } = &mut bench;
        for device in machine.devices().collect::<Vec<_>>() {
            let path = machine.path(device).to_string();
            let status = match path.as_str() {
                path if path == off => 9,
                "\\_SB.PCI0.GPE0" | "\\_SB.PCI0.PHPR" | "\\_SB.PCI0.FWCF" => 0xb,
                _ if path.contains("LNK") => 0xb,
                _ if path.contains("CPUS.C") => 0,
                _ => 0xf,
            };
            assert_eq!(machine.status(host, device), status, "{path}");
        }
    }
}
