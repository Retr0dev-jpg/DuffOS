//! Intel's adapters with several queues, which other systems call "igb" and
//! "igc": which devices belong to them, their registers, and the descriptors
//! the adapter and its driver hand frames over with.
//!
//! The 82576, 82580 and I350 are on cards and boards for servers, the I210,
//! I211, I225 and I226 on the boards of many PCs. They come from the e1000
//! family ([`crate::e1000`]), and most registers DuffOS needs are where they
//! are there, with the same bits. Three things are other: each queue has
//! registers for its rings, and DuffOS uses the first queue; the descriptors
//! have a new form ([`Advanced`]); and the chip that drives the cable (the
//! "PHY") is a part of the adapter, and may be asleep when the driver comes.
//!
//! **QEMU's `igb` is an 82576, and that is the only one that was ever run.**
//! No emulator has the others. What is said about them here is from what
//! other systems do with them (Linux, iPXE), and was never run on one.

pub mod clock;

use crate::adapter::{self, Change, DESCRIPTOR_BYTES, Descriptor, Descriptors, Received};
use crate::e1000::{self, VENDOR_INTEL};

/// Models that are driven alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The 82576: one or two adapters in a chip, or four on a card.
    G82576,
    /// The 82580 and the I350: up to four adapters in a chip.
    G82580,
    /// The I210.
    I210,
    /// The I211: an I210 with less in it, and with no memory of its own for
    /// its settings.
    I211,
    /// The I225 and the I226, which also reach 2500 megabits a second.
    I225,
}

/// One kind of adapter the driver knows.
pub type Model = adapter::Model<Family>;

/// A model that is written from documents.
const fn untried(device_id: u16, name: &'static str, family: Family) -> Model {
    Model::untried(device_id, name, family)
}

/// The adapters the driver knows. Those with a socket for glass fibre or for
/// a module, and those that end on the board of a server, are not among them:
/// their link is another.
pub const MODELS: &[Model] = &[
    Model::tried(0x10C9, "Intel 82576 Gigabit Ethernet", Family::G82576),
    untried(0x10E8, "Intel 82576 Gigabit Ethernet", Family::G82576),
    untried(0x1526, "Intel 82576 Gigabit Ethernet", Family::G82576),
    untried(0x150A, "Intel 82576NS Gigabit Ethernet", Family::G82576),
    untried(0x150E, "Intel 82580 Gigabit Ethernet", Family::G82580),
    untried(0x1516, "Intel 82580 Gigabit Ethernet", Family::G82580),
    untried(0x1521, "Intel I350 Gigabit Ethernet", Family::G82580),
    untried(0x1533, "Intel I210 Gigabit Ethernet", Family::I210),
    untried(0x157B, "Intel I210 Gigabit Ethernet", Family::I210),
    untried(0x1539, "Intel I211 Gigabit Ethernet", Family::I211),
    untried(0x15F2, "Intel I225-LM 2.5 Gigabit Ethernet", Family::I225),
    untried(0x15F3, "Intel I225-V 2.5 Gigabit Ethernet", Family::I225),
    untried(0x15F8, "Intel I225-I 2.5 Gigabit Ethernet", Family::I225),
    untried(0x0D9F, "Intel I225-IT 2.5 Gigabit Ethernet", Family::I225),
    untried(0x3100, "Intel I225-K 2.5 Gigabit Ethernet", Family::I225),
    untried(0x3101, "Intel I225-K 2.5 Gigabit Ethernet", Family::I225),
    untried(0x5502, "Intel I225-LMvP 2.5 Gigabit Ethernet", Family::I225),
    untried(0x125B, "Intel I226-LM 2.5 Gigabit Ethernet", Family::I225),
    untried(0x125C, "Intel I226-V 2.5 Gigabit Ethernet", Family::I225),
    untried(0x125D, "Intel I226-IT 2.5 Gigabit Ethernet", Family::I225),
    untried(0x3102, "Intel I226-K 2.5 Gigabit Ethernet", Family::I225),
    untried(0x5503, "Intel I226-LMvP 2.5 Gigabit Ethernet", Family::I225),
];

