use std::collections::{BTreeMap, BTreeSet};

use duffos_fs::gpt::Guid;

use super::*;
use crate::variables;

const ROOT: Guid = Guid([7; 16]);
/// The version of the boot manager.
const MANAGER: &str = "0.6.5";

fn partition() -> HardDrive {
    HardDrive { number: 1, first: 2048, sectors: 0x32000, guid: Some(Guid([5; 16])) }
}

/// A computer with DuffOS on its disk, and somebody in front of it.
#[derive(Default)]
struct Machine {
    file: Option<Vec<u8>>,
    /// Why the file cannot be read.
    unreadable: bool,
    /// The disk takes no more writes than these.
    writes_left: Option<usize>,
    /// So many writes fail before the disk takes one.
    failing_writes: usize,
    kernels: Vec<&'static str>,
    /// Kernels the firmware does not start.
    refuses: BTreeSet<&'static str>,
    variables: BTreeMap<String, Vec<u8>>,
    /// Variables the firmware does not take.
    keeps_out: BTreeSet<&'static str>,
    key: bool,
    /// What is chosen, by the row as the log says it; nothing if nobody is there.
    answers: Vec<&'static str>,
    /// What was shown.
    shown: Vec<String>,
    log: Vec<String>,
    /// What was done to the disk and to the firmware, in this order.
    done: Vec<String>,
}

impl Variables for Machine {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        assert!(variables::may_read(name) || name == "OsIndications", "{name}");
        Ok(self.variables.get(name).cloned())
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        assert!(variables::may_write(name) && variables::fits(name, data), "{name}");
        self.done.push(format!("firmware: {name}"));
        if self.keeps_out.contains(name) {
            return Err("SECURITY_VIOLATION".into());
        }
        self.variables.insert(name.into(), data.into());
        Ok(())
    }
}

impl Computer for Machine {
    type Kernel = Options;

    fn version(&self) -> &str {
        MANAGER
    }

    fn read_record(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.unreadable { Err("DEVICE_ERROR".into()) } else { Ok(self.file.clone()) }
    }

    fn write_record(&mut self, bytes: &[u8; RECORD_BYTES]) -> Result<(), String> {
        if let Some(left) = &mut self.writes_left {
            *left = left.checked_sub(1).ok_or("WRITE_PROTECTED")?;
        }
        if let Some(less) = self.failing_writes.checked_sub(1) {
            self.failing_writes = less;
            return Err("DEVICE_ERROR".into());
        }
        self.done.push("record".into());
        self.file = Some(bytes.to_vec());
        Ok(())
    }

    fn kernels(&mut self) -> Result<Vec<String>, String> {
        Ok(self.kernels.iter().copied().map(String::from).collect())
    }

    fn partition(&self) -> Option<HardDrive> {
        Some(partition())
    }

    fn starts_us_without_entry(&mut self) -> bool {
        true
    }

    fn is_key_pressed(&mut self) -> bool {
        self.key
    }

    fn ask(&mut self, question: &Question<'_>) -> Option<usize> {
        let rows: Vec<String> = question.rows.iter().map(Row::to_string).collect();
        self.shown.push(format!(
            "{} | {} | {} | {} | {}",
            question.version.unwrap_or("-"),
            question.notice.map_or("-".into(), |notice| format!("{notice:?}")),
            rows.join(", "),
            rows[question.marked],
            question.seconds.map_or("-".into(), |seconds| seconds.to_string())
        ));
        if self.answers.is_empty() {
            assert!(question.seconds.is_some() || question.version.is_none(), "it waits for ever");
            return None;
        }
        let answer = self.answers.remove(0);
        Some(rows.iter().position(|row| row == answer).unwrap_or_else(|| panic!("{answer} is not among {rows:?}")))
    }

    fn load(&mut self, version: &str, options: &Options) -> Result<Options, Refusal> {
        assert!(self.kernels.contains(&version));
        self.done.push(format!("load {version}"));
        if self.refuses.contains(version) { Err(Refusal::Signature) } else { Ok(options.clone()) }
    }

