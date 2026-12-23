//! Holds the interpreter against that of ACPICA, which Linux and others have.
//!
//! `tests/acpi/oracle.txt` of the repository has some hundred questions about the
//! tables beside it, and what `acpiexec` answered. `cargo xtask acpi-tables` asks
//! it (see `xtask/src/acpi.rs`, also for how the lines are to be read); here
//! nothing has to be installed.
//!
//! An answer has to be the same, value for value. Where `acpiexec` fails, this
//! interpreter has to fail as well; the reasons have other names here.
//!
//! The scenarios give some of these tables to a machine of QEMU. The second test
//! puts them beside QEMU's own, as there, and asks what the system will ask.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use duffos_aml::{
    Active, Charge, Fault, Happened, Host, Limits, Machine, NodeId, PinInterrupt, Resource, Space, Trigger, Uuid, Value,
    meaning,
};

/// A computer whose hardware is memory with nothing in it, as `acpiexec` has it.
#[derive(Default)]
struct Memory {
    bytes: BTreeMap<(Space, u64), u8>,
    now: u64,
}

impl Host for Memory {
    fn read(&mut self, space: Space, address: u64, bytes: u8) -> Result<u64, Fault> {
        let byte = |at| u64::from(self.bytes.get(&(space, address + at)).copied().unwrap_or(0));
        Ok((0..u64::from(bytes)).map(|at| byte(at) << (8 * at)).sum())
    }

    fn write(&mut self, space: Space, address: u64, bytes: u8, value: u64) -> Result<(), Fault> {
        let written = value.to_le_bytes().into_iter().zip(address..).take(bytes.into());
        self.bytes.extend(written.map(|(byte, at)| ((space, at), byte)));
        Ok(())
    }

    fn sleep_ms(&mut self, ms: u64) {
        self.now += ms * 10_000;
    }

    fn stall_us(&mut self, us: u64) {
        self.now += us * 10;
    }

    fn now_100ns(&mut self) -> u64 {
        self.now += 1;
        self.now
    }

    fn global_lock(&mut self, _: bool) -> bool {
        true
    }

    fn table(&mut self, _: usize) -> Option<&'static [u8]> {
        None
    }

    fn debug(&mut self, _: &str) {}
}

/// Where the tables and the questions are.
fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/acpi")
}

/// A computer with these tables, started. The first one is the DSDT.
fn computer(names: &str) -> (Machine, Memory) {
    let table = |name| fs::read(folder().join(format!("{name}.aml"))).unwrap();
    started(names.split(' ').map(|name| (name, table(name))))
}

fn started<'a>(tables: impl IntoIterator<Item = (&'a str, Vec<u8>)>) -> (Machine, Memory) {
    let mut host = Memory::default();
    let mut machine = None;
    for (name, table) in tables {
        let machine = machine.get_or_insert_with(|| Machine::new(table[8], Limits::default()));
        let loaded = machine.load(&mut host, name, table[36..].to_vec()).unwrap();
        assert_eq!(loaded.faults.is_empty(), name != "damaged", "{name}: {:?}", loaded.faults);
    }
    let mut machine = machine.unwrap();
    // The configuration of the PCI bus and the embedded controller.
    for space in [2, 3] {
        machine.connect_region(&mut host, space);
    }
    let started = machine.start(&mut host);
    assert!(started.faults.is_empty(), "{:?}", started.faults);
    (machine, host)
}

/// Takes a value from the front of a question.
fn take(rest: &mut &str) -> Value {
    let text = rest.trim_start();
    let end_of = |ch| text.find(ch).unwrap_or(text.len());
    let (value, used) = match text.as_bytes()[0] {
        b'"' => {
            let end = 1 + text[1..].find('"').expect("a text ends");
            (Value::Text(text[1..end].into()), end + 1)
        }
        b'(' => {
            let end = end_of(')');
            let bytes = text[1..end].split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap());
            (Value::Buffer(bytes.collect()), end + 1)
        }
        b'[' => {
            let mut inside = &text[1..];
            let mut elements = Vec::new();
            while !inside.trim_start().starts_with(']') {
                elements.push(take(&mut inside));
            }
            (Value::Package(elements), text.len() - inside.trim_start().len() + 1)
        }
        _ => {
            let end = text.find([' ', ']']).unwrap_or(text.len());
            let number = match text[..end].strip_prefix("0x") {
                Some(digits) => u64::from_str_radix(digits, 16),
                None => text[..end].parse(),
            };
            (Value::Integer(number.unwrap()), end)
        }
    };
    *rest = &text[used..];
    value
}