/// The model with these numbers, if the driver knows it.
pub fn model(vendor_id: u16, device_id: u16) -> Option<&'static Model> {
    if vendor_id != VENDOR_INTEL {
        return None;
    }
    Model::find(MODELS, device_id)
}

/// The registers, by their place in the block that BAR 0 names.
pub mod reg {
    pub use crate::e1000::reg::{CTRL, MPC, MTA, RAH0, RAL0, RCTL, RFCTL, STATUS, TCTL};
    pub(super) use crate::e1000::reg::{ICR, ICS, IMC, IMS};

    /// The memory for the settings of the adapter.
    pub const EECD: usize = 0x0010;
    /// More of the device control.
    pub const CTRL_EXT: usize = 0x0018;
    /// Reads and writes a register of the chip that drives the cable.
    pub const MDIC: usize = 0x0020;
    /// Which chip that is, in the I210 and I211.
    pub const MDICNFG: usize = 0x0E04;
    /// What that chip does to save power, from the 82580 on. In the I225 it
    /// also says when the chip is ready after a reset.
    pub const PHPM: usize = 0x0E14;
    /// Says when the firmware has set up the chip that drives the cable.
    pub const EEMNGCTL: usize = 0x1010;
    /// The same in the I210 and the I211.
    pub const EEMNGCTL_I210: usize = 0x1_2030;
    /// Which of the queues' causes may interrupt: a one written here masks
    /// that cause.
    pub const EIMC: usize = 0x1528;
    /// The time between two interrupts of the first queue, which is that
    /// between any two where the adapter has one message only.
    pub const EITR: usize = 0x1680;
    /// How the adapter's memory for frames is divided: for those that come
    /// in, and for those that go out.
    pub const RXPBS: usize = 0x2404;
    pub const TXPBS: usize = 0x3404;
    /// Which queue a frame that comes in goes to; zero: all to the first.
    pub const MRQC: usize = 0x5818;
    /// What the firmware does to manage the computer over the network.
    pub const MANC: usize = 0x5820;
    /// What wakes the computer.
    pub const WUC: usize = 0x5800;
    /// The lock between the driver and the firmware, and the list of what
    /// each of the two is using, which may be changed under that lock.
    pub const SWSM: usize = 0x5B50;
    pub const SW_FW_SYNC: usize = 0x5B5C;
    /// The receive ring of the first queue: its address (low and high half),
    /// its length in bytes, the form of its descriptors, and the two places
    /// in it: `RDH` is where the adapter writes next, `RDT` is the first
    /// descriptor it may not use. `RXDCTL` says whether it is in use.
    pub const RDBAL: usize = 0xC000;
    pub const RDBAH: usize = 0xC004;
    pub const RDLEN: usize = 0xC008;
    pub const SRRCTL: usize = 0xC00C;
    pub const RDH: usize = 0xC010;
    pub const RDT: usize = 0xC018;
    pub const RXDCTL: usize = 0xC028;
    /// The transmit ring of the first queue, likewise: `TDH` is what the
    /// adapter sends next, `TDT` the first descriptor that is not ready.
    pub const TDBAL: usize = 0xE000;
    pub const TDBAH: usize = 0xE004;
    pub const TDLEN: usize = 0xE008;
    pub const TDH: usize = 0xE010;
    pub const TDT: usize = 0xE018;
    pub const TXDCTL: usize = 0xE028;
    /// I210 and I211: gives the adapter another word for one of its settings;
    /// and the memory in which it has them if it has no other.
    pub const EEARBC: usize = 0x1_2024;
    pub const INVM: usize = 0x1_2120;
    /// The registers end before this.
    pub const END: usize = 0x1_3000;

    /// What the log says of an adapter that could not be started: the
    /// registers that show how far it came, with their names.
    pub const TOLD: [(&str, usize); 8] = [
        ("CTRL", CTRL),
        ("STATUS", STATUS),
        ("RCTL", RCTL),
        ("TCTL", TCTL),
        ("RAL0", RAL0),
        ("RAH0", RAH0),
        ("RXDCTL", RXDCTL),
        ("TXDCTL", TXDCTL),
    ];
}

/// Bits of `CTRL`.
pub mod ctrl {
    pub use crate::e1000::ctrl::{PHY_RST, RST};
    use crate::e1000::ctrl::{FRCDPX, FRCSPD, LRST, SLU, VME};

