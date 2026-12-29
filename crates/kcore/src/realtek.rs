//! Realtek's adapters: which devices they are, their registers, and the
//! descriptors the adapter and its driver hand frames over with. What is
//! done with the registers, and in which order, is in [`chip`].
//!
//! The 8168 (and the 8111, which is the same chip in another case) is on more
//! boards of PCs than any other adapter; the 8136 stands for its relatives
//! that reach a hundred megabits a second, and the 8125, which reaches 2500,
//! takes their place on newer boards. They come from the RTL8139 of the
//! nineties, more exactly from its last form, the 8139C+: that one brought
//! the two rings of descriptors, which Realtek calls the "C+" mode, and all
//! later adapters have kept them. The older mode of the 8139, with one long
//! buffer for all that comes in, is not driven.
//!
//! **QEMU's `rtl8139` is an 8139C+, and that is the only one that was ever
//! run.** So the descriptors, their lengths and marks, whose turn it is, and
//! where the rings end were seen to work. No emulator has the others. How
//! they are started, how their cable is reached and what sets one version of
//! the 8168 apart from the next is from what other systems do with them
//! (Linux, iPXE, OpenBSD), and was run against the made-up chip in the tests
//! only, which knows no more about them than its author.

use core::fmt;

use crate::adapter::{self, DESCRIPTOR_BYTES, Descriptor, Descriptors, Received};

pub mod chip;
pub mod rtl8125;

/// The PCI vendor of all of them.
pub const VENDOR_REALTEK: u16 = 0x10EC;

/// Models that are driven alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The 8139C+: on cards for the old PCI bus, up to 100 megabits a second.
    Cplus8139,
    /// The 8101 to 8107 on PCI Express, up to 100 megabits a second.
    Fast8136,
    /// The 8111 and 8168 on PCI Express, up to 1000 megabits a second.
    Gigabit8168,
    /// The 8125 on PCI Express, up to 2500 megabits a second. A later 8168
    /// with settings and registers of its own ([`rtl8125`]).
    Multi8125,
}

/// One kind of adapter the driver knows.
pub type Model = adapter::Model<Family>;

/// The number that all kinds of 8139 have. The C+ mode came with a revision.
const RTL8139: u16 = 0x8139;
const FIRST_CPLUS_REVISION: u8 = 0x20;

/// The adapters the driver knows.
pub const MODELS: &[Model] = &[
    Model::tried(RTL8139, "Realtek RTL8139C+ Fast Ethernet", Family::Cplus8139),
    Model::untried(0x8136, "Realtek RTL810xE Fast Ethernet", Family::Fast8136),
    Model::untried(0x8161, "Realtek RTL8111/8168 Gigabit Ethernet", Family::Gigabit8168),
    Model::untried(0x8168, "Realtek RTL8111/8168 Gigabit Ethernet", Family::Gigabit8168),
    Model::untried(0x8125, "Realtek RTL8125 2.5 Gigabit Ethernet", Family::Multi8125),
    // The same chips, sold as "Killer" on boards for games. (Those of the name that are not
    // Realtek's are in [`crate::network::without_driver`].)
    Model::untried(0x2502, "Realtek Killer E2500B Gigabit Ethernet", Family::Gigabit8168),
    Model::untried(0x2600, "Realtek Killer E2600 Gigabit Ethernet", Family::Gigabit8168),
    Model::untried(0x3000, "Realtek Killer E3000 2.5 Gigabit Ethernet", Family::Multi8125),
];

/// The model with these numbers, if the driver knows it.
pub fn model(vendor_id: u16, device_id: u16, revision: u8) -> Option<&'static Model> {
    if vendor_id != VENDOR_REALTEK || is_too_old(vendor_id, device_id, revision) {
        return None;
    }
    Model::find(MODELS, device_id)
}

/// Whether the adapter with these numbers is an 8139 from before the C+ mode.
/// It has the number of one that is driven, so the log says why it is not.
pub fn is_too_old(vendor_id: u16, device_id: u16, revision: u8) -> bool {
    (vendor_id, device_id) == (VENDOR_REALTEK, RTL8139) && revision < FIRST_CPLUS_REVISION
}

/// Which chip an adapter for PCI Express is. The same device number stands
/// for some twenty of them, made over as many years.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version(u16);

/// What the versions have in common, as far as a driver has to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generation {
    /// Up to the 8168D, and the 8139C+.
    Early,
    /// The 8168E and F and their relatives, which put the bus to sleep by
    /// themselves unless they are told not to.
    Middle,
    /// From the 8168G on, and every 8125. What comes in passes a gate, which
    /// a system that ended may have left closed; the memory for frames may be
    /// divided for the firmware; and many registers are reached through a
    /// window.
    Late,
}

