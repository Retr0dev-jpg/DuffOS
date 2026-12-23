//! A laptop from its table to what a driver wants to know. The table is made
//! up (`tests/tables/laptop.asl`), but not by the assembler of these tests: the
//! compiler of Intel has written it.

use super::tables::loaded;
use super::*;
use crate::{
    Active, Charge, Cooling, Enter, Fault, Happened, Line, NodeId, PCI_ROOT, PciRoot, PinInterrupt, Resource, Role, SleepType, Space, Total, Trigger, Uuid, Zone, meaning,
    together,
};

pub const LAPTOP: &[u8] = include_bytes!("../../tests/tables/laptop.aml");

const CHIP: Space = Space::PciConfig { bus: 0, device: 0x1f, function: 0 };

/// The computer with what is in its embedded controller, and nothing started.
fn laptop() -> Bench {
    let (mut bench, found) = loaded(LAPTOP);
    assert!(found.faults.is_empty(), "{:?}", found.faults);
    let mut keep = |at: u64, bytes: &[u8]| (at..).zip(bytes).for_each(|(at, &byte)| bench.host.set(Space::EmbeddedControl, at, 1, byte.into()));
    keep(0x10, &[1]);
    // Minus 738 mA, 3,874 of 4,454 mAh, 4,950 when new, 123 times charged.
    for (at, word) in [(0x11, 0xfd1e_u16), (0x13, 3_874), (0x15, 11_100), (0x17, 4_454), (0x19, 4_950), (0x1b, 11_520), (0x1d, 123)] {
        keep(at, &word.to_le_bytes());
    }
    keep(0x30, &[47, 0b01]);
    keep(0x40, b"5B10W138");
    bench.host.set(CHIP, 0x60, 1, 0x80);
    assert!(bench.run("\\_PIC", &[number(1)]).is_ok());
    bench.machine.connect_region(&mut bench.host, 2);
    let started = bench.machine.start(&mut bench.host);
    assert_eq!((started.initialized, started.told, started.faults.len()), (0, 0, 0));
    bench
}

fn find(bench: &Bench, path: &str) -> NodeId {
    bench.machine.find(path).unwrap()
}

#[test]
fn the_battery_is_there_when_the_controller_is() {
    let mut bench = laptop();
    let battery = find(&bench, "\\_SB.PCI0.LPCB.EC0.BAT0");
    let mut found = bench.machine.battery(&mut bench.host, battery).unwrap();
    assert!(!found.present);
    assert_eq!(bench.machine.connect_region(&mut bench.host, 3).told, 1);
    bench.machine.measure_battery(&mut bench.host, battery, &mut found).unwrap();
    assert_eq!((found.name.as_str(), found.model.as_str(), found.maker.as_str()), ("BAT0", "5B10W138", "SMP"));
    assert_eq!((found.state, found.percent, found.cycles, found.voltage_mv), (Charge::Discharging, Some(86), Some(123), Some(11_100)));
    assert_eq!((found.remaining_mwh, found.full_mwh, found.design_mwh, found.rate_mw), (Some(44_628), Some(51_310), Some(57_024), Some(8_501)));
    assert_eq!(together(&[found]), Total { percent: Some(86), state: Charge::Discharging, minutes: Some(315) });
    // The lock was taken for each field and given back, and the controller was
    // asked for one byte at a time.
    assert!(!bench.host.lock_taken && bench.host.locked > 0);
    assert!(bench.host.log.iter().filter(|access| access.space == Space::EmbeddedControl).all(|access| access.bytes == 1));
    // The controller does not answer for a while.
    bench.host.faults.push((Space::EmbeddedControl, Fault::TimedOut));
    let error = bench.machine.battery(&mut bench.host, battery).unwrap_err();
    assert!(error.to_string().starts_with("embedded controller 0x19: it does not answer (\\_SB.PCI0.LPCB.EC0.BAT0._BIX, DSDT at "), "{error}");
    assert!(!bench.host.lock_taken);
    bench.host.faults.clear();
    assert_eq!(bench.machine.battery(&mut bench.host, battery).unwrap().percent, Some(86));
}