    /// Ask the memory for nothing new.
    pub const NO_REQUESTS: u32 = 1 << 2;

    /// What is written for a link that is up at the speed the other end
    /// offers, by what the reset has left.
    pub const fn on(left: u32) -> u32 {
        (left | SLU) & !(NO_REQUESTS | LRST | FRCSPD | FRCDPX | VME | PHY_RST)
    }
}

/// Bits of `STATUS`.
pub mod status {
    pub use crate::e1000::status::LINK_UP;

    /// Which of the adapters in the chip this is, from zero.
    const PORT_SHIFT: u32 = 2;
    const PORT_MASK: u32 = 3;
    /// The adapter may ask the memory for something, or waits for an answer.
    pub const REQUESTS: u32 = 1 << 19;
    /// I225, I226, together with the bits for 1000 megabits a second: it is
    /// 2500 that are meant.
    pub const SPEED_2500: u32 = 1 << 22;

    pub const fn port(status_register: u32) -> u32 {
        status_register >> PORT_SHIFT & PORT_MASK
    }
}

/// The bit of `MANC` that keeps a driver from resetting the chip that drives
/// the cable: somebody is managing the computer over it.
pub const KEEP_PHY: u32 = 1 << 18;

/// What `SRRCTL` is set to: descriptors of the new form with one buffer for
/// the whole frame (bits 25 to 27), buffers of two times 1024 bytes (bits 0
/// to 6). The part for a header of its own, which this form does not use, is
/// given the size that other systems give it (bits 8 to 13, times 64 bytes).
///
/// The bit that has frames thrown away as soon as the ring is full is left
/// out: the adapter keeps them in its own memory as long as there is room.
pub const RECEIVE_FORM: u32 = 1 << 25 | 4 << 8 | 2;

/// The bit of `RXDCTL` and of `TXDCTL` that says the ring is in use. The
/// 82576 has it set after a reset, although its rings have no address yet.
pub const RING_ON: u32 = 1 << 25;

/// What `EITR` is set to: 49 microseconds between two interrupts, in steps of
/// a quarter of one from bit 2 on. The highest bit has the time that is running
/// left alone by the write.
pub const INTERRUPT_GAP: u32 = 49 << 2 | 1 << 31;

/// As in the 82571 to 82574: an adapter that reads the headers of IPv6 in
/// what it receives can be stopped by a malformed one. The system reads them
/// itself.
const LEAVE_IPV6_ALONE: Change = Change::set(reg::RFCTL, 1 << 16);
/// Every frame goes to the first queue.
const ONE_QUEUE: Change = Change::field(reg::MRQC, u32::MAX, 0);
/// Whoever had the adapter before may have told the chip that drives the
/// cable to hang up.
const STAY_ON_THE_LINE: Change = Change::field(reg::PHPM, 1 << 5, 0);
/// The adapter's memory divided as it is when the computer is switched on. A
/// reset does not bring that back, and an adapter with another division
/// sends and receives nothing.
const DIVISION_OF_THE_FACTORY: [Change; 2] = [
    Change::field(reg::RXPBS, u32::MAX, 0x0000_00A2),
    Change::field(reg::TXPBS, u32::MAX, 0x0400_0014),
];

/// The registers for the causes of an interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Causes {
    /// What has happened; reading clears it.
    pub read: usize,
    /// Interrupts for the causes that are written here, as if they had come up.
    pub ask: usize,
    /// Which causes may interrupt: a one written here lets that cause through.
    pub let_through: usize,
    /// The same: a one written here masks that cause.
    pub mask: usize,
}

impl Family {
    /// Where the causes of an interrupt are. The I225 has them where the
    /// others have only a second way to them.
    pub const fn causes(self) -> Causes {
        match self {
            Family::I225 => Causes {
                read: 0x1500,
                ask: 0x1504,
                let_through: 0x1508,
                mask: 0x150C,
            },
            _ => Causes {
                read: reg::ICR,
                ask: reg::ICS,
                let_through: reg::IMS,
                mask: reg::IMC,
            },
        }
    }

