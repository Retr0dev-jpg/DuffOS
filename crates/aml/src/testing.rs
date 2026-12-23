//! A made-up computer that remembers everything that is done to it.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::host::{Fault, Host, Space};

/// One time that a table read or wrote something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    pub write: bool,
    pub space: Space,
    pub address: u64,
    pub bytes: u8,
    pub value: u64,
}

/// A computer without a computer: every space is a row of bytes, and time
/// only goes by when somebody waits.
#[derive(Debug, Default)]
pub struct FakeHost {
    cells: BTreeMap<(Space, u64), u8>,
    /// Everything that was read and written, in its order.
    pub log: Vec<Access>,
    /// Spaces that answer with a fault instead.
    pub faults: Vec<(Space, Fault)>,
    /// The clock, in steps of 100 nanoseconds.
    pub now: u64,
    /// How far the clock goes on by itself each time somebody looks at it.
    pub each_look: u64,
    /// Everything that was waited for, in microseconds.
    pub waited_us: Vec<u64>,
    /// The tables that others can ask for.
    pub tables: Vec<&'static [u8]>,
    /// What the tables wrote for the log.
    pub said: Vec<String>,
    /// Whether the lock of the firmware is taken, and whether it can be.
    pub lock_taken: bool,
    /// How often it was taken.
    pub locked: u32,
    pub lock_refused: bool,
}

impl FakeHost {
    pub fn new() -> FakeHost {
        FakeHost::default()
    }

    /// Puts something into a space without a line in the log.
    pub fn set(&mut self, space: Space, address: u64, bytes: u8, value: u64) {
        for (at, byte) in value.to_le_bytes().into_iter().enumerate().take(usize::from(bytes)) {
            self.cells.insert((space, address.wrapping_add(at as u64)), byte);
        }
    }

    /// What is in a space, without a line in the log. Where nobody put
    /// anything, memory has a 0; the buses have all bits set, as where no
    /// device answers.
    pub fn get(&self, space: Space, address: u64, bytes: u8) -> u64 {
        let nothing = if matches!(space, Space::Io | Space::PciConfig { .. }) { 0xff } else { 0 };
        (0..u64::from(bytes.min(8))).rev().fold(0, |value, at| {
            let byte = self.cells.get(&(space, address.wrapping_add(at))).copied().unwrap_or(nothing);
            value << 8 | u64::from(byte)
        })
    }

    fn fault(&self, space: Space) -> Result<(), Fault> {
        match self.faults.iter().find(|(refused, _)| *refused == space) {
            Some(&(_, fault)) => Err(fault),
            None => Ok(()),
        }
    }
}

impl Host for FakeHost {
    fn read(&mut self, space: Space, address: u64, bytes: u8) -> Result<u64, Fault> {
        self.fault(space)?;
        let value = self.get(space, address, bytes);
        self.log.push(Access { write: false, space, address, bytes, value });
        Ok(value)
    }

    fn write(&mut self, space: Space, address: u64, bytes: u8, value: u64) -> Result<(), Fault> {
        self.fault(space)?;
        self.set(space, address, bytes, value);
        self.log.push(Access { write: true, space, address, bytes, value });
        Ok(())
    }

    fn sleep_ms(&mut self, ms: u64) {
        self.waited_us.push(ms * 1000);
        self.now += ms * 10_000;
    }

    fn stall_us(&mut self, us: u64) {
        self.waited_us.push(us);
        self.now += us * 10;
    }

    fn now_100ns(&mut self) -> u64 {
        self.now += self.each_look;
        self.now
    }

    fn global_lock(&mut self, take: bool) -> bool {
        if take && (self.lock_refused || self.lock_taken) {
            return false;
        }
        self.lock_taken = take;
        self.locked += u32::from(take);
        true
    }

    fn table(&mut self, number: usize) -> Option<&'static [u8]> {
        self.tables.get(number).copied()
    }

    fn debug(&mut self, text: &str) {
        self.said.push(text.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_made_up_computer_keeps_what_was_written_and_remembers_who_asked() {
        let mut host = FakeHost::new();
        let pci = Space::PciConfig { bus: 0, device: 31, function: 0 };
        assert_eq!(host.read(pci, 0, 4), Ok(0xffff_ffff));
        assert_eq!(host.read(Space::Memory, 0, 4), Ok(0));
        host.set(Space::Memory, 0x1000, 4, 0x1234_5678);
        host.write(Space::Memory, 0x1002, 1, 0xab).unwrap();
        assert_eq!(host.read(Space::Memory, 0x1000, 8), Ok(0x12ab_5678));
        assert_eq!(host.log.len(), 4);
        assert_eq!(host.log[2], Access { write: true, space: Space::Memory, address: 0x1002, bytes: 1, value: 0xab });
        host.faults.push((Space::EmbeddedControl, Fault::TimedOut));
        assert_eq!(host.read(Space::EmbeddedControl, 0, 1), Err(Fault::TimedOut));
        assert_eq!(host.write(Space::EmbeddedControl, 0, 1, 1), Err(Fault::TimedOut));
        assert_eq!(host.log.len(), 4);
    }

    #[test]
    fn time_goes_by_when_somebody_waits() {
        let mut host = FakeHost::new();
        host.sleep_ms(3);
        host.stall_us(50);
        assert_eq!(host.now_100ns(), 30_500);
        host.each_look = 7;
        assert_eq!((host.now_100ns(), host.now_100ns()), (30_507, 30_514));
        assert_eq!(host.waited_us, [3000, 50]);
    }

    #[test]
    fn the_lock_of_the_firmware_is_there_once() {
        let mut host = FakeHost::new();
        assert!(host.global_lock(true));
        assert!(!host.global_lock(true));
        assert!(host.global_lock(false));
        assert_eq!(host.locked, 1);
        host.lock_refused = true;
        assert!(!host.global_lock(true));
    }
}
