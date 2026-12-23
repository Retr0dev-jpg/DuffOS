//! Tables that are broken, and programs nobody has thought about. Whatever
//! they say, there is an answer or an error, soon, and nothing is left over.

use super::asm::{self, Bytes, all, int, name, part};
use super::laptop::LAPTOP;
use super::limits::on_a_small_stack;
use super::tables::{PC, Q35};
use super::*;
use crate::code::{Op, Take, op, operation};
use crate::{Battery, BatteryWatch, PCI_ROOT, Zone, meaning, together};

/// Numbers that look like chance and are the same every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, end: usize) -> usize {
        (self.next() >> 32) as usize % end
    }

    fn one_in(&mut self, chances: usize) -> bool {
        self.below(chances) == 0
    }

    fn one_of<'a, T>(&mut self, things: &'a [T]) -> &'a T {
        &things[self.below(things.len())]
    }
}

/// Far less than there is, so that a program that uses up all of it is not
/// what the test spends its time with.
const LIMITS: Limits = Limits { steps: 20_000, depth: 64, object_bytes: 16 << 10, memory_bytes: 256 << 10, time_ms: 10_000 };

/// A table that others can load by its signature.
const OTHER: &[u8] = b"OEM1+\0\0\0\x02\0MAKER\0TABLE\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x08OTHR\x0a\x05";

/// Reads a table and asks for the value of everything in it, twice.
fn try_out(revision: u8, table: Bytes) {
    let mut bench = Bench { machine: Machine::new(revision, LIMITS), host: FakeHost::new() };
    bench.host.each_look = 10;
    bench.host.tables = vec![PC, OTHER];
    let loaded = bench.machine.load(&mut bench.host, "TEST", table).unwrap();
    // One more than that only if it was the end of the table.
    assert!(loaded.faults.len() <= 8 || loaded.faults.len() == 9 && loaded.faults[8].why.ends_everything());
    bench.balanced();
    let paths: Vec<String> = bench.machine.tree.all().map(|id| bench.machine.path(id).to_string()).collect();
    // What the arguments are is as good as anything else.
    let arguments = [number(1), bytes(&[1, 2, 3, 4, 5, 6, 7, 8]), words("0x10"), Value::Package(vec![number(3)])];
    for path in paths.iter().chain(&paths) {
        let began = bench.host.now;
        let (objects, tables) = (bench.machine.objects(), bench.machine.tables.len());
        bench.host.waited_us.clear();
        bench.host.log.clear();
        let _ = bench.run(path, &arguments);
        // The time it was given, one step of the clock, and one stall more.
        assert!(bench.host.now - began <= (LIMITS.time_ms + 2) * 10_000, "{path}");
        assert!(bench.machine.held_bytes() <= LIMITS.memory_bytes);
        assert!(bench.machine.objects() == objects || bench.machine.tables.len() > tables, "{path}");
        assert!(!bench.host.lock_taken);
    }
    let began = bench.host.now;
    bench.machine.connect_region(&mut bench.host, 2);
    bench.machine.start(&mut bench.host);
    assert!(bench.host.now - began <= (LIMITS.time_ms.max(15_000) + 2) * 10_000);
    bench.machine.connect_region(&mut bench.host, 3);
    bench.balanced();
    assert!(bench.machine.take_notifications().len() <= 256);
    assert!(bench.machine.take_remarks().len() <= 256);
    ask_everything(&mut bench);
    bench.machine.event_methods();
}