impl Family {
    /// How many bytes of registers are used.
    pub const fn registers(self) -> usize {
        match self {
            Family::Multi8125 => rtl8125::reg::END,
            _ => reg::END,
        }
    }
}

impl Version {
    /// The version, by the register `TCR`.
    pub const fn of(tcr: u32) -> Self {
        Self((tcr >> 20) as u16 & 0x7CF)
    }

    pub const fn generation(self) -> Generation {
        match self.0 {
            // The 8168E; the 8402 and the 8106E; the 8168F and the 8411.
            0x2C0..=0x2CF | 0x440..=0x44F | 0x480..=0x48F => Generation::Middle,
            0x4C0.. => Generation::Late,
            _ => Generation::Early,
        }
    }

    /// Whether the firmware can have the adapter for itself: all of the late
    /// generation, and of the middle one the second 8168E, the 8168F, the 8402
    /// and the 8411.
    pub const fn firmware_can_have_it(self) -> bool {
        matches!(self.0, 0x2C8..=0x2CF | 0x440..=0x447 | 0x480..=0x48F | 0x4C0..)
    }

    /// Whether the adapter interrupts by message (MSI). The 8168B, the 8101E,
    /// the 8102E and the 8103E can be told to, but other systems do not trust
    /// them with it.
    pub const fn interrupts_by_message(self) -> bool {
        !matches!(self.0, 0x240..=0x24F | 0x300..=0x30F | 0x340..=0x34F | 0x380..=0x38F)
    }

    /// Whether the clock of the chip that drives the cable may be stopped to
    /// save power: from the 8168D and the 8105E on. Not in the 8168DP and the
    /// 8411, by what other systems do.
    pub const fn cable_clock_can_stop(self) -> bool {
        match self.0 {
            0x280..=0x287 | 0x408..=0x40F => true,
            0x488..=0x48F => false,
            _ => !matches!(self.generation(), Generation::Early),
        }
    }
}

/// As other systems write it, too: "541".
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:03x}", self.0)
    }
}

/// The registers, by their place in the first block an adapter has in
/// memory. They are one, two or four bytes wide.
pub mod reg {
    /// The adapter's address on the cable, six bytes.
    pub const IDR0: usize = 0x00;
    pub const IDR4: usize = 0x04;
    /// Which groups of machines the adapter belongs to: 64 bits, four bytes at a time.
    pub const MAR0: usize = 0x08;
    pub const MAR4: usize = 0x0C;
    /// Where the adapter writes its counters (low and high half).
    pub const TALLY: usize = 0x10;
    /// The transmit ring (low and high half).
    pub const TNPDS: usize = 0x20;
    /// What the adapter is told to do (8 bits).
    pub const CR: usize = 0x37;
    /// "Look into the transmit ring" (8 bits), on PCI Express.
    pub const TPPOLL: usize = 0x38;
    /// What may interrupt, and what has happened (16 bits each). A one that
    /// is written to the second is forgotten there.
    pub const IMR: usize = 0x3C;
    pub const ISR: usize = 0x3E;
    /// How frames are sent, and how and which are received.
    pub const TCR: usize = 0x40;
    pub const RCR: usize = 0x44;
    /// A clock in the adapter (32 bits), which begins anew at every write. When
    /// it gets to the number in the second register, that is a cause for an
    /// interrupt; zero there means never. The 8139 has the second one
    /// elsewhere.
    pub const CLOCK: usize = 0x48;
    pub const ALARM_8139: usize = 0x54;
    pub const ALARM: usize = 0x58;
    /// The lock on the settings (8 bits), and two of them (8 bits each).
    pub const LOCK: usize = 0x50;
    pub const CONFIG2: usize = 0x53;
    pub const CONFIG5: usize = 0x56;
    /// What the cable is doing, in the 8139 (8 bits).
    pub const MSR: usize = 0x58;
    /// The way to the chip that drives the cable, up to the 8168F.
    pub const PHYAR: usize = 0x60;
    /// The registers of that chip themselves, in the 8139 (16 bits each).
    pub const BMCR: usize = 0x62;
    /// What the cable is doing, on PCI Express (8 bits, 16 in the 8125).
    pub const PHY_STATUS: usize = 0x6C;
    /// What that chip does to save power (8 bits).
    pub const PMCH: usize = 0x6F;
    /// The windows of the later versions: to more registers of the adapter,
    /// and to those of the chip that drives the cable.
    pub const OCPDR: usize = 0xB0;
    pub const GPHY_OCP: usize = 0xB8;
    /// Who has the adapter (8 bits), and in the later versions whether it is at
    /// rest.
    pub const MCU: usize = 0xD3;
    /// "Look into the transmit ring" (8 bits), in the 8139.
    pub const TPPOLL_8139: usize = 0xD9;
    /// The longest frame that is received (16 bits).
    pub const RMS: usize = 0xDA;
    /// How the rings are used (16 bits).
    pub const CPCR: usize = 0xE0;
    /// How long interrupts are held back (16 bits), on PCI Express up to the
    /// 8168. The 8125 has something else here.
    pub const HOLD_BACK: usize = 0xE2;
    /// The receive ring (low and high half).
    pub const RDSAR: usize = 0xE4;
    /// Of the frames that are sent (8 bits): in the 8139C+ how much of one has
    /// to be there before it begins, counted in 32 bytes, and on PCI Express
    /// how long one can be, counted in 128 bytes. Other systems leave it alone
    /// in the 8125.
    pub const SENT_LENGTH: usize = 0xEC;
    /// The gate for what comes in, from the 8168E on.
    pub const MISC: usize = 0xF0;
    /// The registers end before this, in all but the 8125.
    pub const END: usize = 0x100;

