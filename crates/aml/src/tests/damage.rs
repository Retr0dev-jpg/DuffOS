//! Tables that are broken, and programs nobody has thought about. Whatever
//! they say, there is an answer or an error, soon, and nothing is left over.

use super::asm::{self, Bytes, all, int, name, part};
use super::tables::{PC, Q35};
use super::*;
use crate::code::{Op, Take, op, operation};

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
    let devices: Vec<_> = bench.machine.devices().collect();
    for device in devices {
        bench.machine.ids(&mut bench.host, device);
        bench.machine.status(&mut bench.host, device);
    }
    bench.machine.event_methods();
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

fn many_programs(seed: u64, count: usize) {
    let mut author = Author::new(seed);
    for at in 0..count {
        let table = author.table();
        try_out(1 + (at % 2) as u8, table);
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