/// Asks every device everything that can be asked. What comes out has to make
/// sense, or be nothing.
fn ask_everything(bench: &mut Bench) {
    let Bench { machine, host } = bench;
    for device in machine.devices().collect::<Vec<_>>() {
        meaning(machine.role(host, device), 0x80);
        let _ = machine.resources(host, device);
        let _ = machine.wake(host, device);
        let _ = machine.tell_processor(host, device, 0x1b);
        let _ = machine.negotiate(host, device, &PCI_ROOT, 0x1f, &[0x1f]);
        let _ = machine.dsm_functions(host, device, &PCI_ROOT, 1);
        if let Ok(battery) = machine.battery(host, device) {
            assert!(battery.percent.is_none_or(|percent| percent <= 100), "{battery:?}");
            assert!(battery.remaining_mwh.zip(battery.full_mwh).is_none_or(|(remaining, full)| remaining <= full), "{battery:?}");
            let total = together(&[battery.clone(), Battery::default(), battery]);
            assert!(total.percent.is_none_or(|percent| percent <= 100) && total.minutes.is_none_or(|minutes| minutes <= 6000), "{total:?}");
            BatteryWatch::default().step(&total);
        }
        if let Ok(Some(screen)) = machine.brightness(host, device) {
            let levels = screen.levels();
            assert!(levels.is_sorted() && levels.len() > 1);
            for level in [0, 1, 50, 100, u32::MAX] {
                assert!(levels.contains(&screen.nearest(level as u8)) && screen.percent(level) <= 100);
                assert!(levels.contains(&screen.next(level, true)) && levels.contains(&screen.next(level, false)));
            }
        }
        if let Ok(states) = machine.idle_states(host, device) {
            assert!(states.iter().any(|state| state.depth == 1) && states.is_sorted_by_key(|state| state.latency_us), "{states:?}");
        }
        let mut zone = Zone::new(machine.zone_limits(host, device));
        for temperature in [machine.temperature(host, device).ok().flatten(), Some(0), Some(u32::MAX), Some(3000)] {
            zone.step(temperature);
        }
        assert!((2_000..=300_000).contains(&machine.zone_period_ms(host, device)));
    }
    for root in machine.pci_roots(host) {
        for (way, pin) in [(&[(0, 0)][..], 1), (&[(1, 0)], 4), (&[(2, 0), (0, 0)], 2), (&[(28, 0), (31, 7), (5, 0)], 3)] {
            let _ = machine.pci_line(host, &root, way, pin);
        }
    }
    for state in 0..=6 {
        assert!(machine.sleep_type(host, state).ok().flatten().is_none_or(|kind| kind.a < 8 && kind.b < 8));
    }
    bench.balanced();
}

/// The table without its header, damaged in some way.
fn damaged(table: &[u8], dice: &mut Dice) -> Bytes {
    let mut table = table[36..].to_vec();
    match dice.below(6) {
        // Single bytes, and single bits.
        0 | 1 => (0..=dice.below(4)).for_each(|_| {
            let at = dice.below(table.len());
            table[at] = dice.next() as u8;
        }),
        2 => {
            let at = dice.below(table.len());
            table[at] ^= 1 << dice.below(8);
        }
        3 => table.truncate(dice.below(table.len())),
        // A piece is gone, or there twice.
        4 => {
            let from = dice.below(table.len());
            table.drain(from..(from + dice.below(40)).min(table.len()));
        }
        _ => {
            let from = dice.below(table.len());
            let piece = table[from..(from + dice.below(200)).min(table.len())].to_vec();
            let to = dice.below(table.len());
            table.splice(to..to, piece);
        }
    }
    table
}

fn many_damages(of: &[u8], seed: u64, count: usize) {
    let mut dice = Dice(seed);
    for _ in 0..count {
        try_out(of[8], damaged(of, &mut dice));
    }
}

#[test]
fn the_tables_of_qemu_can_be_damaged() {
    many_damages(Q35, 0x1234_5678_9abc_def1, 2_000);
    many_damages(PC, 0xfedc_ba98_7654_3211, 2_000);
}

#[test]
fn the_table_of_a_laptop_can_be_damaged() {
    many_damages(LAPTOP, 0x1a97_0b1a_970b_1a97, 2_000);
}

#[test]
#[ignore = "takes a few minutes"]
fn the_table_of_a_laptop_can_be_damaged_a_great_many_times() {
    many_damages(LAPTOP, 0x0dd1_a970_b0dd_1a97, 200_000);
}

/// The same for as long as it takes to be sure.
#[test]
#[ignore = "takes about ten minutes"]
fn the_tables_of_qemu_can_be_damaged_a_great_many_times() {
    many_damages(Q35, 0x0dd0_1dea_5ca1_ab1e, 100_000);
    many_damages(PC, 0xf005_ba11_0ddb_a115, 100_000);
}

fn each_byte_changed(table: &[u8], every: usize, dice: &mut Dice) {
    for at in (0..table.len() - 36).skip(dice.below(every)).step_by(every) {
        let mut changed = table[36..].to_vec();
        changed[at] = changed[at].wrapping_add(1 + dice.below(255) as u8);
        try_out(table[8], changed);
    }
}