    /// What the log says of an adapter that could not be started: the
    /// registers that show how far it came, with their names. They are read
    /// four bytes at a time, so some have neighbours in the same number: `CR`
    /// is its first byte, `PHY_STATUS` the last one, `CPCR` the last two.
    pub const TOLD: [(&str, usize); 8] = [
        ("IDR0", IDR0),
        ("IDR4", IDR4),
        ("CR", CR & !3),
        ("TCR", TCR),
        ("RCR", RCR),
        ("PHY", PHY_STATUS),
        ("CPCR", CPCR),
        ("RDSAR", RDSAR),
    ];
}

/// Bits of `CR`.
pub mod cr {
    pub const TRANSMIT: u8 = 1 << 2;
    pub const RECEIVE: u8 = 1 << 3;
    pub const RESET: u8 = 1 << 4;
    /// Come to rest, on PCI Express.
    pub const STOP: u8 = 1 << 7;
}

/// What an adapter interrupts for: the bits of `IMR` and `ISR`, which are the
/// same in the wider registers of the 8125.
pub mod cause {
    const RECEIVED: u16 = 1 << 0;
    const RECEIVE_ERROR: u16 = 1 << 1;
    const SENT: u16 = 1 << 2;
    const SEND_ERROR: u16 = 1 << 3;
    const LINK: u16 = 1 << 5;
    /// The clock of the adapter has come to where it was to ring.
    pub const ALARM: u16 = 1 << 14;
    /// What the network is to hear of. That frames have been sent is among it,
    /// because an order to send can get lost, and is given again when the
    /// adapter is looked at. That there was no descriptor for a frame is not:
    /// some versions do not stop saying so.
    pub const WANTED: u16 = RECEIVED | RECEIVE_ERROR | SENT | SEND_ERROR | LINK;
}

/// What `ALARM` is set to, to have an interrupt in a moment. How fast the clock
/// runs depends on the adapter; with this it is less than a millisecond in all.
pub const SOON: u32 = 0x2600;

/// What `LOCK` is set to: the settings may be changed, or not.
pub const UNLOCKED: u8 = 0xC0;
pub const LOCKED: u8 = 0;

/// The bit of `TPPOLL` that sends one to the ring that is used.
pub const LOOK: u8 = 1 << 6;
/// The bit of `TALLY` that has the counters written; the adapter clears it
/// when they are.
pub const COUNT: u32 = 1 << 3;
/// The memory the counters take, and where among them the number of frames is
/// that found no room (16 bits).
pub const COUNTERS_BYTES: usize = 64;
pub const COUNTER_MISSED: usize = 28;

/// The longest frame that is received, with its checksum. It has to be less
/// than a buffer of the ring.
pub const LONGEST: u16 = 1536;

/// What `SENT_LENGTH` is set to: 512 bytes in the 8139C+, and 2048 in the
/// others. It is one number for all of them, as in OpenBSD.
pub const SENT_LENGTH: u8 = 16;

/// Bits of `TCR`.
pub mod tcr {
    /// The later versions: everything that was to be sent is out.
    pub const EMPTY: u32 = 1 << 11;
    /// How much is read from the memory at once; all set, there is no limit.
    const BURST: u32 = 7 << 8;
    /// The pause between two frames; both set, it is the one of the standard.
    const GAP: u32 = 3 << 24;

    /// What is written, by what stands there.
    pub const fn on(left: u32) -> u32 {
        left | BURST | GAP
    }

    /// The same for an 8125, which divides its memory by itself.
    pub const ON_8125: u32 = BURST | GAP | 1 << 7;
}

/// Bits of `RCR`.
pub mod rcr {
    use super::Generation;
    use super::rtl8125::Kind;