    fn say(&mut self, line: fmt::Arguments<'_>) {
        self.log.push(line.to_string());
    }
}

impl Machine {
    /// 0.7.0 is used, 0.6.0 is the one before it, and the entry is made.
    fn new() -> Self {
        let mut record = Record::new("0.6.0", ROOT).unwrap();
        record.entry_made();
        assert!(record.try_version("0.7.0"));
        let kernels = ["0.6.0".into(), "0.7.0".into()];
        record.next(false, &kernels);
        assert!(record.started_well("0.7.0", false, None));
        Self { kernels: vec!["0.6.0", "0.7.0"], ..Self::default() }.with(&record)
    }

    fn with(mut self, record: &Record) -> Self {
        self.file = Some(record.bytes().into());
        self
    }

    /// The same with an update to 0.8.0.
    fn with_update() -> Self {
        let mut machine = Self::new();
        machine.kernels.push("0.8.0");
        machine.change(|record| assert!(record.try_version("0.8.0")));
        machine
    }

    fn change(&mut self, change: impl FnOnce(&mut Record)) {
        let mut record = self.record();
        change(&mut record);
        self.file = Some(record.bytes().into());
    }

    fn record(&self) -> Record {
        Record::parse(self.file.as_ref().unwrap()).unwrap()
    }

    /// Starts the computer. The version that is started and what it is told, or how
    /// else it ends.
    fn start(&mut self) -> String {
        self.done.clear();
        self.log.clear();
        self.shown.clear();
        let mut manager = Manager::new(self);
        words(&manager.run(self))
    }
}

fn words(end: &End<Options>) -> String {
    match end {
        End::Start { version, kernel } => {
            let root = format!(" root={ROOT}");
            format!("{version}: {}", kernel.text().trim_start_matches("duffos manager").replace(&root, "").replace(" by=0.6.5", "").trim())
        }
        End::Restart => "restart".into(),
        End::TurnOff => "off".into(),
        End::Nothing => "nothing".into(),
    }
}

#[test]
fn a_start_as_every_day() {
    let mut machine = Machine::new();
    assert_eq!(machine.start(), "0.7.0: ");
    assert_eq!(machine.log, [format!("Starting DuffOS 0.7.0 (duffos manager root={ROOT} by=0.6.5)")]);
    assert_eq!(machine.done, ["record", "load 0.7.0"]);
    assert!(machine.shown.is_empty());
    // It counts, and after two that did not get to the desktop it asks. Nobody is
    // there: it starts as ever.
    assert_eq!(machine.start(), "0.7.0: ");
    assert_eq!(machine.start(), "0.7.0: ");
    assert_eq!(
        machine.shown,
        ["0.7.0 | Unfinished(2) | start DuffOS, safe mode, recovery, the version before, 0.6.0, turn off | safe mode | 30"]
    );
    // Somebody is, and takes safe mode, in which nothing is counted.
    machine.answers = vec!["safe mode"];
    assert_eq!(machine.start(), "0.7.0: safe");
    assert_eq!(machine.done, ["load 0.7.0"]);
    assert_eq!(
        machine.log[..2],
        ["Showing the choices: the last 3 starts did not get to the desktop", "Chosen: safe mode"]
    );
}

#[test]
fn a_new_version_is_written_down_before_the_firmware_sees_it() {
    let mut machine = Machine::with_update();
    assert_eq!(machine.start(), "0.8.0: trial=0.7.0");
    assert_eq!(machine.done, ["record", "load 0.8.0"]);
    // It did not get to the desktop, wherever that was.
    assert_eq!(machine.start(), "0.7.0: refused=0.8.0");
    assert_eq!(machine.start(), "0.7.0: ");
}

