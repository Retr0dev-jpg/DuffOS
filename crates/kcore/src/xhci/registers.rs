//! The registers of a controller and its ports, as far as they are more than
//! plain numbers.

use core::fmt;

use crate::usb::Speed;

/// A version number in binary coded decimal, as controllers report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BcdVersion(pub u16);

impl BcdVersion {
    /// Whether this is an xHCI from before the first edition of the
    /// specification, which left some fields of the TRBs out or meant them in
    /// another way.
    pub fn is_before_1_0(self) -> bool {
        self.0 < 0x0100
    }
}

impl fmt::Display for BcdVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:x}.{:x}", self.0 >> 8, (self.0 >> 4) & 0xF)?;
        match self.0 & 0xF {
            0 => Ok(()),
            patch => write!(f, ".{patch:x}"),
        }
    }
}

/// Number of 32-bit capability registers every controller has.
pub const CAPABILITY_WORDS: usize = 7;
/// Number of those [`Capabilities::parse`] reads. A controller whose operational
/// registers begin earlier does not have the last one.
pub const ALL_CAPABILITY_WORDS: usize = 8;

/// What the capability registers say about a controller (section 5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Offset of the operational registers.
    pub operational_offset: usize,
    pub version: BcdVersion,
    /// Most device slots the controller can run.
    pub max_slots: u8,
    /// Number of ports.
    pub max_ports: u8,
    /// Pages of memory the controller wants for its own use.
    pub scratchpad_buffers: usize,
    /// Whether the controller takes addresses of more than 32 bits.
    pub wide_addresses: bool,
    /// Size of a context: 32 or 64 bytes.
    pub context_bytes: usize,
    /// Whether the controller finds out itself how many bursts an isochronous
    /// endpoint has in a period, and must not be told.
    pub counts_bursts: bool,
    /// Offset of the first extended capability; zero if there is none.
    pub extended_offset: usize,
    /// Offset of the doorbell registers.
    pub doorbell_offset: usize,
    /// Offset of the runtime registers.
    pub runtime_offset: usize,
}

impl Capabilities {
    /// Reads the capability registers: the first [`ALL_CAPABILITY_WORDS`]
    /// 32-bit words of the register block, the last of them zero if the
    /// controller has no such register.
    pub fn parse(words: &[u32; ALL_CAPABILITY_WORDS]) -> Self {
        let [first, structural1, structural2, _, capability1, doorbell, runtime, capability2] = *words;
        Self {
            operational_offset: (first & 0xFF) as usize,
            version: BcdVersion((first >> 16) as u16),
            max_slots: structural1 as u8,
            max_ports: (structural1 >> 24) as u8,
            // The count is split: its upper five bits are the lower ones of
            // the two fields.
            scratchpad_buffers: (((structural2 >> 21) & 0x1F) << 5 | (structural2 >> 27)) as usize,
            wide_addresses: capability1 & 1 != 0,
            context_bytes: if capability1 & (1 << 2) != 0 { 64 } else { 32 },
            counts_bursts: capability2 & (1 << 4) != 0,
            extended_offset: (capability1 >> 16) as usize * 4,
            doorbell_offset: (doorbell & !0x3) as usize,
            runtime_offset: (runtime & !0x1F) as usize,
        }
    }
}

/// Identifiers of extended capabilities (section 7).
pub mod extended {
    /// The handoff of the controller between firmware and operating system.
    pub const LEGACY_SUPPORT: u8 = 1;
    /// Which ports speak which version of USB.
    pub const SUPPORTED_PROTOCOL: u8 = 2;
}

/// Reads the first word of an extended capability: its identifier, and the
/// distance in bytes to the next capability (zero for the last one).
pub fn extended_capability(header: u32) -> (u8, usize) {
    (header as u8, ((header >> 8) & 0xFF) as usize * 4)
}

/// Legacy support capability: the firmware owns the controller.
pub const LEGACY_FIRMWARE_OWNED: u32 = 1 << 16;
/// Legacy support capability: the operating system owns, or asks for, the
/// controller.
pub const LEGACY_OS_OWNED: u32 = 1 << 24;

/// The value to write to the control and status word of the legacy support
/// capability to make the firmware stop taking system management
/// interrupts from the controller: its enable bits cleared, its status bits
/// acknowledged, the reserved bits as they were (section 7.1.2).
pub fn legacy_control_quiet(value: u32) -> u32 {
    const RESERVED: u32 = 0x7 << 1 | 0xFF << 5 | 0x7 << 17;
    const STATUS: u32 = 0x7 << 29;
    (value & RESERVED) | STATUS
}

/// A supported protocol capability: a range of ports and the USB version
/// they speak (section 7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Protocol {
    pub major: u8,
    pub minor: u8,
    /// Number of the first port of the range; ports count from 1.
    pub first_port: u8,
    pub port_count: u8,
    /// The slot type to ask for when a device on one of these ports gets
    /// its slot.
    pub slot_type: u8,
}