    const OWN_ADDRESS: u32 = 1 << 1;
    /// Frames to the groups that `MAR0` and `MAR4` name.
    const GROUPS: u32 = 1 << 2;
    const BROADCAST: u32 = 1 << 3;
    /// Everything that says which frames are received.
    pub const ACCEPT: u32 = 0x3F;
    /// How much is written to the memory at once; all set, no limit.
    const BURST: u32 = 7 << 8;
    /// A frame is written to the memory when all of it is there. From the
    /// 8168C on two of the three bits have another meaning (when to
    /// interrupt, and several descriptors read at once), and are set, too.
    const WHOLE_FRAMES: u32 = 7 << 13;
    /// From the 8168G on: the first bit of the three is left out, and a frame
    /// is not told of before all of it is there.
    const LATER: u32 = 3 << 14 | 1 << 11;

    /// The 8125: how many descriptors it reads at once. The bit that has it
    /// expect receive descriptors of 32 bytes is left out.
    const READ_AHEAD: u32 = 8 << 27;
    /// All but the 8125A: ask the other end for a pause when the ring is full.
    const PAUSE: u32 = 1 << 11;

    /// The same settings, with the frames to groups or without them.
    pub const fn with_groups(held: u32, on: bool) -> u32 {
        if on { held | GROUPS } else { held & !GROUPS }
    }

    pub const fn on(generation: Generation) -> u32 {
        let how = match generation {
            Generation::Late => LATER,
            _ => WHOLE_FRAMES,
        };
        how | BURST | BROADCAST | OWN_ADDRESS
    }

    pub const fn on_8125(kind: Kind) -> u32 {
        let how = match kind {
            Kind::First => READ_AHEAD,
            Kind::Second | Kind::Later => READ_AHEAD | PAUSE,
        };
        how | BURST | BROADCAST | OWN_ADDRESS
    }
}

/// Bits of `CPCR`.
pub mod cpcr {
    const TRANSMIT: u16 = 1 << 0;
    const RECEIVE: u16 = 1 << 1;
    /// Several words in one go over the bus.
    const MULTIPLE: u16 = 1 << 3;
    /// Addresses above 4 GiB: DuffOS has the rings below.
    const WIDE: u16 = 1 << 4;
    /// Look at the checksums of IP and TCP, and take the mark of a virtual
    /// network out of the frame. The stack does the one, and does not know
    /// the other.
    const CHECKSUMS: u16 = 1 << 5;
    const TAKE_VLAN_OUT: u16 = 1 << 6;

    /// What is written, by what stands there.
    pub const fn on(left: u16) -> u16 {
        on_8125(left) | TRANSMIT | RECEIVE | MULTIPLE
    }

    /// The same for an 8125, which has no other mode and is not told of it.
    pub const fn on_8125(left: u16) -> u16 {
        left & !(WIDE | CHECKSUMS | TAKE_VLAN_OUT)
    }
}

/// `CONFIG2`: the adapter may have the clock of the bus stopped.
pub const STOP_CLOCK: u8 = 1 << 7;
/// `CONFIG5`: it may put the bus to sleep.
pub const SLEEP_ON_BUS: u8 = 1 << 0;
/// `PMCH`: the chip that drives the cable keeps its clock.
pub const KEEP_CLOCK: u8 = 3 << 6;
/// `MISC`: the gate for what comes in is closed.
pub const GATE_CLOSED: u32 = 1 << 19;

/// Bits of `MCU`.
pub mod mcu {
    /// The lists of the adapter's own memory are in order.
    pub const LISTS_READY: u8 = 1 << 1;
    /// Nothing waits to be written to the memory, or to be sent.
    pub const EMPTY: u8 = 3 << 4;
    /// The firmware has the adapter, to be woken over the network.
    pub const FIRMWARE: u8 = 1 << 7;
}

/// The link as `MSR` of the 8139 tells it: up or not, megabits a second.
pub const fn link_8139(msr: u8) -> (bool, u32) {
    const DOWN: u8 = 1 << 2;
    const SPEED_10: u8 = 1 << 3;
    (msr & DOWN == 0, if msr & SPEED_10 != 0 { 10 } else { 100 })
}

/// The link as `PHY_STATUS` tells it: up or not, megabits a second, full
/// duplex or not. Only the 8125 has the upper half.
pub const fn link(phy_status: u16) -> (bool, u32, bool) {
    const FULL_DUPLEX: u16 = 1 << 0;
    const UP: u16 = 1 << 1;
    const SPEED_10: u16 = 1 << 2;
    const SPEED_100: u16 = 1 << 3;
    const SPEED_2500: u16 = 1 << 10;
    let speed = if phy_status & SPEED_10 != 0 {
        10
    } else if phy_status & SPEED_100 != 0 {
        100
    } else if phy_status & SPEED_2500 != 0 {
        2500
    } else {
        1000
    };
    (phy_status & UP != 0, speed, phy_status & FULL_DUPLEX != 0)
}