    /// What has to be changed right before a reset, which puts it to use.
    pub const fn before_reset(self) -> &'static [Change] {
        match self {
            Family::I210 | Family::I225 => &DIVISION_OF_THE_FACTORY,
            _ => &[],
        }
    }

    /// What has to be other than the reset leaves it.
    pub const fn after_reset(self) -> &'static [Change] {
        match self {
            Family::G82576 => &[LEAVE_IPV6_ALONE, ONE_QUEUE],
            _ => &[LEAVE_IPV6_ALONE, ONE_QUEUE, STAY_ON_THE_LINE],
        }
    }

    /// Whether the clock of the chip that drives the cable may be wrong
    /// ([`clock`]).
    pub const fn clock_can_be_wrong(self) -> bool {
        matches!(self, Family::I210 | Family::I211)
    }

    /// The number of the chip that drives the cable, on the wires between it
    /// and the adapter.
    const fn phy(self) -> u32 {
        match self {
            Family::I225 => 0,
            _ => 1,
        }
    }

    /// The register and the bit of it which say that this chip is ready after
    /// a reset of it, for the adapter with this number in the whole chip.
    pub const fn phy_ready(self, port: u32) -> (usize, u32) {
        match self {
            Family::G82576 | Family::G82580 => (reg::EEMNGCTL, 1 << (18 + port)),
            Family::I210 | Family::I211 => (reg::EEMNGCTL_I210, 1 << 18),
            Family::I225 => (reg::PHPM, 1 << 8),
        }
    }

    /// The link as `STATUS` tells it: up or not, megabits a second, full
    /// duplex or not.
    pub fn link(self, status_register: u32) -> (bool, u32, bool) {
        match e1000::link(status_register) {
            (up, 1000, full_duplex) if self == Family::I225 && status_register & status::SPEED_2500 != 0 => {
                (up, 2500, full_duplex)
            }
            link => link,
        }
    }

    /// What is written to `MDIC` to read a register of the chip that drives
    /// the cable.
    pub const fn phy_read(self, register: u32) -> u32 {
        const READ: u32 = 2 << 26;
        READ | self.phy() << 21 | register << 16
    }

    /// What is written to `MDIC` to write one.
    pub const fn phy_write(self, register: u32, value: u16) -> u32 {
        const WRITE: u32 = 1 << 26;
        WRITE | self.phy() << 21 | register << 16 | value as u32
    }
}

/// What `MDIC` says after an access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhyAnswer {
    /// The access is under way.
    Pending,
    /// It is done: this is what the register holds.
    Done(u16),
    /// The chip does not answer.
    Nobody,
}

impl PhyAnswer {
    pub const fn of(mdic: u32) -> Self {
        const READY: u32 = 1 << 28;
        const ERROR: u32 = 1 << 30;
        if mdic & READY == 0 {
            Self::Pending
        } else if mdic & ERROR == 0 {
            Self::Done(mdic as u16)
        } else {
            Self::Nobody
        }
    }
}

/// The register of the chip that drives the cable with which it is
/// controlled. It is the same in all such chips there are.
pub const PHY_CONTROL: u32 = 0;

/// What is written there so that the chip is awake and comes to terms with
/// the other end anew, by what stands there.
pub const fn phy_awake(control: u16) -> u16 {
    const NEGOTIATE_NOW: u16 = 1 << 9;
    const ASLEEP: u16 = 1 << 11;
    const NEGOTIATE: u16 = 1 << 12;
    control & !ASLEEP | NEGOTIATE | NEGOTIATE_NOW
}

/// The bits of `SWSM`: the lock between several drivers, which is taken by
/// whoever reads the register while it is free, and the one between the
/// driver and the firmware.
pub mod swsm {
    pub const DRIVERS: u32 = 1 << 0;
    pub const FIRMWARE: u32 = 1 << 1;
}

/// The bit of `SW_FW_SYNC` that says the driver of the adapter with this
/// number is using the chip that drives its cable. The firmware has the same
/// bit 16 places higher.
pub const fn phy_in_use(port: u32) -> u32 {
    match port {
        0 => 1 << 1,
        1 => 1 << 2,
        2 => 1 << 5,
        _ => 1 << 6,
    }
}

/// How much higher the bits of the firmware are in `SW_FW_SYNC`.
pub const FIRMWARE_SHIFT: u32 = 16;

