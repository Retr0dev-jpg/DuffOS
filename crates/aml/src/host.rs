//! What the interpreter asks of the computer it runs on.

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
/// the tests another ([`crate::testing::FakeHost`]).
pub trait Host {
    /// Reads 1, 2, 4 or 8 bytes in one go.
    fn read(&mut self, space: Space, address: u64, bytes: u8) -> Result<u64, Fault>;
    /// Writes 1, 2, 4 or 8 bytes in one go.
    fn write(&mut self, space: Space, address: u64, bytes: u8, value: u64) -> Result<(), Fault>;
    /// Waits, and lets others work meanwhile.
    fn sleep_ms(&mut self, ms: u64);
    /// Waits a moment that is too short for others to use.
    fn stall_us(&mut self, us: u64);
    /// A clock in steps of 100 nanoseconds that only goes forward.
    fn now_100ns(&mut self) -> u64;
    /// Takes the lock that the firmware shares with the system, or gives it
    /// back. `false` if it could not be had.
    fn global_lock(&mut self, take: bool) -> bool;
    /// What a table has to say for whoever writes tables.
    fn debug(&mut self, text: &str);
}