/// What the chip that drives the cable (the "PHY") is set to, in the
/// registers that all such chips there are have in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cable {
    pub control: u16,
    /// What the other end is offered of 10 and 100 megabits a second.
    pub offers: u16,
    /// What it is offered of 1000 and of 2500, if the adapter knows them.
    pub offers_1000: Option<u16>,
    pub offers_2500: Option<u16>,
}

impl Cable {
    /// The registers of the chip these are in, and the one with what the
    /// other end offers.
    pub const CONTROL: u32 = 0;
    pub const OFFERS: u32 = 4;
    pub const PARTNER: u32 = 5;
    pub const OFFERS_1000: u32 = 9;
    /// Not one that all such chips have. It is counted on from them: behind
    /// the window it is at A5D4, and they begin at A400.
    pub const OFFERS_2500: u32 = (0xA5D4 - 0xA400) / 2;

    const SPEED_10_FULL: u16 = 1 << 6;
    const SPEED_100_FULL: u16 = 1 << 8;
    /// Both speeds, each with full and with half duplex, and the name of the
    /// language they are offered in.
    const ALL_OFFERS: u16 = 0xF << 5 | 1;
    /// 1000 with full duplex; there is hardly anything that has the other.
    const ALL_OFFERS_1000: u16 = 1 << 9;
    const ALL_OFFERS_2500: u16 = 1 << 7;

    /// What it has to be set to, to be awake, to offer the other end all
    /// there is, and to come to terms with it. `None` if it is and does, and
    /// there is a link: then it is left alone, for coming to terms takes
    /// seconds.
    ///
    /// Other systems leave it asleep, or let it offer the lowest speed only,
    /// when they switch the computer off so that it can be woken over the
    /// network. Nothing but this brings it back.
    pub fn repaired(self, has_link: bool) -> Option<Self> {
        const NEGOTIATE_NOW: u16 = 1 << 9;
        const CUT_OFF: u16 = 1 << 10;
        const ASLEEP: u16 = 1 << 11;
        const NEGOTIATE: u16 = 1 << 12;
        let wanted = Self {
            control: NEGOTIATE | NEGOTIATE_NOW,
            offers: self.offers | Self::ALL_OFFERS,
            offers_1000: self.offers_1000.map(|offers| offers | Self::ALL_OFFERS_1000),
            offers_2500: self.offers_2500.map(|offers| offers | Self::ALL_OFFERS_2500),
        };
        let is_awake = self.control & (NEGOTIATE | CUT_OFF | ASLEEP) == NEGOTIATE;
        let offers_all = Self { control: self.control, ..wanted } == self;
        (!(has_link && is_awake && offers_all)).then_some(wanted)
    }

    /// Whether the two ends agree on full duplex at this speed (10 or 100),
    /// by what this one and the other one offer.
    pub const fn is_full_duplex(offers: u16, partner: u16, speed: u32) -> bool {
        let wanted = if speed == 10 { Self::SPEED_10_FULL } else { Self::SPEED_100_FULL };
        offers & partner & wanted != 0
    }
}

/// How many frames the adapter had no room for since the driver has it. Its
/// own counter has 16 bits, and may go on from before.
#[derive(Clone, Copy, Debug, Default)]
pub struct Missed {
    seen: Option<u16>,
}

impl Missed {
    /// How many there are more, by what the counter says now.
    pub fn more(&mut self, counter: u16) -> u64 {
        counter.wrapping_sub(self.seen.replace(counter).unwrap_or(counter)) as u64
    }
}

/// The form of descriptors that the C+ mode has: the same for what comes in
/// and for what goes out. The first word holds the marks and the length, the
/// last two the address of the buffer.
///
/// A descriptor is the adapter's as long as the bit `OWNED` is set, and the
/// adapter finds out by itself: there is no register to tell it how far it
/// may go. So that bit is written last.
pub struct Cplus;

/// The adapter may use this descriptor and its buffer.
const OWNED: u32 = 1 << 31;
/// The ring ends here: the adapter goes on with the first one.
const LAST_OF_RING: u32 = 1 << 30;
/// The frame begins and ends in this buffer.
const FIRST_PART: u32 = 1 << 29;
const LAST_PART: u32 = 1 << 28;
const WHOLE: u32 = FIRST_PART | LAST_PART;
/// Receive: the frame is damaged. On PCI Express bit 21 says so for all kinds
/// of damage, and bit 20 for one that is too short. In the 8139C+ it is bit
/// 20 for all, and bit 21 for one that is too long.
const RX_DAMAGED: u32 = 3 << 20;
/// The length of a frame. The adapters on PCI Express have one bit more for
/// it, which is never set in a frame of [`LONGEST`] bytes; the 8139C+ has
/// something else there.
const LENGTH: u32 = 0x1FFF;
/// The checksum at the end of a received frame, which is part of its length.
const CHECKSUM: usize = 4;