impl Protocol {
    /// Reads the four words of the capability. `None` if it does not name
    /// the protocol "USB".
    pub fn parse(words: &[u32; 4]) -> Option<Self> {
        if words[1] != u32::from_le_bytes(*b"USB ") {
            return None;
        }
        Some(Self {
            major: (words[0] >> 24) as u8,
            minor: (words[0] >> 16) as u8,
            first_port: words[2] as u8,
            port_count: (words[2] >> 8) as u8,
            slot_type: (words[3] & 0x1F) as u8,
        })
    }

    /// Whether `port` is one of the ports of the range.
    pub fn contains(&self, port: u8) -> bool {
        port >= self.first_port && (port - self.first_port) < self.port_count
    }
}

/// The status and control register of a port (section 5.4.8).
///
/// Writing it needs care: some of its bits are cleared by writing a one,
/// among them the one that says the port is enabled. [`Self::write_value`]
/// gives a value that changes nothing but what the caller asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortStatus(pub u32);

impl PortStatus {
    /// A device is connected.
    pub const CONNECTED: u32 = 1 << 0;
    /// The port is enabled: its device can be talked to.
    pub const ENABLED: u32 = 1 << 1;
    /// The port is being reset; written as 1 to start a reset.
    pub const RESET: u32 = 1 << 4;
    /// The port has power.
    pub const POWER: u32 = 1 << 9;
    pub const CONNECT_CHANGE: u32 = 1 << 17;
    pub const RESET_CHANGE: u32 = 1 << 21;
    /// All bits that record a change and are cleared by writing a one.
    pub const CHANGES: u32 = 0x7F << 17;
    /// Written as 1 to start a warm reset of a USB 3 port.
    pub const WARM_RESET: u32 = 1 << 31;

    /// The bits that keep their value when they are written back: power,
    /// the indicator lights and the wake conditions.
    const KEPT: u32 = Self::POWER | 0x3 << 14 | 0x7 << 25;

    pub fn connected(self) -> bool {
        self.0 & Self::CONNECTED != 0
    }

    pub fn enabled(self) -> bool {
        self.0 & Self::ENABLED != 0
    }

    pub fn resetting(self) -> bool {
        self.0 & Self::RESET != 0
    }

    pub fn powered(self) -> bool {
        self.0 & Self::POWER != 0
    }

    /// The state of the link to the device (0 is "on").
    pub fn link_state(self) -> u8 {
        ((self.0 >> 5) & 0xF) as u8
    }

    /// The speed of the device as the register numbers it.
    pub fn speed_id(self) -> u8 {
        ((self.0 >> 10) & 0xF) as u8
    }

    /// The speed of the device, if the port says one of the speeds every
    /// controller numbers the same way.
    pub fn speed(self) -> Option<Speed> {
        match self.speed_id() {
            1 => Some(Speed::Full),
            2 => Some(Speed::Low),
            3 => Some(Speed::High),
            // SuperSpeed and the faster variants that came after it.
            4..=7 => Some(Speed::Super),
            _ => None,
        }
    }

    /// The change bits that are set.
    pub fn changes(self) -> u32 {
        self.0 & Self::CHANGES
    }

    /// The value to write to the register to set `bits` (a reset request,
    /// power, or change bits to acknowledge) and leave everything else as
    /// it is.
    pub fn write_value(self, bits: u32) -> u32 {
        (self.0 & Self::KEPT) | bits
    }
}

/// The number of a speed for the slot context of a device that is not on a port
/// of the controller, whose register would say it.
pub fn speed_id(speed: Speed) -> u8 {
    match speed {
        Speed::Full => 1,
        Speed::Low => 2,
        Speed::High => 3,
        Speed::Super => 4,
    }
}

