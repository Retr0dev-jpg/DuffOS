//! Tables made for the purpose, and those of QEMU, run on a made-up computer.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::testing::FakeHost;
use tables::Q35;
use crate::{Error, Kind, Limits, Loaded, Machine, Value, Why};

mod asm;
mod damage;
mod flow;
mod forgiven;
mod laptop;
mod limits;
mod loading;
mod opcodes;
mod pci;
mod places;
mod power;
mod regions;
mod resources;
mod start;
mod tables;
mod values;

/// A machine with one table, and the computer it runs on.
struct Bench {
    machine: Machine,
    host: FakeHost,
}

impl Bench {
    /// Numbers have 64 bits. The table has to be without a fault.
    fn new(table: &[&[u8]]) -> Bench {
        Bench::with(2, Limits::default(), table)
    }

    fn with(revision: u8, limits: Limits, table: &[&[u8]]) -> Bench {
        let mut bench = Bench { machine: Machine::new(revision, limits), host: FakeHost::new() };
        let loaded = bench.load(table);
        assert!(loaded.faults.is_empty(), "{:?}", loaded.faults);
        bench
    }

    /// Loads one more table, which may have faults.
    fn load(&mut self, table: &[&[u8]]) -> Loaded {
        let loaded = self.machine.load(&mut self.host, "TEST", table.concat()).unwrap();
        self.balanced();
        loaded
    }

    fn run(&mut self, path: &str, arguments: &[Value]) -> Result<Value, Error> {
        let answer = self.machine.evaluate(&mut self.host, path, arguments);
        self.balanced();
        answer
    }

    /// What a method without arguments answers.
    fn get(&mut self, path: &str) -> Value {
        self.run(path, &[]).unwrap()
    }

    fn why(&mut self, path: &str) -> Why {
        self.run(path, &[]).unwrap_err().why
    }

    /// Nothing of a run is left, and the account of the memory is right.
    fn balanced(&self) {
        assert_eq!(self.machine.left_over, 0);
        assert_eq!(self.machine.tree.bytes(), self.machine.tree.counted_bytes());
    }

    fn remarks(&mut self) -> Vec<String> {
        self.machine.take_remarks()
    }
}

/// What a method answers that consists of these statements.
fn answer(statements: &[&[u8]]) -> Result<Value, Why> {
    let mut bench = Bench::new(&[&asm::method("MAIN", 0, statements)]);
    bench.run("MAIN", &[]).map_err(|error| error.why)
}

/// What an expression is worth.
fn worth(expression: &[u8]) -> Value {
    answer(&[&asm::give(expression)]).unwrap()
}

/// The same where numbers have 32 bits.
fn worth_narrow(expression: &[u8]) -> Value {
    let mut bench = Bench::with(1, Limits::default(), &[&asm::method("MAIN", 0, &[&asm::give(expression)])]);
    bench.get("MAIN")
}

fn number(number: u64) -> Value {
    Value::Integer(number)
}

fn words(text: &str) -> Value {
    Value::Text(text.as_bytes().to_vec())
}

fn bytes(bytes: &[u8]) -> Value {
    Value::Buffer(bytes.to_vec())
}