fn marks(descriptor: &Descriptor) -> u32 {
    let [a, b, c, d, ..] = *descriptor;
    u32::from_le_bytes([a, b, c, d])
}

fn descriptor(marks: u32, buffer: u64) -> Descriptor {
    let mut descriptor = [0u8; DESCRIPTOR_BYTES];
    descriptor[..4].copy_from_slice(&marks.to_le_bytes());
    descriptor[8..].copy_from_slice(&buffer.to_le_bytes());
    descriptor
}

impl Descriptors for Cplus {
    /// The byte with the bit `OWNED`.
    const MARK_OFFSET: usize = 3;
    const MARK: u8 = (OWNED >> 24) as u8;
    const DONE: u8 = 0;

    fn empty(buffer: u64) -> Descriptor {
        // The length is the room in the buffer. It is a multiple of eight.
        descriptor(OWNED | LONGEST as u32, buffer)
    }

    fn received(descriptor: &Descriptor) -> Option<Received> {
        let marks = marks(descriptor);
        if marks & OWNED != 0 {
            return None;
        }
        let length = (marks & LENGTH) as usize;
        Some(Received {
            length: length.saturating_sub(CHECKSUM),
            whole: marks & WHOLE == WHOLE,
            damaged: marks & RX_DAMAGED != 0 || length < CHECKSUM,
        })
    }

    fn frame(buffer: u64, length: usize) -> Descriptor {
        descriptor(OWNED | WHOLE | length as u32, buffer)
    }

    fn idle() -> Descriptor {
        descriptor(0, 0)
    }

    fn is_sent(descriptor: &Descriptor) -> bool {
        marks(descriptor) & OWNED == 0
    }

    fn last(mut descriptor: Descriptor) -> Descriptor {
        let marks = marks(&descriptor) | LAST_OF_RING;
        descriptor[..4].copy_from_slice(&marks.to_le_bytes());
        descriptor
    }
}

#[cfg(test)]
mod tests {
    use super::rtl8125::Kind;
    use super::*;
    use crate::{e1000, igb};

    #[test]
    fn no_model_is_in_a_table_twice() {
        for (index, model) in MODELS.iter().enumerate() {
            assert!(MODELS[..index].iter().all(|other| other.device_id != model.device_id), "{:04x}", model.device_id);
            assert_eq!(e1000::model(VENDOR_REALTEK, model.device_id), None);
            assert_eq!(igb::model(VENDOR_REALTEK, model.device_id), None);
            // Programs are told the name in a field of 48 bytes.
            assert!(model.name.starts_with("Realtek ") && model.name.len() <= 48, "{}", model.name);
        }
    }

    #[test]
    fn only_what_was_run_counts_as_tried() {
        let tried: Vec<u16> = MODELS.iter().filter(|model| model.tried).map(|model| model.device_id).collect();
        assert_eq!(tried, [0x8139]);
    }

    #[test]
    fn an_8139_is_known_by_its_revision() {
        // QEMU's, and one of the first chips with the C+ mode.
        for revision in [0x20, 0x22] {
            assert_eq!(model(VENDOR_REALTEK, 0x8139, revision).unwrap().name, "Realtek RTL8139C+ Fast Ethernet");
            assert!(!is_too_old(VENDOR_REALTEK, 0x8139, revision));
        }
        // The 8139C and D, which were sold for years after it.
        assert_eq!(model(VENDOR_REALTEK, 0x8139, 0x10), None);
        assert!(is_too_old(VENDOR_REALTEK, 0x8139, 0x10));
        // The revision of the others says nothing of the kind.
        assert_eq!(model(VENDOR_REALTEK, 0x8168, 0x03).unwrap().family, Family::Gigabit8168);
        assert_eq!(model(VENDOR_REALTEK, 0x8136, 0x01).unwrap().family, Family::Fast8136);
        assert_eq!(model(VENDOR_REALTEK, 0x8125, 0x05).unwrap().family, Family::Multi8125);
        assert!(!is_too_old(VENDOR_REALTEK, 0x8168, 0x03));
        for (device_id, family) in [(0x2502, Family::Gigabit8168), (0x2600, Family::Gigabit8168), (0x3000, Family::Multi8125)] {
            assert_eq!(model(VENDOR_REALTEK, device_id, 0x03).unwrap().family, family);
        }
        // The 8169 for the old PCI bus, the 8126 with 5000 megabits a second,
        // an adapter for Wi-Fi, another vendor's.
        assert_eq!(model(VENDOR_REALTEK, 0x8169, 0x10), None);
        assert_eq!(model(VENDOR_REALTEK, 0x8126, 0x01), None);
        assert_eq!(model(VENDOR_REALTEK, 0xC821, 0x00), None);
        assert_eq!(model(0x8086, 0x8168, 0x20), None);
        assert!(!is_too_old(0x8086, 0x8139, 0x10));
    }