/// Link state of a USB 3 port: the link is dead until a warm reset.
pub const LINK_INACTIVE: u8 = 6;
/// Link state of a USB 3 port: the port sends a test pattern, which some
/// devices cause by mistake; a warm reset ends it.
pub const LINK_COMPLIANCE: u8 = 10;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_registers() {
        // A controller with 64 slots, 8 ports, 64-byte contexts, 64-bit
        // addresses, 37 scratchpad pages and extended capabilities at 0x20.
        let structural2 = (37 >> 5) << 21 | (37 & 0x1F) << 27 | 0x4 << 4;
        let words = [0x0100_0040, 8 << 24 | 1 << 8 | 64, structural2, 0, 0x0008_0005, 0x2000, 0x1000, 1 << 4];
        let capabilities = Capabilities::parse(&words);
        assert_eq!(capabilities.operational_offset, 0x40);
        assert_eq!(capabilities.version.0, 0x0100);
        assert_eq!((capabilities.max_slots, capabilities.max_ports), (64, 8));
        assert_eq!(capabilities.scratchpad_buffers, 37);
        assert!(capabilities.wide_addresses);
        assert_eq!(capabilities.context_bytes, 64);
        assert!(capabilities.counts_bursts);
        assert!(!capabilities.version.is_before_1_0());
        assert_eq!(capabilities.extended_offset, 0x20);
        assert_eq!((capabilities.doorbell_offset, capabilities.runtime_offset), (0x2000, 0x1000));

        let plain = Capabilities::parse(&[0x0110_0020, 4 << 24 | 16, 0, 0, 0, 0x803, 0x61F, !(1 << 4)]);
        assert_eq!(plain.context_bytes, 32);
        assert!(!plain.wide_addresses && !plain.counts_bursts);
        assert_eq!(plain.scratchpad_buffers, 0);
        assert_eq!(plain.extended_offset, 0);
        assert_eq!((plain.doorbell_offset, plain.runtime_offset), (0x800, 0x600));
    }

    #[test]
    fn versions() {
        assert_eq!(format!("{}", BcdVersion(0x0100)), "1.0");
        assert_eq!(format!("{}", BcdVersion(0x0110)), "1.1");
        assert_eq!(format!("{}", BcdVersion(0x0096)), "0.9.6");
        assert!(BcdVersion(0x0096).is_before_1_0() && !BcdVersion(0x0110).is_before_1_0());
    }

    #[test]
    fn extended_capabilities() {
        assert_eq!(extended_capability(0x0200_0402), (extended::SUPPORTED_PROTOCOL, 16));
        assert_eq!(extended_capability(0x0100_0001), (extended::LEGACY_SUPPORT, 0));

        let usb3 = Protocol::parse(&[0x0300_0002, 0x2042_5355, 4 << 8 | 5, 0]).unwrap();
        assert_eq!((usb3.major, usb3.minor), (3, 0));
        assert_eq!((usb3.first_port, usb3.port_count, usb3.slot_type), (5, 4, 0));
        assert!(!usb3.contains(4));
        assert!(usb3.contains(5));
        assert!(usb3.contains(8));
        assert!(!usb3.contains(9));
        assert_eq!(Protocol::parse(&[0x0200_0002, 0x2042_5355, 0x0000_0000, 0]).map(|p| p.contains(0)), Some(false));
        assert_eq!(Protocol::parse(&[0x0300_0002, 0x1234_5678, 4 << 8 | 5, 0]), None);

        // The enable bits (0, 4, 13 to 15) go, the status bits (29 to 31)
        // are acknowledged, the rest stays.
        assert_eq!(legacy_control_quiet(0x0000_E011), 0xE000_0000);
        assert_eq!(legacy_control_quiet(0x000E_1FEE), 0xE00E_1FEE);
    }

    #[test]
    fn port_status() {
        // Connected, enabled, powered, high speed, with a connect change.
        let status = PortStatus(1 | 1 << 1 | 1 << 9 | 3 << 10 | 1 << 17);
        assert!(status.connected() && status.enabled() && status.powered() && !status.resetting());
        assert_eq!(status.speed(), Some(Speed::High));
        assert_eq!(status.changes(), PortStatus::CONNECT_CHANGE);
        // Acknowledging the change must not write the "enabled" bit, which
        // would switch the port off, nor the change bits that are not meant.
        assert_eq!(status.write_value(PortStatus::CONNECT_CHANGE), 1 << 9 | 1 << 17);
        assert_eq!(status.write_value(PortStatus::RESET), 1 << 9 | 1 << 4);
        let unpowered = PortStatus(0);
        assert_eq!(unpowered.write_value(PortStatus::POWER), 1 << 9);
        // Indicator and wake bits are kept.
        let status = PortStatus(1 << 9 | 1 << 14 | 1 << 26 | 1 << 21 | 1 << 22);
        assert_eq!(status.write_value(0), 1 << 9 | 1 << 14 | 1 << 26);
        assert_eq!(status.changes(), 1 << 21 | 1 << 22);

        assert_eq!(PortStatus(1 << 10).speed(), Some(Speed::Full));
        assert_eq!(PortStatus(2 << 10).speed(), Some(Speed::Low));
        assert_eq!(PortStatus(4 << 10).speed(), Some(Speed::Super));
        assert_eq!(PortStatus(5 << 10).speed(), Some(Speed::Super));
        assert_eq!(PortStatus(0).speed(), None);
        for speed in [Speed::Low, Speed::Full, Speed::High, Speed::Super] {
            assert_eq!(PortStatus((speed_id(speed) as u32) << 10).speed(), Some(speed));
        }
        assert_eq!(PortStatus(6 << 5).link_state(), LINK_INACTIVE);
    }
}