/// The form of descriptors that came with these adapters. Intel calls it
/// "advanced"; the receive one in the variety with one buffer.
pub struct Advanced;

/// Receive, bits of the word at byte 8 of what the adapter writes: it has put
/// a frame into the buffer, the frame ends in this buffer, and it is damaged.
const RX_STATUS_OFFSET: usize = 8;
const RX_DONE: u32 = 1 << 0;
const RX_END_OF_PACKET: u32 = 1 << 1;
const RX_DAMAGED: u32 = 1 << 31;
/// Transmit, what the driver writes at byte 8 beside the length of the
/// buffer: this is data in the new form, the frame ends here, add the
/// checksum of the frame, and say when it is sent.
const TX_DATA: u32 = 3 << 20;
const TX_END_OF_PACKET: u32 = 1 << 24;
const TX_INSERT_CHECKSUM: u32 = 1 << 25;
const TX_REPORT_STATUS: u32 = 1 << 27;
const TX_ADVANCED: u32 = 1 << 29;
/// The word at byte 12: the length of the whole frame from this bit on, when
/// the driver writes it; that the frame is sent, when the adapter does.
const TX_STATUS_OFFSET: usize = 12;
const TX_LENGTH_SHIFT: u32 = 14;
const TX_DONE: u32 = 1 << 0;

fn word(descriptor: &Descriptor, offset: usize) -> u32 {
    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(&descriptor[offset..offset + 4]);
    u32::from_le_bytes(bytes)
}

impl Descriptors for Advanced {
    const MARK_OFFSET: usize = RX_STATUS_OFFSET;
    const MARK: u8 = RX_DONE as u8;

    fn empty(buffer: u64) -> Descriptor {
        // The second half would be the buffer for the header. What the
        // adapter writes there later begins with the mark, so it is zero.
        let mut descriptor = [0u8; DESCRIPTOR_BYTES];
        descriptor[..8].copy_from_slice(&buffer.to_le_bytes());
        descriptor
    }

    fn received(descriptor: &Descriptor) -> Option<Received> {
        let status = word(descriptor, RX_STATUS_OFFSET);
        if status & RX_DONE == 0 {
            return None;
        }
        Some(Received {
            length: u16::from_le_bytes([descriptor[12], descriptor[13]]) as usize,
            whole: status & RX_END_OF_PACKET != 0,
            damaged: status & RX_DAMAGED != 0,
        })
    }

    fn frame(buffer: u64, length: usize) -> Descriptor {
        const COMMAND: u32 = TX_DATA | TX_END_OF_PACKET | TX_INSERT_CHECKSUM | TX_REPORT_STATUS | TX_ADVANCED;
        let mut descriptor = [0u8; DESCRIPTOR_BYTES];
        descriptor[..8].copy_from_slice(&buffer.to_le_bytes());
        descriptor[8..12].copy_from_slice(&(COMMAND | length as u32).to_le_bytes());
        descriptor[12..].copy_from_slice(&((length as u32) << TX_LENGTH_SHIFT).to_le_bytes());
        descriptor
    }

    fn idle() -> Descriptor {
        let mut descriptor = [0u8; DESCRIPTOR_BYTES];
        descriptor[TX_STATUS_OFFSET..].copy_from_slice(&TX_DONE.to_le_bytes());
        descriptor
    }

