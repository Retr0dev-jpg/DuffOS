//! What the programs in the tables of the firmware get at, and what is kept from
//! them.
//!
//! The ACPI tables bring programs that the kernel runs (`duffos-aml`), and those
//! read and write memory, ports and the configuration of PCI devices at
//! addresses only the maker of the computer knows the meaning of. Nobody can
//! tell whether they are right. A few places belong to the kernel, though: its
//! memory, the controllers of the interrupts, and the disk the system is on. A
//! table that names one of them is wrong or means harm, and does not get there
//! by any of the ways there are, which are more than one: the configuration of
//! a PCI device is also in memory, and behind two ports.
//!
//! The kernel gathers what is where in this computer, and the questions are
//! answered here.

/// Addresses that lie side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The first of them.
    pub start: u64,
    /// The one after the last.
    pub end: u64,
}

impl Span {
    /// `bytes` addresses from `start` on.
    pub const fn new(start: u64, bytes: u64) -> Self {
        Self { start, end: start.saturating_add(bytes) }
    }

    /// Whether any of `bytes` addresses from `address` on is one of these.
    fn meets(&self, address: u64, bytes: u64) -> bool {
        address < self.end && address.saturating_add(bytes) > self.start
    }
}

/// How a part of the memory is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// A table neither reads nor writes there.
    Closed,
    /// A table may read there.
    ReadOnly,
}

/// Where a function of a PCI device is, on the buses this kernel knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

/// Memory that is the configuration of the PCI devices of some buses, as the
/// table MCFG says: 4 KiB for each function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// Where bus 0 is, or would be.
    pub base: u64,
    pub first_bus: u8,
    pub last_bus: u8,
}

/// Bits of an address in such a window: the register, the function, the device.
const REGISTER_BITS: u32 = 12;
const FUNCTION_BITS: u32 = 3;
const DEVICE_BITS: u32 = 5;
const BUS_BITS: u32 = REGISTER_BITS + FUNCTION_BITS + DEVICE_BITS;
/// Bytes that a function has there.
pub const CONFIG_BYTES: u64 = 1 << REGISTER_BITS;

impl Window {
    /// Where the configuration of a function is, if it is in this window.
    pub fn address(&self, place: Place) -> Option<u64> {
        let Place { bus, device, function } = place;
        let within = (u64::from(bus) << (DEVICE_BITS + FUNCTION_BITS) | u64::from(device & 31) << FUNCTION_BITS | u64::from(function & 7)) << REGISTER_BITS;
        (self.first_bus..=self.last_bus).contains(&bus).then(|| self.base.checked_add(within))?
    }

    /// All of its memory.
    fn span(&self) -> Span {
        let at = |buses: u64| self.base.saturating_add(buses << BUS_BITS);
        Span { start: at(u64::from(self.first_bus)), end: at(u64::from(self.last_bus) + 1) }
    }

    /// The function an address in this window belongs to, and its register.
    fn place(&self, address: u64) -> (Place, u16) {
        let within = address.wrapping_sub(self.base);
        let part = |shift: u32, bits: u32| (within >> shift & ((1 << bits) - 1)) as u8;
        let place = Place {
            bus: part(BUS_BITS, 8),
            device: part(REGISTER_BITS + FUNCTION_BITS, DEVICE_BITS),
            function: part(REGISTER_BITS, FUNCTION_BITS),
        };
        (place, (within % CONFIG_BYTES) as u16)
    }
}

/// What becomes of an access to one port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Port {
    /// It may be done.
    Open,
    /// It is passed over: reading gives 0, and what is written is lost. The
    /// method goes on.
    PassedOver,
    /// It must not be done.
    Kept,
}

/// Ports that no table gets at, on any computer: the old interrupt controllers,
/// the clock and its timer, the old DMA controllers, and the two that lead to
/// the configuration of the PCI devices, with the one that resets the computer
/// between them.
///
/// Windows has kept them from the tables since XP, without a word to the method
/// that wanted there, and Linux does the same. So there are tables that name
/// them all the same, and work because nothing happens.
const PASSED_OVER: [(u16, u16); 16] = [
    (0x00, 0x0F),
    (0x20, 0x21),
    (0x40, 0x43),
    (0x48, 0x4B),
    (0x70, 0x71),
    (0x74, 0x76),
    (0x81, 0x83),
    (0x87, 0x87),
    (0x89, 0x8B),
    (0x8F, 0x91),
    (0x93, 0x94),
    (0x96, 0x97),
    (0xA0, 0xA1),
    (0xC0, 0xDF),
    (0x4D0, 0x4D1),
    (0xCF8, 0xCFF),
];