    #[test]
    fn the_versions_of_the_8168() {
        let version = Version::of(0x5410_0F80);
        assert_eq!((version.to_string().as_str(), version.generation()), ("541", Generation::Late));
        // Bits 24 and 25 are the pause between two frames, and stand in the
        // middle of the number.
        assert_eq!(Version::of(0x2F90_0000).to_string(), "2c9");
        for (number, clock_can_stop, firmware) in [
            // The 8168B, C and DP and the 8102E; the 8168D and the 8105E.
            (0x380, false, false),
            (0x3C0, false, false),
            (0x28A, false, false),
            (0x348, false, false),
            (0x280, true, false),
            (0x409, true, false),
            // The first 8168E and the second, the 8168F, the 8411.
            (0x2C1, true, false),
            (0x2C8, true, true),
            (0x481, true, true),
            (0x488, false, true),
            // The 8402 and the 8106E.
            (0x440, true, true),
            (0x448, true, false),
            (0x541, true, true),
            (0x641, true, true),
        ] {
            let version = Version(number);
            assert_eq!(version.cable_clock_can_stop(), clock_can_stop, "{number:03x}");
            assert_eq!(version.firmware_can_have_it(), firmware, "{number:03x}");
        }
        for (number, generation) in [
            (0x340, Generation::Early),
            (0x380, Generation::Early),
            (0x3C0, Generation::Early),
            (0x281, Generation::Early),
            (0x409, Generation::Early),
            (0x2C0, Generation::Middle),
            (0x2C8, Generation::Middle),
            (0x440, Generation::Middle),
            (0x448, Generation::Middle),
            (0x481, Generation::Middle),
            (0x4C0, Generation::Late),
            (0x509, Generation::Late),
            (0x6C0, Generation::Late),
            (0x609, Generation::Late),
            (0x641, Generation::Late),
            (0x708, Generation::Late),
        ] {
            assert_eq!(Version(number).generation(), generation, "{number:03x}");
        }
        let kinds = [0x609, 0x641, 0x681, 0x688, 0x708].map(|number| Kind::of(Version(number)));
        assert_eq!(kinds, [Kind::First, Kind::Second, Kind::Later, Kind::Later, Kind::Later]);
    }

    #[test]
    fn what_the_registers_are_set_to() {
        // What QEMU's has after its reset: its number stays as it is.
        assert_eq!(tcr::on(0x7480_0000), 0x7780_0700);
        assert_eq!(rcr::on(Generation::Early), 0x0000_E70A);
        assert_eq!(rcr::on(Generation::Late), 0x0000_CF0A);
        assert_eq!(rcr::on_8125(Kind::First), 0x4000_070A);
        assert_eq!(rcr::on_8125(Kind::Second), 0x4000_0F0A);
        assert_eq!(tcr::ON_8125, 0x0300_0780);
        assert_eq!(cpcr::on(0), 0x000B);
        // Long addresses, checksums and virtual networks were on.
        assert_eq!(cpcr::on(0x2070), 0x200B);
        assert_eq!(cpcr::on_8125(0x2073), 0x2003);
        assert!(reg::TOLD.iter().all(|(_, register)| register.is_multiple_of(4) && *register < reg::END));
    }

    #[test]
    fn the_link_as_the_registers_tell_it() {
        assert_eq!(link_8139(0xD0), (true, 100));
        assert_eq!(link_8139(0xD8), (true, 10));
        assert!(!link_8139(0xD4).0);
        assert_eq!(link(0x13), (true, 1000, true));
        assert_eq!(link(0x0B), (true, 100, true));
        assert_eq!(link(0x06), (true, 10, false));
        assert_eq!(link(0x0403), (true, 2500, true));
        assert!(!link(0x80).0);
    }

    #[test]
    fn full_duplex_is_what_both_ends_offer() {
        // QEMU's offers all to one that offers all.
        assert!(Cable::is_full_duplex(0x05E1, 0x05E1, 100));
        // A hub: 100 and 10, half duplex.
        assert!(!Cable::is_full_duplex(0x05E1, 0x00A1, 100));
        assert!(!Cable::is_full_duplex(0x05E1, 0x00A1, 10));
        assert!(Cable::is_full_duplex(0x05E1, 0x0061, 10));
        // One that does not negotiate.
        assert!(!Cable::is_full_duplex(0x05E1, 0x0000, 100));
    }