fn cut_at_each_length(table: &[u8], every: usize, dice: &mut Dice) {
    for length in (0..table.len() - 36).skip(dice.below(every)).step_by(every) {
        try_out(table[8], table[36..36 + length].to_vec());
    }
}

#[test]
fn a_byte_can_be_wrong_and_the_end_can_be_missing() {
    let mut dice = Dice(0x7a57_e0fb_ad00_d1e5);
    for table in [Q35, PC] {
        each_byte_changed(table, 8, &mut dice);
        cut_at_each_length(table, 8, &mut dice);
    }
}

#[test]
#[ignore = "takes about a minute"]
fn every_byte_can_be_wrong_and_the_end_can_be_anywhere() {
    let mut dice = Dice(0x7a57_e0fb_ad00_d1e5);
    for table in [Q35, PC] {
        each_byte_changed(table, 1, &mut dice);
        cut_at_each_length(table, 1, &mut dice);
    }
}

/// Answers that are nearly right, made up in many ways.
struct Liar {
    dice: Dice,
}

impl Liar {
    /// What stands where something else belongs.
    fn odd(&mut self, left: usize) -> Bytes {
        const NUMBERS: [u64; 16] = [0, 1, 2, 3, 4, 100, 101, 0x7f, 0xff, 2732, 3000, 0xffff, 0x1_0000, 0x7fff_ffff, 0xffff_ffff, u64::MAX];
        match self.dice.below(8) {
            0 => asm::text(self.dice.one_of(&["", "12", "LNKA", "\\_SB.PCI0", "PNP0C0A"])),
            1 => name(self.dice.one_of(&["DEVI", "LNKA", "PWR0", "NOPE", "\\"])),
            2 => {
                let bytes: Bytes = (0..self.dice.below(24)).map(|_| self.dice.next() as u8).collect();
                asm::buffer(&bytes)
            }
            3 => self.template(),
            4 if left > 0 => {
                let elements: Vec<Bytes> = (0..self.dice.below(5)).map(|_| self.odd(left - 1)).collect();
                asm::package(&elements.iter().map(Vec::as_slice).collect::<Vec<_>>())
            }
            5 => int(self.dice.next()),
            _ => int(*self.dice.one_of(&NUMBERS)),
        }
    }

    /// Descriptors, of which one byte can be wrong.
    fn template(&mut self) -> Bytes {
        const GOOD: [&[u8]; 9] = [
            &[0x23, 0x20, 0x0e, 0x18],
            &[0x22, 0, 0],
            &[0x47, 1, 0x62, 0, 0x62, 0, 1, 1],
            &[0x89, 6, 0, 9, 1, 0, 0, 0, 0],
            &[0x89, 14, 0, 13, 3, 5, 0, 0, 0, 10, 0, 0, 0, 20, 0, 0, 0],
            &[0x86, 9, 0, 1, 0, 0, 0, 0xfe, 0, 0x10, 0, 0],
            &[0x88, 13, 0, 2, 12, 0, 0, 0, 0, 0, 0xff, 0, 0, 0, 0, 1],
            &[0x82, 12, 0, 0x7f, 1, 2, 1, 0x20, 0, 0, 0, 0, 0, 0, 0],
            &[0x8c, 28, 0, 1, 0, 1, 0, 13, 0, 3, 0, 0, 0, 0, 0x17, 0, 0, 0x19, 0, 0x1f, 0, 0, 0, 3, 0, b'D', b'E', b'V', b'I', 0, 0],
        ];
        let mut bytes: Bytes = (0..=self.dice.below(3)).flat_map(|_| self.dice.one_of(&GOOD).to_vec()).collect();
        bytes.extend([0x79, 0]);
        if self.dice.one_in(3) {
            let at = self.dice.below(bytes.len());
            bytes[at] = self.dice.next() as u8;
        }
        asm::buffer(&bytes)
    }