/// A value as the answers are written.
fn show(machine: &Machine, value: &Value, into: &mut String) {
    let bytes = |bytes: &[u8]| bytes.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ");
    match value {
        Value::Uninit => into.push_str("nothing"),
        Value::Integer(number) => write!(into, "{number:#x}").unwrap(),
        Value::Text(text) => {
            into.push('"');
            for &byte in text {
                match byte {
                    b'"' | b'\\' => write!(into, "\\{}", byte as char),
                    b' '..=b'~' => write!(into, "{}", byte as char),
                    _ => write!(into, "\\x{byte:02X}"),
                }
                .unwrap();
            }
            into.push('"');
        }
        Value::Buffer(buffer) => write!(into, "({})", bytes(buffer)).unwrap(),
        Value::Package(elements) => {
            into.push('[');
            for (number, element) in elements.iter().enumerate() {
                into.push_str(if number == 0 { "" } else { " " });
                show(machine, element, into);
            }
            into.push(']');
        }
        Value::Name(id) => {
            let path = machine.path(*id).to_string();
            write!(into, "<{}>", path.rsplit(['.', '\\']).next().unwrap()).unwrap();
        }
        other => write!(into, "{other:?}").unwrap(),
    }
}

/// What this interpreter answers.
fn answer(machine: &mut Machine, host: &mut Memory, question: &str) -> String {
    let (name, mut rest) = question.split_once(' ').unwrap_or((question, ""));
    let mut given = Vec::new();
    while !rest.trim_start().is_empty() {
        given.push(take(&mut rest));
    }
    match machine.evaluate(host, name, &given) {
        // A method that gives nothing gives 0 there.
        Ok(Value::Uninit) => "0x0".into(),
        // Something that has no value of its own is an error there.
        Ok(Value::Name(id)) => format!("fails: {} is a thing and no value", machine.path(id)),
        Ok(value) => {
            let mut text = String::new();
            show(machine, &value, &mut text);
            text
        }
        Err(error) => format!("fails: {error}"),
    }
}

#[test]
fn every_question_has_the_answer_that_acpica_gives() {
    let questions = fs::read_to_string(folder().join("oracle.txt")).unwrap();
    let mut asked = 0;
    let mut wrong = Vec::new();
    let mut computer_of_group = None;
    for line in questions.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
        if let Some(names) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            computer_of_group = Some(computer(names));
            continue;
        }
        let (machine, host) = computer_of_group.as_mut().unwrap();
        let (question, theirs) = line.split_once(" => ").unwrap();
        let ours = answer(machine, host, question);
        asked += 1;
        if ours != theirs && !(ours.starts_with("fails: ") && theirs.starts_with("fails ")) {
            wrong.push(format!("{question}\n  there {theirs}\n  here  {ours}"));
        }
    }
    assert!(asked > 700, "{asked}");
    assert!(wrong.is_empty(), "{} of {asked} answers are others:\n{}", wrong.len(), wrong.join("\n"));
}