    #[test]
    fn the_cable_is_repaired_if_something_is_wrong_with_it() {
        let well = Cable {
            control: 0x1140,
            offers: 0x0DE1,
            offers_1000: Some(0x0200),
            offers_2500: Some(0x0080),
        };
        let anew = Cable { control: 0x1200, ..well };
        assert_eq!(well.repaired(true), None);
        assert_eq!(well.repaired(false), Some(anew));
        // Asleep; cut off from the adapter; told a speed instead of asking.
        for control in [0x1940, 0x1540, 0x0140] {
            assert_eq!(Cable { control, ..well }.repaired(true), Some(anew), "{control:04x}");
        }
        // It offers 10 only, so that it can be woken for little power.
        let slow = Cable {
            offers: 0x0C61,
            offers_1000: Some(0),
            offers_2500: Some(0),
            ..well
        };
        assert_eq!(slow.repaired(true), Some(anew));
        // An adapter without 1000 or 2500 is not told of them.
        let gigabit = |cable| Cable { offers_2500: None, ..cable };
        let fast = |cable| Cable { offers_1000: None, ..gigabit(cable) };
        assert_eq!(gigabit(slow).repaired(true), Some(gigabit(anew)));
        assert_eq!(fast(slow).repaired(true), Some(fast(anew)));
        assert_eq!((gigabit(well).repaired(true), fast(well).repaired(true)), (None, None));
        // It offers all but the highest.
        assert_eq!(Cable { offers_2500: Some(0), ..well }.repaired(true), Some(anew));
    }

    #[test]
    fn receive_descriptors() {
        let empty = Cplus::empty(0x1_2345_6000);
        assert_eq!(empty, [0x00, 0x06, 0, 0x80, 0, 0, 0, 0, 0x00, 0x60, 0x45, 0x23, 1, 0, 0, 0]);
        assert_eq!(Cplus::received(&empty), None);
        assert_eq!(empty[Cplus::MARK_OFFSET] & Cplus::MARK, 0x80);
        let received = |marks: u32| {
            let mut filled = empty;
            filled[..4].copy_from_slice(&marks.to_le_bytes());
            // The timer sees the same bit.
            assert_eq!(filled[Cplus::MARK_OFFSET] & Cplus::MARK, Cplus::DONE);
            Cplus::received(&filled).unwrap()
        };
        let expected = |length, whole, damaged| Received { length, whole, damaged };
        // A frame of 342 bytes and its checksum, to everybody.
        assert_eq!(received(0x3100_015A), expected(342, true, false));
        // The last of the ring; what an 8168 says of the checksums within.
        assert_eq!(received(0x7001_4040), expected(60, true, false));
        // Its first part only.
        assert_eq!(received(0x2000_0600), expected(1532, false, false));
        // Damaged, as the 8139C+ says it and as the others do.
        assert_eq!(received(0x3014_0040), expected(60, true, true));
        assert_eq!(received(0x3020_0040), expected(60, true, true));
        // Less than a checksum: nothing that can be.
        assert_eq!(received(0x3000_0002), expected(0, true, true));
    }

    #[test]
    fn transmit_descriptors() {
        let frame = Cplus::frame(0x7654_3000, 60);
        assert_eq!(frame, [60, 0, 0, 0xB0, 0, 0, 0, 0, 0x00, 0x30, 0x54, 0x76, 0, 0, 0, 0]);
        assert!(!Cplus::is_sent(&frame));
        // The adapter clears the one bit and leaves the rest.
        let mut sent = frame;
        sent[3] = 0x30;
        assert!(Cplus::is_sent(&sent) && Cplus::is_sent(&Cplus::idle()));
        // The longest frame does not reach the marks.
        assert_eq!(marks(&Cplus::frame(0, adapter::MAX_FRAME)), 0xB000_05EA);
    }

    #[test]
    fn the_last_descriptor_says_that_it_is() {
        for (descriptor, expected) in [
            (Cplus::empty(0x1000), 0xC000_0600),
            (Cplus::frame(0x1000, 60), 0xF000_003C),
            (Cplus::idle(), 0x4000_0000),
        ] {
            let last = adapter::placed::<Cplus>(descriptor, 63, 64);
            assert_eq!(marks(&last), expected);
            assert_eq!(last[4..], descriptor[4..]);
            assert_eq!(adapter::placed::<Cplus>(descriptor, 62, 64), descriptor);
        }
        assert!(Cplus::is_sent(&Cplus::last(Cplus::idle())));
    }

    #[test]
    fn a_longest_frame_fits() {
        const { assert!(LONGEST as usize >= adapter::MAX_FRAME + CHECKSUM && LONGEST as u32 <= LENGTH) };
        assert!(LONGEST.is_multiple_of(8));
    }

    #[test]
    fn missed_frames_are_counted_from_the_first_look_on() {
        let mut missed = Missed::default();
        assert_eq!(missed.more(65_530), 0);
        assert_eq!(missed.more(65_530), 0);
        // Its counter begins anew.
        assert_eq!(missed.more(4), 10);
        assert_eq!(missed.more(5), 1);
    }
}