    /// A package as it should be, but for an element now and then, and perhaps
    /// its end.
    fn list(&mut self, right: &[Bytes]) -> Bytes {
        let count = if self.dice.one_in(6) { self.dice.below(right.len() + 1) } else { right.len() };
        let elements: Vec<Bytes> = right[..count].iter().map(|right| if self.dice.one_in(8) { self.odd(2) } else { right.clone() }).collect();
        asm::package(&elements.iter().map(Vec::as_slice).collect::<Vec<_>>())
    }

    fn table(&mut self) -> Bytes {
        let numbers = |numbers: &[u64]| -> Vec<Bytes> { numbers.iter().map(|&number| int(number)).collect() };
        let facts = [self.dice.below(3) as u64, 57_000, 51_300, 1, 11_520, 2_565, 200, 1, 1];
        let words = ["TESTBAT", "4711", "LION", "DUFFOS"].map(asm::text);
        let state = [self.dice.below(8) as u64, 8_500, self.dice.below(60_000) as u64, 11_100];
        let idle = |liar: &mut Liar, depth: u64| [liar.template(), int(depth), int(depth * depth * 100), int(1)];
        let states = [int(3), { let one = idle(self, 1); self.list(&one) }, { let two = idle(self, 2); self.list(&two) }, { let three = idle(self, 3); self.list(&three) }];
        let routes: Vec<Bytes> = (0..8)
            .map(|at| {
                let source = if at % 3 == 0 { asm::ZERO.to_vec() } else { name("\\_SB.LNKA") };
                self.list(&[int((at / 4) << 16 | 0xffff), int(at % 4), source, int(if at % 3 == 0 { 20 + at } else { 0 })])
            })
            .collect();
        let objects: [(&str, Bytes); 27] = [
            ("_ADR", int(self.dice.below(3) as u64 * 0x1_0000)),
            ("_AC0", int(3500)),
            ("_AC1", int(3300)),
            ("_BBN", int(0)),
            ("_BCL", self.list(&numbers(&[100, 50, 0, 25, 50, 75, 100]))),
            ("_BCM", int(0)),
            ("_BIF", self.list(&[numbers(&facts), words.to_vec()].concat())),
            ("_BIX", self.list(&[numbers(&[0]), numbers(&facts[..7]), numbers(&[123, 0, 0, 0, 0, 0, 1, 1]), words.to_vec()].concat())),
            ("_BST", self.list(&numbers(&state))),
            ("_CID", int(0x030a_d041)),
            ("_CRS", self.template()),
            ("_CRT", int(3732)),
            ("_CST", self.list(&states)),
            ("_HID", int(0x080a_d041)),
            ("_HOT", int(3700)),
            ("_PRS", self.template()),
            ("_PRT", self.list(&routes)),
            ("_PRW", self.list(&[int(0x1d), int(4), name("\\_SB.PWR0")])),
            ("_PSV", int(3632)),
            ("_SEG", int(0)),
            ("_STA", int(0x1f)),
            ("_TMP", int(3000 + self.dice.below(1000) as u64)),
            ("_TZP", int(300)),
            ("_S3_", self.list(&numbers(&[5, 5, 0, 0]))),
            ("_S5_", self.list(&numbers(&[7, 7, 0, 0]))),
            ("_DSM", asm::buffer(&[3])),
            ("_OSC", asm::buffer(&[0, 0, 0, 0, 0x1f, 0, 0, 0, 0x1e, 0, 0, 0])),
        ];
        let mut some = |only: Option<&[&str]>| -> Bytes {
            let mut inside = Bytes::new();
            for (called, value) in &objects {
                if only.is_none_or(|only| only.contains(called)) && !self.dice.one_in(6) {
                    inside.extend(asm::def_name(called, &if self.dice.one_in(12) { self.odd(2) } else { value.clone() }));
                }
            }
            inside
        };
        let link = [some(Some(&["_CRS", "_PRS", "_STA"])), asm::method("_SRS", 1, &[&asm::store(&asm::arg(0), &name("_CRS"))])].concat();
        let (sleep, device) = (some(Some(&["_S3_", "_S5_"])), some(None));
        let below = [device, asm::device("DEVI", &[&some(None)])].concat();
        let power = part(op::POWER_RESOURCE, &[&name("PWR0"), &[0], &[0, 0]]);
        all(&[&sleep, &asm::scope("\\_SB", &[&power, &asm::device("LNKA", &[&link]), &asm::device("PCI0", &[&below])])])
    }
}