#[test]
fn a_touchpad_is_found_with_its_bus_and_its_pin() {
    let mut bench = laptop();
    let Bench { machine, host } = &mut bench;
    let touchpad = machine.devices().collect::<Vec<_>>().into_iter().find(|&device| machine.ids(host, device).has("PNP0C50")).unwrap();
    let resources = machine.resources(host, touchpad).unwrap();
    let [Resource::I2c { address: 0x15, speed_hz: 400_000, ten_bit: false, controller }, Resource::Gpio { pin: 0x1b, interrupt, controller: chip, .. }] = resources.as_slice() else {
        panic!("{resources:?}");
    };
    assert!(matches!(interrupt, Some(PinInterrupt { level: true, active: Active::Low, shared: false, wakes: true })));
    // Its bus is a function on the PCI bus, and the same object.
    let root = machine.pci_roots(host)[0];
    let controller = machine.find_from(touchpad, controller);
    assert!(controller.is_some() && controller == machine.pci_node(host, &root, &[(0x15, 1)]));
    let chip = machine.find_from(touchpad, chip).unwrap();
    assert_eq!(machine.resources(host, chip).unwrap(), [Resource::Memory { base: 0xfd6a_0000, length: 0x1_0000, writable: true }]);
    let uuid = Uuid::parse("3CDFF6F7-4267-4555-AD05-B30A3D8938DE").unwrap();
    assert_eq!(machine.dsm_functions(host, touchpad, &uuid, 1), Ok(0b11));
    assert_eq!(machine.dsm(host, touchpad, &uuid, 1, 1, Value::Package(vec![])), Ok(Some(number(0x20))));
}

#[test]
fn the_pins_of_its_devices_lead_to_lines() {
    let mut bench = laptop();
    let Bench { machine, host } = &mut bench;
    let roots = machine.pci_roots(host);
    assert_eq!(roots, [PciRoot { node: machine.find("\\_SB.PCI0").unwrap(), segment: 0, bus: 0 }]);
    let mut line = |way: &[(u8, u8)], pin| machine.pci_line(host, &roots[0], way, pin).unwrap();
    let low = |gsi| Some(Line { gsi, level: true, active_low: true });
    assert_eq!((line(&[(0x1c, 0)], 2), line(&[(0x1c, 0), (0, 0)], 3), line(&[(0x1c, 0), (1, 0)], 4)), (low(17), low(18), low(16)));
    // The link is off. Of all it can have, ten is the first that no old device
    // is likely to need.
    assert_eq!((line(&[(0x1f, 3)], 1), line(&[(0x1f, 3)], 2)), (low(10), None));
    assert_eq!(host.get(CHIP, 0x60, 1), 10);
    assert_eq!(machine.negotiate(host, roots[0].node, &PCI_ROOT, 0x1f, &[0x1f]), Ok(Some(vec![0x15])));
}

#[test]
fn what_it_can_do_to_save_power_is_known() {
    let mut bench = laptop();
    let (processor, screen, zone) = (find(&bench, "\\_SB.PR00"), find(&bench, "\\_SB.PCI0.GFX0.LCD0"), find(&bench, "\\_TZ.TZ00"));
    let Bench { machine, host } = &mut bench;
    // Only one way to rest, until it knows that the system has `mwait`.
    assert_eq!(machine.idle_states(host, processor).unwrap().len(), 1);
    assert_eq!(machine.tell_processor(host, processor, 0x1b), Ok(true));
    let states = machine.idle_states(host, processor).unwrap();
    let states: Vec<(Enter, u32)> = states.iter().map(|state| (state.enter, state.latency_us)).collect();
    assert_eq!(states, [(Enter::Mwait(0), 1), (Enter::Mwait(0x33), 150), (Enter::Mwait(0x60), 1_034)]);
    let brightness = machine.brightness(host, screen).unwrap().unwrap();
    assert_eq!(brightness.levels(), [0, 5, 10, 20, 40, 60, 80, 100]);
    assert_eq!(machine.sleep_type(host, 5), Ok(Some(SleepType { a: 7, b: 7 })));
    // The temperature of the controller, once there is one.
    assert_eq!(machine.temperature(host, zone), Ok(Some(3010)));
    machine.connect_region(host, 3);
    assert_eq!(machine.temperature(host, zone), Ok(Some(2732 + 470)));
    let mut watched = Zone::new(machine.zone_limits(host, zone));
    assert_eq!(watched.step(Some(2732 + 960)), Cooling { slower: true, ..Cooling::default() });
}

#[test]
fn an_event_says_what_has_happened() {
    let mut bench = laptop();
    assert_eq!(bench.machine.event_methods(), [(0x1d, Trigger::Level)]);
    assert!(bench.run("\\_GPE._L1D", &[]).is_ok());
    let told: Vec<(Role, Happened)> = bench
        .machine
        .take_notifications()
        .into_iter()
        .map(|(device, value)| (bench.machine.role(&mut bench.host, device), meaning(bench.machine.role(&mut bench.host, device), value)))
        .collect();
    assert_eq!(told, [(Role::Lid, Happened::LidMoved), (Role::Backlight, Happened::BrighterKey)]);
    let lid = find(&bench, "\\_SB.PCI0.LPCB.EC0.LID0");
    let wake = bench.machine.wake(&mut bench.host, lid).unwrap().unwrap();
    assert_eq!((wake.event, wake.deepest, wake.resources), (0x1d, 3, vec![find(&bench, "\\_SB.PWR0")]));
    assert_eq!(bench.remarks(), [] as [String; 0]);
}