/// One of QEMU's machines with the tables that a scenario adds.
#[test]
fn the_devices_of_the_scenarios_are_understood_beside_those_of_qemu() {
    let read = |path: PathBuf| fs::read(path).unwrap();
    let qemu = |name: &str| read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tables").join(name));
    let ours = |name| (name, read(folder().join(format!("{name}.aml"))));
    for dsdt in ["q35-dsdt.aml", "pc-dsdt.aml"] {
        let (mut machine, mut host) =
            started([("DSDT", qemu(dsdt)), ours("laptop"), ours("i2c"), ours("controller"), ours("damaged")]);
        let (machine, host) = (&mut machine, &mut host);
        let find = |machine: &Machine, path| machine.find(path).unwrap();
        // Everything is 0, as at the start of the machine.
        let battery = find(machine, "\\_SB.BAT0");
        let said = machine.battery(host, battery).unwrap();
        assert_eq!((said.present, said.state, said.percent), (true, Charge::Full, Some(100)));
        assert_eq!((said.model.as_str(), said.maker.as_str(), said.cycles), ("TESTBAT", "DUFFOS", Some(123)));
        assert_eq!((said.design_mwh, said.full_mwh, said.voltage_mv), (Some(57_000), Some(51_300), Some(11_400)));
        assert_eq!((said.warning_mwh, said.low_mwh), (Some(5_130), Some(1_539)));
        let zone = find(machine, "\\_TZ.THM0");
        assert_eq!(machine.temperature(host, zone), Ok(Some(2732 + 400)));
        let limits = machine.zone_limits(host, zone);
        assert_eq!((limits.passive, limits.critical), (Some(2732 + 900), Some(2732 + 1000)));
        let screen = find(machine, "\\_SB.PCI0.GFX0.LCD0");
        assert_eq!(machine.brightness(host, screen).unwrap().unwrap().levels(), [10, 20, 40, 60, 80, 100]);
        let lid = find(machine, "\\_SB.LID0");
        let wake = machine.wake(host, lid).unwrap().unwrap();
        assert_eq!((wake.event, wake.deepest), (0x0b, 3));

        // On its battery, 55 per cent, 71 degrees, and the lid is closed.
        for (port, value) in (0xe0..).zip([0x13, 55, 71]) {
            host.write(Space::Io, port, 1, value).unwrap();
        }
        let said = machine.battery(host, battery).unwrap();
        assert_eq!((said.state, said.percent, said.rate_mw), (Charge::Discharging, Some(55), Some(15_390)));
        assert_eq!(machine.temperature(host, zone), Ok(Some(2732 + 710)));
        let state = |machine: &mut Machine, host: &mut Memory, device: NodeId, name| {
            machine.evaluate_at(host, device, name, &[]).unwrap().unwrap()
        };
        let adapter = find(machine, "\\_SB.AC0");
        assert_eq!(state(machine, host, lid, "_LID"), Value::Integer(0));
        assert_eq!(state(machine, host, adapter, "_PSR"), Value::Integer(0));

        // What the two events say.
        for event in [0x0b, 0x0c] {
            assert!(machine.event_methods().contains(&(event, Trigger::Level)));
        }
        let mut happened = |event| {
            machine.evaluate(host, event, &[]).unwrap();
            let told = machine.take_notifications().into_iter();
            told.map(|(device, value)| meaning(machine.role(host, device), value)).collect::<Vec<_>>()
        };
        assert_eq!(happened("\\_GPE._L0B"), [Happened::LidMoved]);
        let all = [Happened::BatteryChanged, Happened::AdapterChanged, Happened::ThermalChanged];
        assert_eq!(happened("\\_GPE._L0C"), all);

        // The touchpad says where it is, and what of it to read.
        let touchpad = find(machine, "\\_SB.PCI0.I2C1.TPD0");
        assert!(machine.ids(host, touchpad).has("PNP0C50"));
        let resources = machine.resources(host, touchpad).unwrap();
        let [
            Resource::I2c { address: 0x2c, speed_hz: 400_000, ten_bit: false, controller },
            Resource::Gpio { pin: 0x33, interrupt: Some(interrupt), controller: chip, .. },
        ] = resources.as_slice()
        else {
            panic!("{resources:?}");
        };
        assert_eq!(*interrupt, PinInterrupt { level: true, active: Active::Low, shared: false, wakes: true });
        assert_eq!(machine.find_from(touchpad, controller), machine.find("\\_SB.PCI0.I2C1"));
        assert_eq!(machine.find_from(touchpad, chip), machine.find("\\_SB.PCI0.GPI0"));
        let uuid = Uuid::parse("3CDFF6F7-4267-4555-AD05-B30A3D8938DE").unwrap();
        assert_eq!(machine.dsm_functions(host, touchpad, &uuid, 1), Ok(0b11));

        // The controller has its two ports, and what hangs on it is there.
        let controller = find(machine, "\\_SB.PCI0.EC0");
        let ports = [Resource::Io { base: 0x62, length: 1 }, Resource::Io { base: 0x66, length: 1 }];
        assert_eq!(machine.resources(host, controller).unwrap(), ports);
        let behind = find(machine, "\\_SB.PCI0.EC0.BAT1");
        assert_eq!(machine.battery(host, behind).unwrap().percent, Some(0));
    }
}