fn many_lies(seed: u64, count: usize) {
    let mut liar = Liar { dice: Dice(seed) };
    for at in 0..count {
        let mut bench = Bench { machine: Machine::new(1 + (at % 2) as u8, Limits::default()), host: FakeHost::new() };
        bench.load(&[&liar.table()]);
        ask_everything(&mut bench);
    }
}

#[test]
fn answers_that_are_nearly_right_do_no_harm() {
    many_lies(0x11ed_70b0_74e5_1de5, 10_000);
}

#[test]
#[ignore = "takes several minutes"]
fn a_great_many_answers_that_are_nearly_right_do_no_harm() {
    many_lies(0x5111_1e5a_11da_7105, 1_000_000);
}

/// Programs made after the grammar of the language, with everything in them
/// that can be written down, and hardly anything that makes sense.
struct Author {
    dice: Dice,
    ops: Vec<&'static Op>,
}

/// So few names that they meet again. The first ones lead to numbers and
/// bytes, with which a program gets further than with the others.
const NAMES: [&str; 22] = [
    "AAAA", "BBBB", "\\AAAA", "\\BBBB", "FLD0", "FLD1", "CCCC", "DDDD", "EEEE", "^AAAA", "\\_SB_.CCCC", "AAAA.BBBB", "\\_SB_", "\\_GL_", "\\_OSI", "", "REGI", "FLD2", "FLD3", "FLD4", "MUTX", "SSDT",
];

/// How many of them are taken most of the time.
const USUAL: usize = 6;

impl Author {
    fn new(seed: u64) -> Author {
        Author { dice: Dice(seed), ops: (0..=u16::MAX).filter_map(operation).collect() }
    }

    fn name(&mut self) -> Bytes {
        let count = if self.dice.one_in(6) { NAMES.len() } else { USUAL };
        name(self.dice.one_of(&NAMES[..count]))
    }

    /// How a field is read and written.
    fn flags(&mut self) -> u8 {
        self.dice.below(6) as u8 | (self.dice.next() as u8 & 0x70)
    }

    fn slot(&mut self) -> Bytes {
        vec![0x60 + self.dice.below(15) as u8]
    }

    fn simple(&mut self) -> Bytes {
        match self.dice.below(8) {
            0 => self.slot(),
            1 => self.name(),
            2 => asm::ONES.to_vec(),
            3 => asm::text(self.dice.one_of(&["", "AAAA", "12", "0xffffffffffffffff", "\\_SB.CCCC", "OEM1", "MAKER"])),
            4 => int(self.dice.next()),
            _ => int(self.dice.below(10) as u64),
        }
    }

    fn value(&mut self, left: usize) -> Bytes {
        if left == 0 || self.dice.one_in(3) {
            return self.simple();
        }
        self.operation(left - 1, true)
    }

    fn operation(&mut self, left: usize, has_value: bool) -> Bytes {
        let op = loop {
            let op = *self.dice.one_of(&self.ops);
            // Some end nearly every program they are in, and are to be rare.
            let chances = match op.code {
                op::UNLOAD | op::FATAL => 50,
                op::BREAK | op::CONTINUE | op::RETURN | op::SIGNAL | op::RESET | op::WAIT => 10,
                op::DEREF_OF | op::INDEX | op::CONCATENATE_RESOURCES | op::MATCH if !self.dice.one_in(3) => 3,
                _ => 1,
            };
            if (op.has_value == has_value || self.dice.one_in(50)) && self.dice.one_in(chances) {
                break op;
            }
        };
        let mut takes = Vec::new();
        for take in op.takes {
            takes.extend(match take {
                Take::Term | Take::Later => self.value(left),
                Take::Thing => match self.dice.below(8) {
                    0 => self.value(left),
                    1..4 => self.slot(),
                    _ => self.name(),
                },
                Take::Target => match self.dice.below(8) {
                    0 => self.value(left),
                    1..4 => asm::NOWHERE.to_vec(),
                    4 => self.name(),
                    _ => self.slot(),
                },
                Take::Name => self.name(),
                Take::Byte => vec![self.dice.below(8) as u8],
                Take::Word => vec![self.dice.next() as u8, 0],
                Take::DWord => vec![self.dice.next() as u8, 0, 0, 0],
                Take::Part => Vec::new(),
            });
        }
        if op.takes.first() != Some(&Take::Part) {
            return asm::op(op.code, &[&takes]);
        }
        let inside = match op.code {
            op::BUFFER | op::FIELD | op::INDEX_FIELD | op::BANK_FIELD => (0..self.dice.below(12)).map(|_| self.dice.next() as u8).collect(),
            op::PACKAGE | op::VAR_PACKAGE => (0..self.dice.below(5)).flat_map(|_| self.value(left)).collect(),
            _ => self.statements(left),
        };
        part(op.code, &[&takes, &inside])
    }

