//! What the interpreter asks of the computer it runs on.

use core::fmt;

/// A space with addresses that a table can read and write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Space {
    Memory,
    Io,
    /// The configuration of one function on the PCI bus.
    PciConfig { bus: u8, device: u8, function: u8 },
    /// The registers of the embedded controller.
    EmbeddedControl,
    /// The bytes that the clock keeps with its battery.
    Cmos,
}

/// As the log names it, before an address.
impl fmt::Display for Space {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Space::Memory => f.write_str("memory"),
            Space::Io => f.write_str("port"),
            Space::PciConfig { bus, device, function } => write!(f, "configuration of {bus:02x}:{device:02x}.{function}"),
            Space::EmbeddedControl => f.write_str("embedded controller"),
            Space::Cmos => f.write_str("memory of the clock"),
        }
    }
}

/// Why the host did not read or write something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// This computer has no such space, or nobody has a driver for it.
    NoSuchSpace,
    /// There is something a table has no business with.
    Refused,
    /// The device did not answer.
    TimedOut,
}

/// The computer, as far as the tables need it. The kernel has one kind, and
/// the tests another (`testing::FakeHost`).
pub trait Host {
    /// Reads 1, 2, 4 or 8 bytes in one go.
    ///
    /// 8 are only asked for in memory; the embedded controller and the clock
    /// give one at a time. In memory and in the configuration of a device the
    /// address is a multiple of the width. Whether the firmware has any
    /// business at an address is for the host to say: a table can ask for all
    /// of them, and also for a port above 0xffff or for the byte 0x1000 of a
    /// controller that has 256.
    fn read(&mut self, space: Space, address: u64, bytes: u8) -> Result<u64, Fault>;
    /// Writes 1, 2, 4 or 8 bytes in one go, with the same promises.
    fn write(&mut self, space: Space, address: u64, bytes: u8, value: u64) -> Result<(), Fault>;
    /// Waits, and lets others work meanwhile.
    fn sleep_ms(&mut self, ms: u64);
    /// Waits a moment that is too short for others to use.
    fn stall_us(&mut self, us: u64);
    /// A clock in steps of 100 nanoseconds that only goes forward.
    fn now_100ns(&mut self) -> u64;
    /// Takes the lock that the firmware shares with the system, or gives it
    /// back. `false` if it could not be had; how long to wait for it is for
    /// the host to say. It is never taken twice without being given back.
    fn global_lock(&mut self, take: bool) -> bool;
    /// The ACPI tables of the computer with their headers, one for each number
    /// from 0 on: some are named by others, or loaded by them.
    fn table(&mut self, number: usize) -> Option<&'static [u8]>;
    /// What a table has to say for whoever writes tables.
    fn debug(&mut self, text: &str);
}