#[test]
fn a_kernel_the_firmware_refuses_is_left_out() {
    let mut machine = Machine::with_update();
    machine.refuses.insert("0.8.0");
    assert_eq!(machine.start(), "0.7.0: refused=0.8.0");
    assert_eq!(machine.done, ["record", "load 0.8.0", "record", "load 0.7.0"]);
    assert_eq!(machine.log[0], "The firmware refused kernel-0.8.0.efi: its signature is not one it knows");
    assert!(machine.shown.is_empty());
    assert_eq!(machine.start(), "0.7.0: ");

    // The one that is used: somebody has to know, and is asked.
    let mut machine = Machine::new();
    machine.refuses.insert("0.7.0");
    assert_eq!(machine.start(), "0.6.0: ");
    let refused = r#"Refused("0.7.0", Signature)"#;
    assert_eq!(machine.shown, [format!("0.6.0 | {refused} | start DuffOS, safe mode, recovery, turn off | start DuffOS | 10")]);
    // None of them is started.
    machine.refuses.insert("0.6.0");
    assert_eq!(machine.start(), "nothing");
    assert_eq!(machine.shown.len(), 2);
    machine.answers = vec!["start DuffOS", "turn off"];
    assert_eq!(machine.start(), "off");
    assert!(machine.shown[1].ends_with("| turn off | turn off | -"), "{:?}", machine.shown);
}