    fn statements(&mut self, left: usize) -> Bytes {
        let count = 1 + self.dice.below(1 + 2 * left);
        (0..count)
            .flat_map(|_| {
                let has_value = self.dice.one_in(2);
                self.operation(left.saturating_sub(1), has_value)
            })
            .collect()
    }

    /// A table with a few things to work with, and then whatever comes.
    fn table(&mut self) -> Bytes {
        let known = all(&[
            &asm::def_name("AAAA", &int(5)),
            &asm::def_name("BBBB", &asm::buffer(&[1, 2, 3, 4, 5, 6, 7, 8, 9])),
            &asm::def_name("CCCC", &asm::package(&[&int(1), &asm::text("two"), &asm::package(&[&int(3)])])),
            // Registers that are reached in all three ways, in one of the
            // spaces there are.
            &asm::region("REGI", self.dice.below(7) as u8, &int(0x40), &int(16)),
            &asm::fields("REGI", self.flags(), &[&asm::named("FLD0", 1 + self.dice.below(70)), &asm::named("FLD1", 1 + self.dice.below(16))]),
            &asm::index_fields("FLD0", "FLD1", self.flags(), &[&asm::unnamed(self.dice.below(20)), &asm::named("FLD2", 1 + self.dice.below(70))]),
            &asm::bank_fields("REGI", "FLD1", asm::ONE, self.flags(), &[&asm::named("FLD3", 1 + self.dice.below(40))]),
            &asm::op(op::MUTEX, &[&name("MUTX"), &[0]]),
            &asm::def_name("SSDT", &asm::buffer(OTHER)),
        ]);
        let method = asm::method("DDDD", self.dice.below(8) as u8, &[&self.statements(4)]);
        let mut table = all(&[&known, &method, &self.statements(4), &asm::method("EEEE", 2, &[&self.statements(5)])]);
        if self.dice.one_in(4) {
            let at = self.dice.below(table.len());
            table[at] = self.dice.next() as u8;
        }
        table
    }
}

/// The programs run with little stack: nobody has to think of a way to nest
/// things for it to be tried.
fn many_programs(seed: u64, count: usize) {
    const TOGETHER: usize = 1000;
    let mut author = Author::new(seed);
    for _ in 0..count / TOGETHER {
        let tables: Vec<Bytes> = (0..TOGETHER).map(|_| author.table()).collect();
        on_a_small_stack(|| tables.into_iter().enumerate().for_each(|(at, table)| try_out(1 + (at % 2) as u8, table)));
    }
}

#[test]
fn programs_without_sense_come_to_an_end() {
    many_programs(0x5eed_0f7e_57ed_c0de, 50_000);
}

#[test]
#[ignore = "takes several minutes"]
fn a_great_many_programs_without_sense_come_to_an_end() {
    many_programs(0xbad_cafe_dead_beef, 1_000_000);
}

#[test]
fn bytes_without_any_order_come_to_an_end() {
    let mut dice = Dice(0x0123_4567_89ab_cdef);
    // Some of them only of the bytes that begin something.
    let begins: Vec<u8> = (0..=0xff_u8).filter(|&byte| operation(u16::from(byte)).is_some()).chain([0x5b, 0, 1, 0x60, 0x68, b'A', 0x2e, 0x2f, 0x0d]).collect();
    for round in 0..20_000 {
        let length = dice.below(300);
        let table: Bytes = (0..length).map(|_| if round % 2 == 0 { dice.next() as u8 } else { *dice.one_of(&begins) }).collect();
        try_out(2, asm::method("MAIN", 7, &[&table]));
        try_out(2, table);
    }
}