    fn is_sent(descriptor: &Descriptor) -> bool {
        word(descriptor, TX_STATUS_OFFSET) & TX_DONE != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAMILIES: [Family; 5] = [Family::G82576, Family::G82580, Family::I210, Family::I211, Family::I225];

    #[test]
    fn no_model_is_in_a_table_twice() {
        for (index, model) in MODELS.iter().enumerate() {
            assert!(MODELS[..index].iter().all(|other| other.device_id != model.device_id), "{:04x}", model.device_id);
            assert_eq!(e1000::model(VENDOR_INTEL, model.device_id), None, "{:04x}", model.device_id);
            // Programs are told the name in a field of 48 bytes.
            assert!(model.name.starts_with("Intel ") && model.name.len() <= 48, "{}", model.name);
        }
    }

    #[test]
    fn only_what_was_run_counts_as_tried() {
        let tried: Vec<u16> = MODELS.iter().filter(|model| model.tried).map(|model| model.device_id).collect();
        assert_eq!(tried, [0x10C9]);
    }

    #[test]
    fn the_models_are_known_by_their_numbers() {
        for (device_id, name, family) in [
            (0x10C9, "Intel 82576 Gigabit Ethernet", Family::G82576),
            (0x1521, "Intel I350 Gigabit Ethernet", Family::G82580),
            (0x1533, "Intel I210 Gigabit Ethernet", Family::I210),
            (0x1539, "Intel I211 Gigabit Ethernet", Family::I211),
            (0x15F3, "Intel I225-V 2.5 Gigabit Ethernet", Family::I225),
            (0x125C, "Intel I226-V 2.5 Gigabit Ethernet", Family::I225),
        ] {
            let model = model(VENDOR_INTEL, device_id).unwrap();
            assert_eq!((model.name, model.family), (name, family));
        }
        // An 82576 with a socket for glass fibre, an adapter that an 82576
        // makes for a virtual machine, an 82574L, and another vendor's.
        assert_eq!(model(VENDOR_INTEL, 0x10E6), None);
        assert_eq!(model(VENDOR_INTEL, 0x10CA), None);
        assert_eq!(model(VENDOR_INTEL, 0x10D3), None);
        assert_eq!(model(0x10EC, 0x10C9), None);
    }

    #[test]
    fn what_the_families_have_that_is_their_own() {
        for family in FAMILIES {
            for change in family.before_reset().iter().chain(family.after_reset()) {
                assert!(change.register.is_multiple_of(4) && change.register < reg::END);
            }
            for port in 0..4 {
                assert!(family.phy_ready(port).0 < reg::END);
            }
        }
        // The division of the memory is given back to those that keep a
        // wrong one, whatever stands there.
        let divided = FAMILIES.map(|family| family.before_reset().len());
        assert_eq!(divided, [0, 0, 2, 0, 2]);
        assert_eq!(DIVISION_OF_THE_FACTORY.map(|change| change.of(0x1234_5678)), [0x0000_00A2, 0x0400_0014]);
        // All that have the bit are told not to hang up: the 82576 has none.
        let told = FAMILIES.map(|family| family.after_reset().contains(&STAY_ON_THE_LINE));
        assert_eq!(told, [false, true, true, true, true]);
        assert_eq!(STAY_ON_THE_LINE.of(0x0000_0125), 0x0000_0105);
        assert_eq!(FAMILIES.map(Family::clock_can_be_wrong), [false, false, true, true, false]);
        assert_eq!(LEAVE_IPV6_ALONE.of(0x0000_00C0), 0x0001_00C0);
    }

    #[test]
    fn the_registers_for_the_causes_of_an_interrupt() {
        let places = |family: Family| {
            let Causes { read, ask, let_through, mask } = family.causes();
            [read, ask, let_through, mask]
        };
        for family in FAMILIES {
            let expected = match family {
                Family::I225 => [0x1500, 0x1504, 0x1508, 0x150C],
                _ => [0x00C0, 0x00C8, 0x00D0, 0x00D8],
            };
            assert_eq!(places(family), expected);
        }
        // What other systems write for 20000 interrupts a second.
        assert_eq!(INTERRUPT_GAP, 196 | 0x8000_0000);
    }

    #[test]
    fn the_control_register() {
        // What QEMU's 82576 has after its reset.
        assert_eq!(ctrl::on(0x0010_0209), 0x0010_0241);
        // The requests to the memory were stopped for the reset, a speed was
        // forced, and the chip for the cable was in its reset.
        assert_eq!(ctrl::on(ctrl::NO_REQUESTS | 1 << 11 | 1 << 12 | 1 << 30 | ctrl::PHY_RST), 1 << 6);
    }

    #[test]
    fn the_link_and_the_port_as_the_status_register_tells_them() {
        assert_eq!(Family::G82576.link(0x0008_0083), (true, 1000, true));
        assert_eq!(Family::I210.link(0x0008_0043), (true, 100, true));
        assert_eq!(Family::I225.link(0x0008_0002), (true, 10, false));
        assert_eq!(Family::I225.link(0x0008_0083), (true, 1000, true));
        assert_eq!(Family::I225.link(0x0048_0083), (true, 2500, true));
        assert_eq!(Family::I225.link(0x0048_0081), (false, 2500, true));
        // In the others the bit says something else.
        assert_eq!(Family::G82580.link(0x0048_0083), (true, 1000, true));
        assert_eq!([0x83, 0x87, 0x8B, 0x8F].map(status::port), [0, 1, 2, 3]);
    }

    #[test]
    fn the_chip_that_drives_the_cable() {
        assert_eq!(Family::G82576.phy_read(PHY_CONTROL), 0x0820_0000);
        assert_eq!(Family::G82576.phy_write(PHY_CONTROL, 0x1340), 0x0420_1340);
        assert_eq!(Family::I225.phy_read(1), 0x0801_0000);
        assert_eq!(PhyAnswer::of(0x0820_0000), PhyAnswer::Pending);
        assert_eq!(PhyAnswer::of(0x1820_1140), PhyAnswer::Done(0x1140));
        assert_eq!(PhyAnswer::of(0x5820_FFFF), PhyAnswer::Nobody);
        // Asleep, and with the speed of 1000 it was left at.
        assert_eq!(phy_awake(0x0940), 0x1340);
        assert_eq!(Family::G82580.phy_ready(2), (0x1010, 0x0010_0000));
        assert_eq!(Family::I211.phy_ready(0), (0x1_2030, 0x0004_0000));
        // Each adapter in a chip has a bit of its own, and none of them is
        // one of the firmware's.
        let bits = [0, 1, 2, 3].map(phy_in_use);
        assert_eq!(bits, [0x02, 0x04, 0x20, 0x40]);
        assert!(bits.iter().all(|bit| bit << FIRMWARE_SHIFT > 0xFFFF));
    }

    #[test]
    fn receive_descriptors() {
        let mut descriptor = Advanced::empty(0x0000_0001_2345_6000);
        assert_eq!(descriptor[..8], [0x00, 0x60, 0x45, 0x23, 0x01, 0, 0, 0]);
        assert_eq!(Advanced::received(&descriptor), None);
        // The adapter writes over all of it: what kind of frame it is, that
        // it is there, whole and with good check sums, and its length.
        descriptor[..8].copy_from_slice(&[0x11, 0, 0, 0, 0, 0, 0, 0]);
        descriptor[8..12].copy_from_slice(&0x0000_0063u32.to_le_bytes());
        descriptor[12..14].copy_from_slice(&342u16.to_le_bytes());
        let received = |length, whole, damaged| Some(Received { length, whole, damaged });
        assert_eq!(Advanced::received(&descriptor), received(342, true, false));
        // A check sum of TCP that is wrong is the stack's affair.
        descriptor[8..12].copy_from_slice(&0x2000_0063u32.to_le_bytes());
        assert_eq!(Advanced::received(&descriptor), received(342, true, false));
        descriptor[8..12].copy_from_slice(&0x8000_0001u32.to_le_bytes());
        assert_eq!(Advanced::received(&descriptor), received(342, false, true));
        // The timer sees the same bit.
        assert_eq!(descriptor[Advanced::MARK_OFFSET] & Advanced::MARK, Advanced::MARK);
    }

    #[test]
    fn transmit_descriptors() {
        let descriptor = Advanced::frame(0x7654_3000, 60);
        assert_eq!(descriptor[..8], [0x00, 0x30, 0x54, 0x76, 0, 0, 0, 0]);
        assert_eq!(word(&descriptor, 8), 0x2B30_003C);
        assert_eq!(word(&descriptor, 12), 60 << 14);
        // The longest frame does not reach the bits beside its length.
        let longest = Advanced::frame(0x7654_3000, adapter::MAX_FRAME);
        assert_eq!(word(&longest, 8), 0x2B30_05EA);
        for descriptor in [descriptor, longest] {
            assert!(!Advanced::is_sent(&descriptor));
        }
        assert!(Advanced::is_sent(&Advanced::idle()));
    }

    #[test]
    fn the_buffers_are_as_large_as_the_driver_makes_them() {
        assert_eq!(RECEIVE_FORM, 0x0200_0402);
        assert_eq!((RECEIVE_FORM & 0x7F) * 1024, 2048);
    }
}