/// The part of the configuration that every device has: which device it is, at
/// which addresses it answers, and whether it does. That of a bridge says what
/// goes to the devices behind it.
const HEADER_BYTES: u64 = 0x40;

/// What a table gets at in one computer.
#[derive(Debug, Clone, Copy)]
pub struct Reach<'a> {
    /// The first address that the processor cannot form. Anything from there on
    /// would be a fault of the kernel.
    pub end: u64,
    /// Memory that is kept, in any order.
    pub memory: &'a [(Span, Guard)],
    /// Ports that are kept, besides those of every computer.
    pub ports: &'a [Span],
    /// Where the configuration of the PCI devices is in memory.
    pub windows: &'a [Window],
    /// The controllers of the disks: a table does not get at their configuration.
    pub disks: &'a [Place],
    /// The bridges on the way to them. A table may read all of their
    /// configuration, and has to for what is behind them, but does not change
    /// what goes through.
    pub bridges: &'a [Place],
}

impl Reach<'_> {
    /// Whether `bytes` bytes of memory from `address` on may be read or, with
    /// `write`, written.
    pub fn memory(&self, address: u64, bytes: u64, write: bool) -> bool {
        let is_there = address.checked_add(bytes).is_some_and(|end| end <= self.end);
        let is_kept = self.memory.iter().any(|(span, guard)| span.meets(address, bytes) && (write || *guard == Guard::Closed));
        // Each byte for itself: one that is not aligned can have two owners.
        let may_configure = |address: u64| {
            let window = self.windows.iter().find(|window| window.span().meets(address, 1));
            window.is_none_or(|window| {
                let (place, register) = window.place(address);
                self.config(place, u64::from(register), 1, write)
            })
        };
        is_there && !is_kept && (0..bytes).all(|at| may_configure(address + at))
    }

    /// Whether the configuration of a function may be read or, with `write`,
    /// written: `bytes` bytes from `register` on.
    pub fn config(&self, place: Place, register: u64, bytes: u64, write: bool) -> bool {
        if self.disks.contains(&place) || register.saturating_add(bytes) > CONFIG_BYTES {
            return false;
        }
        !(write && register < HEADER_BYTES && self.bridges.contains(&place))
    }

    /// What becomes of an access to the port `port`.
    pub fn port(&self, port: u64) -> Port {
        let Ok(number) = u16::try_from(port) else {
            return Port::Kept;
        };
        if PASSED_OVER.iter().any(|&(first, last)| (first..=last).contains(&number)) {
            Port::PassedOver
        } else if self.ports.iter().any(|span| span.meets(port, 1)) {
            Port::Kept
        } else {
            Port::Open
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISK: Place = Place { bus: 1, device: 0, function: 0 };
    const BRIDGE: Place = Place { bus: 0, device: 28, function: 4 };
    const OTHER: Place = Place { bus: 0, device: 31, function: 0 };

    const REACH: Reach = Reach {
        end: 1 << 39,
        memory: &[
            (Span::new(0x10_0000, 0x7000_0000), Guard::Closed),
            (Span::new(0x7FF0_0000, 0x1234), Guard::ReadOnly),
            (Span::new(0xFEC0_0000, 0x1000), Guard::Closed),
        ],
        ports: &[Span::new(0xC040, 32)],
        windows: &[Window { base: 0xB000_0000, first_bus: 0, last_bus: 0x7F }],
        disks: &[DISK],
        bridges: &[BRIDGE],
    };

    fn read(address: u64, bytes: u64) -> bool {
        REACH.memory(address, bytes, false)
    }

    fn write(address: u64, bytes: u64) -> bool {
        REACH.memory(address, bytes, true)
    }

    #[test]
    fn what_the_kernel_has_is_kept_to_the_last_byte() {
        for (address, bytes, may) in [
            (0xF_FFFC, 4, true),
            (0xF_FFFD, 4, false),
            (0x10_0000, 1, false),
            (0x4000_0000, 8, false),
            (0x700F_FFFF, 1, false),
            (0x7010_0000, 8, true),
            (0xFEBF_FFFF, 2, false),
            (0xFEC0_0FFF, 1, false),
            (0xFEC0_1000, 4, true),
        ] {
            assert_eq!((read(address, bytes), write(address, bytes)), (may, may), "{address:#x}");
        }
        assert!(read(0x7FF0_0000, 8) && read(0x7FF0_1233, 4));
        assert!(!write(0x7FF0_0000, 8) && !write(0x7FF0_1233, 4) && write(0x7FF0_1234, 4));
    }

    #[test]
    fn an_address_the_processor_cannot_form_is_kept() {
        assert!(read((1 << 39) - 8, 8));
        for address in [(1 << 39) - 4, 1 << 39, 1 << 52, u64::MAX - 7, u64::MAX] {
            assert!(!read(address, 8) && !write(address, 8), "{address:#x}");
        }
    }

    #[test]
    fn the_disk_is_kept_by_each_way_to_its_configuration() {
        let window = REACH.windows[0];
        assert_eq!(window.address(DISK), Some(0xB010_0000));
        assert_eq!(window.address(BRIDGE), Some(0xB00E_4000));
        assert_eq!(window.address(Place { bus: 0x80, ..DISK }), None);
        for write in [false, true] {
            for register in [0, 4, 0x40, 0xFF, 0x100, 0xFFC] {
                assert!(!REACH.config(DISK, register, 1, write));
                assert!(!REACH.memory(0xB010_0000 + register, 1, write));
                assert!(REACH.config(OTHER, register, 1, write));
                assert!(REACH.memory(0xB00F_8000 + register, 1, write));
            }
            // One that begins at its neighbour and ends in it, and the one behind.
            assert!(!REACH.memory(0xB00F_FFFE, 4, write));
            assert!(REACH.memory(0xB010_1000, 4, write));
        }
    }

    #[test]
    fn what_goes_through_the_bridge_before_the_disk_stays_as_it_is() {
        for register in [0, 4, 0x19, 0x20, 0x3F] {
            assert!(REACH.config(BRIDGE, register, 1, false));
            assert!(!REACH.config(BRIDGE, register, 1, true));
            assert!(!write(0xB00E_4000 + register, 1));
        }
        // Its own registers are for the firmware: slots, power, events.
        assert!(REACH.config(BRIDGE, 0x40, 4, true) && write(0xB00E_40A0, 4));
        assert!(!write(0xB00E_403E, 4));
    }

    #[test]
    fn a_window_ends_where_its_buses_do() {
        let window = Window { base: 0xE000_0000, first_bus: 0x10, last_bus: 0x1F };
        assert_eq!(window.span(), Span { start: 0xE100_0000, end: 0xE200_0000 });
        let place = Place { bus: 0x1F, device: 31, function: 7 };
        assert_eq!(window.address(place), Some(0xE1FF_F000));
        assert_eq!(window.place(0xE1FF_F123), (place, 0x123));
        // One that would go on behind the end of all addresses.
        let odd = Window { base: u64::MAX - 0xFFF, first_bus: 0, last_bus: 255 };
        assert_eq!(odd.address(Place { bus: 1, device: 0, function: 0 }), None);
        assert_eq!(odd.span().end, u64::MAX);
    }

    #[test]
    fn a_register_behind_the_last_is_kept() {
        assert!(REACH.config(OTHER, 0xFFC, 4, false));
        assert!(!REACH.config(OTHER, 0xFFD, 4, false));
        assert!(!REACH.config(OTHER, u64::MAX, 4, false));
    }

    #[test]
    fn ports_are_open_kept_or_passed_over() {
        for port in [0x20, 0x21, 0x43, 0x70, 0x71, 0xA0, 0xDF, 0x4D1, 0xCF8, 0xCF9, 0xCFC, 0xCFF] {
            assert_eq!(REACH.port(port), Port::PassedOver, "{port:#x}");
        }
        for port in [0x10, 0x60, 0x62, 0x64, 0x66, 0x72, 0x80, 0xB2, 0x4D2, 0x604, 0xCD6, 0xCF7, 0xD00, 0xC060, 0xFFFF] {
            assert_eq!(REACH.port(port), Port::Open, "{port:#x}");
        }
        for port in [0xC040, 0xC05F, 0x1_0000, 0x1_0070, u64::MAX] {
            assert_eq!(REACH.port(port), Port::Kept, "{port:#x}");
        }
    }
}