#[test]
fn a_kernel_that_comes_back_is_left_out_too() {
    let mut machine = Machine::with_update();
    let mut manager = Manager::new(&mut machine);
    let End::Start { version, .. } = manager.run(&mut machine) else { panic!() };
    manager.came_back(&mut machine, &version, "ABORTED");
    assert_eq!(words(&manager.run(&mut machine)), "0.7.0: refused=0.8.0");
    assert_eq!(machine.done, ["record", "load 0.8.0", "record", "load 0.7.0"]);
    manager.came_back(&mut machine, "0.7.0", "ABORTED");
    assert_eq!(words(&manager.run(&mut machine)), "0.6.0: ");
    assert!(machine.shown[0].contains(r#"CameBack("0.7.0")"#), "{:?}", machine.shown);
}

#[test]
fn no_version_is_tried_if_that_cannot_be_written() {
    let mut machine = Machine::with_update();
    machine.writes_left = Some(0);
    for _ in 0..4 {
        // It has not failed.
        assert_eq!(machine.start(), "0.7.0: ");
        assert_eq!(machine.done, ["load 0.7.0"]);
        assert_eq!(
            machine.log[..2],
            ["The boot record cannot be written (WRITE_PROTECTED)", "DuffOS 0.8.0 is not tried: the next start could not know of it"]
        );
    }
    // The disk is all right again.
    machine.writes_left = None;
    assert_eq!(machine.start(), "0.8.0: trial=0.7.0");
}

#[test]
fn an_update_that_was_not_tried_waits_whatever_comes_then() {
    // Beside another system the list is shown at every start, and once more with what
    // was wrong. Nobody is there.
    let not_tried = r#"0.7.0 | NotTried("0.8.0") | "#;
    let mut machine = Machine::with_update();
    machine.change(|record| record.set_wait(5));
    machine.writes_left = Some(0);
    assert_eq!(machine.start(), "0.7.0: ");
    assert!(machine.shown[0].starts_with("0.8.0 | - | ") && machine.shown[1].starts_with(not_tried), "{:?}", machine.shown);

    // Somebody has pressed a key, and the disk takes the record after all.
    let mut machine = Machine::with_update();
    machine.key = true;
    machine.failing_writes = 1;
    machine.answers = vec!["start DuffOS", "start DuffOS"];
    assert_eq!(machine.start(), "0.7.0: ");
    assert!(machine.shown[1].starts_with(not_tried), "{:?}", machine.shown);
    assert_eq!(machine.record().trying(), Some("0.8.0"));

    // The version that is started in its place does not work either.
    let mut machine = Machine::with_update();
    machine.refuses.insert("0.7.0");
    machine.failing_writes = 1;
    assert_eq!(machine.start(), "0.6.0: ");
    assert!(machine.shown[0].contains(r#"Refused("0.7.0", Signature)"#), "{:?}", machine.shown);
    assert_eq!(machine.record().trying(), Some("0.8.0"));
}

#[test]
fn a_record_that_cannot_be_used() {
    let list = "0.7.0 | NoRecord | start DuffOS, safe mode, recovery, version 0.6.0, turn off | start DuffOS | 10";
    let mut damaged = Machine::new().file.unwrap();
    damaged[40] ^= 1;
    for (file, log) in [(None, "There is no boot record"), (Some(damaged), "The boot record cannot be used: its checksum is wrong")] {
        let mut machine = Machine { file, ..Machine::new() };
        machine.answers = vec!["version 0.6.0"];
        assert!(machine.start().starts_with("0.6.0: "));
        assert_eq!(machine.log[0], log);
        assert_eq!(machine.shown, [list]);
        // The one that was chosen is the one that is used from now on.
        assert_eq!(machine.record().current(), Some("0.6.0"));
        assert_eq!(machine.start(), "0.6.0: ");
        assert_eq!(machine.shown, ["0.6.0 | - | start DuffOS, safe mode, recovery, the version before, 0.7.0, turn off | start DuffOS | 5"]);
    }

    // One that was not given out may be as good as ever, and so may one of a later
    // version.
    let later = String::from_utf8(Machine::new().file.unwrap()).unwrap().replace("record 1", "record 2").into_bytes();
    for (file, unreadable) in [(Machine::new().file, true), (Some(later), false)] {
        let mut machine = Machine { file: file.clone(), unreadable, ..Machine::new() };
        assert!(machine.start().starts_with("0.7.0: "));
        assert_eq!(machine.shown, [list]);
        assert_eq!(machine.done, ["load 0.7.0"]);
        assert_eq!(machine.file, file);
    }
}

#[test]
fn the_entry_in_the_firmware() {
    let wanted = Record::new("0.7.0", ROOT).unwrap();
    let mut machine = Machine::new().with(&wanted);
    assert_eq!(machine.start(), "0.7.0: ");
    // Firmware that stands still at this does so once.
    assert_eq!(machine.done, ["record", "firmware: Boot0000", "firmware: BootOrder", "record", "load 0.7.0"]);
    assert_eq!(machine.log[0], "The firmware has an entry for DuffOS now (Boot0000)");
    let entry = LoadOption::parse(&machine.variables["Boot0000"]).unwrap();
    assert_eq!(entry.target(), Some((partition(), volume::firmware_path(BOOT_MANAGER))));
    assert!(!machine.record().is_entry_wanted());
    machine.start();
    assert_eq!(machine.done, ["record", "load 0.7.0"]);

    // The firmware does not take it: next time again.
    let mut machine = Machine::new().with(&wanted);
    machine.keeps_out.insert("Boot0000");
    for _ in 0..2 {
        machine.start();
        assert!(machine.record().is_entry_wanted());
        assert!(machine.log[0].starts_with("The entry in the firmware could not be made: "), "{:?}", machine.log);
    }
    // Nobody could know that it was tried.
    let mut machine = Machine::new().with(&wanted);
    machine.writes_left = Some(0);
    assert_eq!(machine.start(), "0.7.0: ");
    assert_eq!(machine.done, ["load 0.7.0"]);

    // It is never made only because there is none.
    let mut machine = Machine::new();
    machine.start();
    assert!(machine.variables.is_empty());
}

fn with_windows(names: &[&str]) -> Machine {
    let mut machine = Machine::new();
    machine.key = true;
    let mut order = Vec::new();
    for (number, name) in names.iter().enumerate() {
        let entry = LoadOption::file(&partition(), "/EFI/Microsoft/Boot/bootmgfw.efi", name);
        machine.variables.insert(format!("Boot{number:04X}"), entry.bytes());
        order.extend((number as u16).to_le_bytes());
    }
    // An entry the board has made for our own file.
    machine.variables.insert("Boot00FF".into(), LoadOption::file(&partition(), volume::WITHOUT_ENTRY, "UEFI OS").bytes());
    order.extend([0xFF, 0]);
    machine.variables.insert("BootOrder".into(), order);
    machine.variables.insert("OsIndicationsSupported".into(), vec![1, 0, 0, 0, 0, 0, 0, 0]);
    machine
}

#[test]
fn another_system_is_started_by_the_firmware() {
    let mut machine = with_windows(&["Windows Boot Manager"]);
    machine.answers = vec!["another system, Windows Boot Manager"];
    let before = machine.file.clone();
    assert_eq!(machine.start(), "restart");
    let list = "start DuffOS, safe mode, recovery, the version before, 0.6.0, another system, Windows Boot Manager, the settings of the computer, turn off";
    assert_eq!(machine.shown, [format!("0.7.0 | - | {list} | start DuffOS | 30")]);
    assert_eq!(machine.variables["BootNext"], [0, 0]);
    assert_eq!((machine.done, machine.file), (vec!["firmware: BootNext".into()], before));

    // With several there is a list of their own, from which one can go back.
    let mut machine = with_windows(&["Windows Boot Manager", "ubuntu"]);
    machine.answers = vec!["another system", "back", "another system", "ubuntu"];
    assert_eq!(machine.start(), "restart");
    assert_eq!(machine.shown[1], "0.7.0 | - | Windows Boot Manager, ubuntu, back | Windows Boot Manager | -");
    // Somebody is there, so nothing happens by itself any more.
    assert!(machine.shown[2].ends_with("| another system | -"), "{:?}", machine.shown);
    assert_eq!(machine.variables["BootNext"], [1, 0]);

    // The firmware does not take the wish.
    let mut machine = with_windows(&["Windows Boot Manager"]);
    machine.keeps_out.insert("BootNext");
    machine.answers = vec!["another system, Windows Boot Manager", "start DuffOS"];
    assert_eq!(machine.start(), "0.7.0: ");
    assert!(machine.shown[1].starts_with("0.7.0 | NoOther | "), "{:?}", machine.shown);
}

#[test]
fn the_settings_of_the_computer() {
    let mut machine = with_windows(&[]);
    machine.answers = vec!["the settings of the computer"];
    assert_eq!(machine.start(), "restart");
    assert_eq!(machine.variables["OsIndications"], [1, 0, 0, 0, 0, 0, 0, 0]);
    machine.keeps_out.insert("OsIndications");
    machine.answers = vec!["the settings of the computer", "turn off"];
    assert_eq!(machine.start(), "off");
    assert!(machine.shown[1].starts_with("0.7.0 | NoSettings | "), "{:?}", machine.shown);
}

#[test]
fn what_was_asked_for_one_start_is_asked_once() {
    // The choices, from which another system is started.
    let mut machine = with_windows(&["Windows Boot Manager"]);
    machine.key = false;
    machine.change(|record| record.ask_once(Some(Once::Choices)));
    machine.answers = vec!["another system, Windows Boot Manager"];
    assert_eq!(machine.start(), "restart");
    assert_eq!(machine.done, ["firmware: BootNext", "record"]);
    assert_eq!(machine.start(), "0.7.0: ");
    assert!(machine.shown.is_empty());
    for (once, started) in [(Once::Safe, "0.7.0: safe"), (Once::Recovery, "0.7.0: safe recovery"), (Once::Previous, "0.6.0: "), (Once::Check, "0.7.0: check")] {
        let mut machine = Machine::new();
        machine.change(|record| record.ask_once(Some(once)));
        assert_eq!(machine.start(), started);
        assert_eq!(machine.start(), "0.7.0: ");
    }
}

/// If the record cannot be written, nobody could take the wish out before the start.
#[test]
fn what_was_asked_for_one_start_is_not_done_at_every_one() {
    for (once, started) in [(Once::Safe, "safe mode"), (Once::Recovery, "recovery"), (Once::Previous, "the version before"), (Once::Check, "a check of the volume")] {
        let mut machine = Machine::new();
        machine.change(|record| record.ask_once(Some(once)));
        machine.writes_left = Some(0);
        for _ in 0..3 {
            assert_eq!(machine.start(), "0.7.0: ");
            let not_done = format!("This start is not {started}, as it was asked for: every one after it would be the same");
            assert!(machine.log.contains(&not_done), "{:?}", machine.log);
            assert!(machine.shown.is_empty());
        }
    }
    // The disk takes the record after all: what was not done is still in it, so that the
    // system can say so and take it out.
    let mut machine = Machine::new();
    machine.change(|record| record.ask_once(Some(Once::Safe)));
    machine.failing_writes = 1;
    assert_eq!(machine.start(), "0.7.0: ");
    assert_eq!(machine.record().once(), Some(Once::Safe));

    // The kernel comes back: that is what is wrong now, and the wish is as before.
    for once in [Once::Safe, Once::Previous] {
        let mut machine = Machine::new();
        machine.change(|record| record.ask_once(Some(once)));
        machine.failing_writes = 1;
        let mut manager = Manager::new(&mut machine);
        assert_eq!(words(&manager.run(&mut machine)), "0.7.0: ");
        manager.came_back(&mut machine, "0.7.0", "ABORTED");
        assert_eq!(words(&manager.run(&mut machine)), "0.6.0: ");
        assert!(machine.log.contains(&"Showing the choices: DuffOS 0.7.0 cannot be started".into()), "{:?}", machine.log);
        assert_eq!(machine.record().once(), Some(once));
    }

    // With a new version that waits neither of the two is done, and it goes on waiting.
    let mut machine = Machine::with_update();
    machine.change(|record| record.ask_once(Some(Once::Check)));
    machine.writes_left = Some(0);
    assert_eq!(machine.start(), "0.7.0: ");
    assert_eq!(machine.record().trying(), Some("0.8.0"));

    // Whoever is there chooses, whether the disk takes it or not.
    let mut machine = Machine::new();
    machine.change(|record| record.ask_once(Some(Once::Choices)));
    machine.writes_left = Some(0);
    machine.answers = vec!["safe mode"];
    assert_eq!(machine.start(), "0.7.0: safe");
    assert_eq!(machine.shown.len(), 1);
}

/// It goes before a new version, which waits for the start after that.
#[test]
fn what_was_asked_for_goes_before_a_new_version() {
    for (once, started) in [(Once::Safe, "0.7.0: safe"), (Once::Previous, "0.6.0: ")] {
        let mut machine = Machine::with_update();
        machine.change(|record| record.ask_once(Some(once)));
        assert_eq!(machine.start(), started);
        assert_eq!(machine.record().trying(), Some("0.8.0"));
        assert_eq!(machine.start(), "0.8.0: trial=0.7.0");
    }
}

#[test]
fn a_list_fits_the_smallest_console() {
    let mut machine = with_windows(&["a"; 40]);
    machine.kernels = vec!["0.1", "0.2", "0.3", "0.4", "0.5", "0.6", "0.7", "0.8", "0.9", "1.0", "1.1", "1.2"];
    machine.file = None;
    machine.answers = vec!["another system", "back", "turn off"];
    assert_eq!(machine.start(), "off");
    // The latest versions are those that are shown.
    let rows = "start DuffOS, safe mode, recovery, version 1.1, version 1.0, version 0.9, version 0.8, version 0.7, version 0.6, version 0.5, version 0.4";
    assert!(machine.shown[0].contains(rows), "{:?}", machine.shown);
    assert_eq!(machine.shown[1].matches("a, ").count(), MOST_SYSTEMS);
}

#[test]
fn a_disk_without_a_kernel() {
    let mut machine = with_windows(&["Windows Boot Manager"]);
    machine.key = false;
    machine.kernels.clear();
    assert_eq!(machine.start(), "nothing");
    let rows = "another system, Windows Boot Manager, the settings of the computer, turn off";
    assert_eq!(machine.shown, [format!("- | NoVersion | {rows} | another system, Windows Boot Manager | -")]);
    assert!(machine.done.is_empty());
}
