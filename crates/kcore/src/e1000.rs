//! The Intel "e1000" family of Ethernet adapters: which devices belong to
//! it, their registers, and the descriptors the adapter and its driver
//! hand frames over with.
//!
//! The family is what virtual machines offer: QEMU's `e1000` is an
//! 82540EM, VMware's `e1000` an 82545EM, and `e1000e` in both an 82574L.
//! It is also what the boards of most PCs with an Intel chipset have: there
//! the adapter is a part of the chipset, and a chip beside it, which has the
//! name (82577 to 82579, I217 to I219), only drives the cable. They all take
//! the same registers for what DuffOS does and the same ("legacy")
//! descriptors. Where they differ is in [`Family`].
//!
//! **No emulator has a model of a chipset**, nor any other model that is not
//! marked as tried. What is said about them here is from documents and from
//! what other systems do with them, and was never run on one.

use crate::adapter::{self, Change, DESCRIPTOR_BYTES, Descriptor, Descriptors, Received};

/// The vendor all of them have.
pub const VENDOR_INTEL: u16 = 0x8086;

/// How the adapter's little memory is read through the register `EERD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eeprom {
    /// The 8254x: the word's number from bit 8, "done" in bit 4.
    Classic,
    /// The 82571 and after: the word's number from bit 2, "done" in bit 1.
    Compact,
}

/// Models that are driven alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The 8254x: chips of their own on the PCI bus.
    Pci,
    /// The 82571 to 82574 and the 82583: chips of their own on PCI Express.
    Express,
    /// The adapter in Intel's chipsets from 2009 to 2014, with an 82577,
    /// 82578, 82579, I217 or I218 beside it.
    Chipset,
    /// The adapter with an I219 beside it, in the chipsets for Skylake and
    /// Kaby Lake.
    Skylake,
    /// The same in the chipsets from Cannon Lake to Comet Lake.
    CannonLake,
    /// The same in the chipsets since Tiger Lake.
    TigerLake,
}

/// One kind of adapter the driver knows.
pub type Model = adapter::Model<Family>;

/// A model that was run.
const fn tried(device_id: u16, name: &'static str, family: Family) -> Model {
    Model::tried(device_id, name, family)
}

/// A model that is written from documents.
const fn untried(device_id: u16, name: &'static str, family: Family) -> Model {
    Model::untried(device_id, name, family)
}

/// The two names an I219 has: for the computers of a company, whose
/// firmware can manage them over the network (LM), and for the others (V).
const I219_LM: &str = "Intel I219-LM Gigabit Ethernet";
const I219_V: &str = "Intel I219-V Gigabit Ethernet";

/// The adapters the driver knows. Those of the 82571 and 82572 that have a
/// socket for glass fibre are not among them: their link is another.
pub const MODELS: &[Model] = &[
    tried(0x100E, "Intel 82540EM Gigabit Ethernet", Family::Pci),
    tried(0x100F, "Intel 82545EM Gigabit Ethernet", Family::Pci),
    untried(0x105E, "Intel 82571EB Gigabit Ethernet", Family::Express),
    untried(0x10A4, "Intel 82571EB Gigabit Ethernet", Family::Express),
    untried(0x10BC, "Intel 82571EB Gigabit Ethernet", Family::Express),
    untried(0x10D5, "Intel 82571PT Gigabit Ethernet", Family::Express),
    untried(0x107D, "Intel 82572EI Gigabit Ethernet", Family::Express),
    untried(0x10B9, "Intel 82572EI Gigabit Ethernet", Family::Express),
    untried(0x108B, "Intel 82573V Gigabit Ethernet", Family::Express),
    untried(0x108C, "Intel 82573E Gigabit Ethernet", Family::Express),
    untried(0x109A, "Intel 82573L Gigabit Ethernet", Family::Express),
    tried(0x10D3, "Intel 82574L Gigabit Ethernet", Family::Express),
    untried(0x10F6, "Intel 82574LA Gigabit Ethernet", Family::Express),
    untried(0x150C, "Intel 82583V Gigabit Ethernet", Family::Express),
    untried(0x10EA, "Intel 82577LM Gigabit Ethernet", Family::Chipset),
    untried(0x10EB, "Intel 82577LC Gigabit Ethernet", Family::Chipset),
    untried(0x10EF, "Intel 82578DM Gigabit Ethernet", Family::Chipset),
    untried(0x10F0, "Intel 82578DC Gigabit Ethernet", Family::Chipset),
    untried(0x1502, "Intel 82579LM Gigabit Ethernet", Family::Chipset),
    untried(0x1503, "Intel 82579V Gigabit Ethernet", Family::Chipset),
    untried(0x153A, "Intel I217-LM Gigabit Ethernet", Family::Chipset),
    untried(0x153B, "Intel I217-V Gigabit Ethernet", Family::Chipset),
    untried(0x155A, "Intel I218-LM Gigabit Ethernet", Family::Chipset),
    untried(0x1559, "Intel I218-V Gigabit Ethernet", Family::Chipset),
    untried(0x15A0, "Intel I218-LM Gigabit Ethernet", Family::Chipset),
    untried(0x15A1, "Intel I218-V Gigabit Ethernet", Family::Chipset),
    untried(0x15A2, "Intel I218-LM Gigabit Ethernet", Family::Chipset),
    untried(0x15A3, "Intel I218-V Gigabit Ethernet", Family::Chipset),
    // Skylake and Kaby Lake.
    untried(0x156F, I219_LM, Family::Skylake),
    untried(0x1570, I219_V, Family::Skylake),
    untried(0x15B7, I219_LM, Family::Skylake),
    untried(0x15B8, I219_V, Family::Skylake),
    untried(0x15B9, I219_LM, Family::Skylake),
    untried(0x15D7, I219_LM, Family::Skylake),
    untried(0x15D8, I219_V, Family::Skylake),
    untried(0x15E3, I219_LM, Family::Skylake),
    untried(0x15D6, I219_V, Family::Skylake),
    // The plainer chipsets for Comet Lake are the older one under a new name.
    untried(0x0D53, I219_LM, Family::Skylake),
    untried(0x0D55, I219_V, Family::Skylake),
    // Cannon Lake, Ice Lake, Comet Lake.
    untried(0x15BB, I219_LM, Family::CannonLake),
    untried(0x15BC, I219_V, Family::CannonLake),
    untried(0x15BD, I219_LM, Family::CannonLake),
    untried(0x15BE, I219_V, Family::CannonLake),
    untried(0x15DF, I219_LM, Family::CannonLake),
    untried(0x15E0, I219_V, Family::CannonLake),
    untried(0x15E1, I219_LM, Family::CannonLake),
    untried(0x15E2, I219_V, Family::CannonLake),
    untried(0x0D4C, I219_LM, Family::CannonLake),
    untried(0x0D4D, I219_V, Family::CannonLake),
    untried(0x0D4E, I219_LM, Family::CannonLake),
    untried(0x0D4F, I219_V, Family::CannonLake),
    // Tiger Lake.
    untried(0x15F4, I219_LM, Family::TigerLake),
    untried(0x15F5, I219_V, Family::TigerLake),
    untried(0x15F9, I219_LM, Family::TigerLake),
    untried(0x15FA, I219_V, Family::TigerLake),
    untried(0x15FB, I219_LM, Family::TigerLake),
    untried(0x15FC, I219_V, Family::TigerLake),
    // Alder Lake and Raptor Lake.
    untried(0x1A1C, I219_LM, Family::TigerLake),
    untried(0x1A1D, I219_V, Family::TigerLake),
    untried(0x1A1E, I219_LM, Family::TigerLake),
    untried(0x1A1F, I219_V, Family::TigerLake),
    untried(0x0DC5, I219_LM, Family::TigerLake),
    untried(0x0DC6, I219_V, Family::TigerLake),
    untried(0x0DC7, I219_LM, Family::TigerLake),
    untried(0x0DC8, I219_V, Family::TigerLake),
    untried(0x550C, I219_LM, Family::TigerLake),
    untried(0x550D, I219_V, Family::TigerLake),
    // Meteor Lake and after.
    untried(0x550A, I219_LM, Family::TigerLake),
    untried(0x550B, I219_V, Family::TigerLake),
    untried(0x550E, I219_LM, Family::TigerLake),
    untried(0x550F, I219_V, Family::TigerLake),
    untried(0x5510, I219_LM, Family::TigerLake),
    untried(0x5511, I219_V, Family::TigerLake),
    untried(0x57A0, I219_LM, Family::TigerLake),
    untried(0x57A1, I219_V, Family::TigerLake),
    untried(0x57B3, I219_LM, Family::TigerLake),
    untried(0x57B4, I219_V, Family::TigerLake),
    untried(0x57B5, I219_LM, Family::TigerLake),
    untried(0x57B6, I219_V, Family::TigerLake),
    untried(0x57B7, I219_LM, Family::TigerLake),
    untried(0x57B8, I219_V, Family::TigerLake),
    untried(0x57B9, I219_LM, Family::TigerLake),
    untried(0x57BA, I219_V, Family::TigerLake),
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
    /// Device control.
    pub const CTRL: usize = 0x0000;
    /// Device status.
    pub const STATUS: usize = 0x0008;
    /// Reads a word of the EEPROM.
    pub const EERD: usize = 0x0014;
    /// The causes of an interrupt; reading clears them.
    pub const ICR: usize = 0x00C0;
    /// The time between two interrupts, in steps of 256 ns.
    pub const ITR: usize = 0x00C4;
    /// Interrupts for the causes that are written here, as if they had come up.
    pub const ICS: usize = 0x00C8;
    /// Which causes may interrupt: a one written here lets that cause through.
    pub const IMS: usize = 0x00D0;
    /// Which causes may interrupt: a one written here masks that cause.
    pub const IMC: usize = 0x00D8;
    /// 82574L: which entry of its table of messages (MSI-X) belongs to what.
    pub const IVAR: usize = 0x00E4;
    /// Receive control.
    pub const RCTL: usize = 0x0100;
    /// Transmit control.
    pub const TCTL: usize = 0x0400;
    /// The gaps between frames that are sent.
    pub const TIPG: usize = 0x0410;
    /// How the adapter in a chipset asks the memory for what it sends.
    pub const IOSFPC: usize = 0x0F28;
    /// The receive ring: its address (low and high half), its length in
    /// bytes, and the two places in it: `RDH` is where the adapter writes
    /// next, `RDT` is the first descriptor it may not use.
    pub const RDBAL: usize = 0x2800;
    pub const RDBAH: usize = 0x2804;
    pub const RDLEN: usize = 0x2808;
    pub const RDH: usize = 0x2810;
    pub const RDT: usize = 0x2818;
    /// When descriptors are fetched and written back, and whether the ring
    /// is in use.
    pub const RXDCTL: usize = 0x2828;
    /// The transmit ring, likewise: `TDH` is what the adapter sends next,
    /// `TDT` the first descriptor that is not ready.
    pub const TDBAL: usize = 0x3800;
    pub const TDBAH: usize = 0x3804;
    pub const TDLEN: usize = 0x3808;
    pub const TDH: usize = 0x3810;
    pub const TDT: usize = 0x3818;
    pub const TXDCTL: usize = 0x3828;
    /// How much the ring may ask of the memory at a time.
    pub const TARC0: usize = 0x3840;
    /// Frames the adapter had no room for; reading clears the count.
    pub const MPC: usize = 0x4010;
    /// What the adapter looks for inside the frames it receives.
    pub const RFCTL: usize = 0x5008;
    /// The table of group addresses to take: see [`super::Family::groups`].
    pub const MTA: usize = 0x5200;
    /// The adapter's own address: its first four bytes, and its last two
    /// with [`super::RAH_VALID`].
    pub const RAL0: usize = 0x5400;
    pub const RAH0: usize = 0x5404;
    /// Two registers with switches that chipsets have for their own faults.
    pub const FEXTNVM11: usize = 0x5BBC;
    pub const FFLT_DBG: usize = 0x5F04;
    /// The registers end before this.
    pub const END: usize = 0x6000;

    /// What the log says of an adapter that could not be started: the
    /// registers that show how far it came, with their names.
    pub const TOLD: [(&str, usize); 7] = [
        ("CTRL", CTRL),
        ("STATUS", STATUS),
        ("RCTL", RCTL),
        ("TCTL", TCTL),
        ("RAL0", RAL0),
        ("RAH0", RAH0),
        ("EERD", EERD),
    ];
}

/// Bits of `CTRL`.
pub mod ctrl {
    /// Full duplex.
    pub const FD: u32 = 1 << 0;
    /// Link reset.
    pub const LRST: u32 = 1 << 3;
    /// Take the speed the link partner offers.
    pub const ASDE: u32 = 1 << 5;
    /// Set link up.
    pub const SLU: u32 = 1 << 6;
    /// Invert the "loss of signal" input.
    pub const ILOS: u32 = 1 << 7;
    /// Take the speed and the duplex that stand in this register, whatever
    /// the link partner offers.
    pub const FRCSPD: u32 = 1 << 11;
    pub const FRCDPX: u32 = 1 << 12;
    /// Reset the adapter. Clears itself.
    pub const RST: u32 = 1 << 26;
    /// Take the VLAN tag out of frames.
    pub const VME: u32 = 1 << 30;
    /// Reset the PHY.
    pub const PHY_RST: u32 = 1 << 31;
}

/// Bits of `STATUS`.
pub mod status {
    pub const FULL_DUPLEX: u32 = 1 << 0;
    pub const LINK_UP: u32 = 1 << 1;
    pub const SPEED_SHIFT: u32 = 6;
    pub const SPEED_MASK: u32 = 3;
}

/// The causes of an interrupt: the bits of `ICR`, `ICS`, `IMS` and `IMC`.
pub mod cause {
    /// The link has come up or gone down.
    pub const LINK: u32 = 1 << 2;
    /// The descriptors for frames that come in are running short.
    pub const RECEIVE_LOW: u32 = 1 << 4;
    /// A frame found no descriptor.
    pub const RECEIVE_OVERRUN: u32 = 1 << 6;
    /// Frames have come in.
    pub const RECEIVED: u32 = 1 << 7;
    /// What the driver is to hear of. That a frame has been sent is not among
    /// it: the ring is looked at when there is something else to send.
    pub const WANTED: u32 = LINK | RECEIVE_LOW | RECEIVE_OVERRUN | RECEIVED;
    /// 82574L with a table of messages: that of the receive ring and that of
    /// all other causes. The causes above count there only by way of these.
    pub const BY_TABLE: u32 = 1 << 20 | 1 << 24;
}

/// What `ITR` is set to: 50 microseconds between two interrupts. Under a
/// stream of frames one interrupt then speaks for many.
pub const INTERRUPT_GAP: u32 = 50_000 / 256;

/// What `IVAR` is set to: the first entry of the table for the receive ring
/// (bits 0 to 3), the transmit ring (8 to 11) and all else (16 to 19). The
/// highest bit of each says that the rest of them counts.
pub const IVAR_ALL_FIRST: u32 = 1 << 3 | 1 << 11 | 1 << 19;

/// Bits of `RCTL`.
pub mod rctl {
    /// Receive.
    pub const EN: u32 = 1 << 1;
    /// Take frames to every group of machines.
    pub const MPE: u32 = 1 << 4;
    /// Take frames to everybody.
    pub const BAM: u32 = 1 << 15;
    /// Leave the checksum at the end of a frame out.
    pub const SECRC: u32 = 1 << 26;
    // Buffers of 2048 bytes are what the size bits say when they are zero.

    /// The same settings, with the frames to groups or without them.
    pub const fn with_groups(held: u32, on: bool) -> u32 {
        if on { held | MPE } else { held & !MPE }
    }
}

/// Bits of `TCTL`.
pub mod tctl {
    /// Transmit.
    pub const EN: u32 = 1 << 1;
    /// Fill short frames up to the least a frame can be.
    pub const PSP: u32 = 1 << 3;
    /// How often a frame is tried again after a collision: 15 times.
    pub const COLLISION_THRESHOLD: u32 = 0x0F << 4;
    /// The collision distance for full duplex: 64 byte times.
    pub const COLLISION_DISTANCE: u32 = 0x40 << 12;
    /// All the bits of those two.
    const COLLISION_MASK: u32 = 0xFF << 4 | 0x3FF << 12;

    /// What is written to send, by what the reset has left: the later
    /// models have bits in it that have to stay as they are.
    pub const fn on(left: u32) -> u32 {
        left & !COLLISION_MASK | EN | PSP | COLLISION_THRESHOLD | COLLISION_DISTANCE
    }
}

/// An adapter that reads the headers of IPv6 in what it receives can be
/// stopped from receiving by a malformed one, which anybody on the cable
/// can send. The system reads them itself.
const LEAVE_IPV6_ALONE: Change = Change::set(reg::RFCTL, 3 << 16);
/// The adapter in a chipset looks for NFS in what it receives, which can
/// spoil a descriptor. Nobody here has asked for it.
const LEAVE_NFS_ALONE: Change = Change::set(reg::RFCTL, 3 << 6);
/// Without this bit an I219 stops for good, with everything between it and
/// the memory, at the next reset after it was used.
const NO_HANG_AT_RESET: Change = Change::set(reg::FEXTNVM11, 1 << 13);
/// The chipsets for Skylake can send a frame other than it was written, and
/// can stop sending. They may ask the memory for two things at a time and
/// not for three, and have to fetch in larger pieces.
const FETCH_LARGER: Change = Change::set(reg::IOSFPC, 1 << 16);
const ASK_FOR_TWO: Change = Change::field(reg::TARC0, 3 << 28, 2 << 28);
/// Since Tiger Lake the clock of the part that writes frames to the memory
/// is stopped too early unless this bit is set, and frames get lost.
const KEEP_THE_CLOCK: Change = Change::set(reg::FFLT_DBG, 1 << 12);
/// A bit that has to be set in every model on PCI Express: the adapter counts
/// the descriptors it still has to send.
const COUNT_DESCRIPTORS: Change = Change::set(reg::TXDCTL, 1 << 22);
/// The two rings are in use.
const SEND_RING_ON: Change = Change::set(reg::TXDCTL, 1 << 25);
const RECEIVE_RING_ON: Change = Change::set(reg::RXDCTL, 1 << 25);

/// An I219 that is reset with something left in its rings can stop for good, so
/// that only the reset of the whole computer brings it back. This register of
/// its configuration space (16 bits) says with the bit after it that the rings
/// have to be emptied first.
pub const RING_STATUS: u8 = 0xE4;
pub const RINGS_NOT_EMPTY: u16 = 1 << 8;

/// What is put into the transmit ring to empty it: a piece of a frame whose end
/// never comes, so that nothing goes out. The adapter reads all descriptors
/// before it, and then what the piece is made of, which can be anything it may
/// read: the ring itself, which begins at `ring` and is longer than this.
pub fn piece_without_end(ring: u64) -> Descriptor {
    const LENGTH: u16 = 512;
    let mut descriptor = [0u8; DESCRIPTOR_BYTES];
    descriptor[..8].copy_from_slice(&ring.to_le_bytes());
    descriptor[8..10].copy_from_slice(&LENGTH.to_le_bytes());
    descriptor[11] = TX_INSERT_CHECKSUM;
    descriptor
}

/// What `RXDCTL` is set to, to empty the receive ring, by what stands there: 31
/// descriptors are fetched ahead and one is kept back, counted in descriptors.
pub const fn fetch_ahead(left: u32) -> u32 {
    const COUNTS: u32 = 0x3FFF;
    const IN_DESCRIPTORS: u32 = 1 << 24;
    left & !COUNTS | 31 | 1 << 8 | IN_DESCRIPTORS
}

impl Family {
    /// Whether the adapter is a part of the chipset.
    const fn is_in_chipset(self) -> bool {
        !matches!(self, Family::Pci | Family::Express)
    }

    /// Whether the adapter can be had to interrupt by message (MSI): all but
    /// those for the old PCI bus. One in a chipset does not say that it is a
    /// device of PCI Express, for there is no bus between it and the chipset,
    /// so its place among the devices does not tell.
    pub const fn interrupts_by_message(self) -> bool {
        !matches!(self, Family::Pci)
    }

    /// Whether the rings of the adapter may have to be emptied before a reset
    /// ([`RING_STATUS`]).
    pub const fn hangs_with_full_rings(self) -> bool {
        matches!(self, Family::Skylake | Family::CannonLake | Family::TigerLake)
    }

    /// How the EEPROM is read. A chipset has none for its adapter: the
    /// address is in the flash memory of the board, and the reset loads it.
    pub const fn eeprom(self) -> Option<Eeprom> {
        match self {
            Family::Pci => Some(Eeprom::Classic),
            Family::Express => Some(Eeprom::Compact),
            _ => None,
        }
    }

    /// How long the adapter needs around a reset, in milliseconds: before
    /// it, to end what it is doing on the bus, and after it, until a
    /// register may be touched again. An adapter in a chipset that is asked
    /// too early takes the computer down with it.
    pub const fn reset_pauses_ms(self) -> (u64, u64) {
        match self {
            // The manual only asks for a pause after it.
            Family::Pci => (0, 2),
            _ => (10, 25),
        }
    }

    /// How many registers the table of group addresses has.
    pub const fn groups(self) -> usize {
        if self.is_in_chipset() { 32 } else { 128 }
    }

    /// The gaps between frames, where the reset leaves others than a cable
    /// of copper needs.
    pub const fn gaps(self) -> Option<u32> {
        match self {
            Family::Pci => Some(TIPG_COPPER),
            _ => None,
        }
    }

    /// `CTRL` for a link that is up at the speed the other end offers, by
    /// what the reset has left in it. The adapter in a chipset is told the
    /// speed by the chip beside it and does not look for it itself.
    pub const fn control(self, left: u32) -> u32 {
        const NEVER: u32 = ctrl::LRST | ctrl::ILOS | ctrl::FRCSPD | ctrl::FRCDPX | ctrl::PHY_RST | ctrl::VME;
        let find_speed = if self.is_in_chipset() { 0 } else { ctrl::ASDE };
        (left | ctrl::SLU | find_speed) & !NEVER
    }

    /// What has to be changed because of faults of the adapter: before every
    /// reset, and after it, before the rings are set up.
    pub const fn faults(self) -> &'static [Change] {
        match self {
            Family::Pci => &[],
            Family::Express => &[LEAVE_IPV6_ALONE],
            Family::Chipset => &[LEAVE_NFS_ALONE],
            Family::Skylake => &[NO_HANG_AT_RESET, LEAVE_NFS_ALONE, FETCH_LARGER, ASK_FOR_TWO],
            Family::CannonLake => &[NO_HANG_AT_RESET, LEAVE_NFS_ALONE],
            Family::TigerLake => &[NO_HANG_AT_RESET, LEAVE_NFS_ALONE, KEEP_THE_CLOCK],
        }
    }

    /// What has to be changed once the rings have their places.
    pub const fn rings(self) -> &'static [Change] {
        match self {
            Family::Pci => &[],
            Family::Express => &[COUNT_DESCRIPTORS],
            _ => &[COUNT_DESCRIPTORS, SEND_RING_ON, RECEIVE_RING_ON],
        }
    }
}

/// The gaps between frames, as the manual of the 8254x gives them for copper.
pub const TIPG_COPPER: u32 = 10 | (8 << 10) | (6 << 20);

/// The bit of `RAH0` that says the address in it is to be used.
pub const RAH_VALID: u32 = 1 << 31;

/// The link as `STATUS` tells it: up or not, megabits a second, full
/// duplex or not.
pub fn link(status_register: u32) -> (bool, u32, bool) {
    let up = status_register & status::LINK_UP != 0;
    let speed = match (status_register >> status::SPEED_SHIFT) & status::SPEED_MASK {
        0 => 10,
        1 => 100,
        _ => 1000,
    };
    (up, speed, status_register & status::FULL_DUPLEX != 0)
}

/// The adapter's address from the two registers that hold it; `None` if
/// they are not marked as holding one.
pub fn mac_from_registers(low: u32, high: u32) -> Option<[u8; 6]> {
    if high & RAH_VALID == 0 {
        return None;
    }
    let low = low.to_le_bytes();
    let high = high.to_le_bytes();
    Some([low[0], low[1], low[2], low[3], high[0], high[1]])
}

/// The two registers for an address.
pub fn mac_to_registers(mac: [u8; 6]) -> (u32, u32) {
    (
        u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]),
        u32::from_le_bytes([mac[4], mac[5], 0, 0]) | RAH_VALID,
    )
}

/// The adapter's address from the first three words of its EEPROM.
pub fn mac_from_eeprom(words: [u16; 3]) -> [u8; 6] {
    let [a, b, c] = words.map(u16::to_le_bytes);
    [a[0], a[1], b[0], b[1], c[0], c[1]]
}

impl Eeprom {
    /// What is written to `EERD` to read word `index`.
    pub fn read_command(self, index: u8) -> u32 {
        match self {
            Eeprom::Classic => 1 | (index as u32) << 8,
            Eeprom::Compact => 1 | (index as u32) << 2,
        }
    }

    /// The word, once `EERD` says the read is done.
    pub fn read_result(self, register: u32) -> Option<u16> {
        let done = match self {
            Eeprom::Classic => 1 << 4,
            Eeprom::Compact => 1 << 1,
        };
        (register & done != 0).then_some((register >> 16) as u16)
    }
}

/// A ring's length in bytes has to be a multiple of this.
pub const RING_STEP_BYTES: usize = 128;

/// The form of descriptors that the whole family takes: the one its first
/// models had, which Intel calls "legacy".
pub struct Legacy;

/// Where the status byte is, in the descriptors of both rings.
const STATUS_OFFSET: usize = 12;
/// Receive: the adapter has put a frame into the buffer, and the frame ends
/// in this buffer.
const RX_DONE: u8 = 1 << 0;
const RX_END_OF_PACKET: u8 = 1 << 1;
/// Transmit: the adapter has sent the frame.
const TX_DONE: u8 = 1 << 0;
/// Commands of a transmit descriptor: the frame ends here, add the
/// checksum of the frame, and say when it is sent.
const TX_END_OF_PACKET: u8 = 1 << 0;
const TX_INSERT_CHECKSUM: u8 = 1 << 1;
const TX_REPORT_STATUS: u8 = 1 << 3;

impl Descriptors for Legacy {
    const MARK_OFFSET: usize = STATUS_OFFSET;
    const MARK: u8 = RX_DONE;

    fn empty(buffer: u64) -> Descriptor {
        let mut descriptor = [0u8; DESCRIPTOR_BYTES];
        descriptor[..8].copy_from_slice(&buffer.to_le_bytes());
        descriptor
    }

    fn received(descriptor: &Descriptor) -> Option<Received> {
        let status = descriptor[STATUS_OFFSET];
        if status & RX_DONE == 0 {
            return None;
        }
        Some(Received {
            length: u16::from_le_bytes([descriptor[8], descriptor[9]]) as usize,
            whole: status & RX_END_OF_PACKET != 0,
            damaged: descriptor[13] != 0,
        })
    }

    fn frame(buffer: u64, length: usize) -> Descriptor {
        let mut descriptor = [0u8; DESCRIPTOR_BYTES];
        descriptor[..8].copy_from_slice(&buffer.to_le_bytes());
        descriptor[8..10].copy_from_slice(&(length as u16).to_le_bytes());
        descriptor[11] = TX_END_OF_PACKET | TX_INSERT_CHECKSUM | TX_REPORT_STATUS;
        descriptor
    }

    fn idle() -> Descriptor {
        let mut descriptor = [0u8; DESCRIPTOR_BYTES];
        descriptor[STATUS_OFFSET] = TX_DONE;
        descriptor
    }

    fn is_sent(descriptor: &Descriptor) -> bool {
        descriptor[STATUS_OFFSET] & TX_DONE != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_model_is_in_the_table_twice() {
        for (index, model) in MODELS.iter().enumerate() {
            assert!(MODELS[..index].iter().all(|other| other.device_id != model.device_id), "{:04x}", model.device_id);
            // Programs are told the name in a field of 48 bytes.
            assert!(model.name.starts_with("Intel ") && model.name.len() <= 48, "{}", model.name);
        }
    }

    #[test]
    fn frames_to_groups_change_nothing_else() {
        let held = rctl::EN | rctl::BAM | rctl::SECRC;
        assert_eq!((rctl::with_groups(held, true), rctl::with_groups(held | rctl::MPE, false)), (0x0400_8012, held));
    }

    #[test]
    fn only_what_was_run_counts_as_tried() {
        let tried: Vec<u16> = MODELS.iter().filter(|model| model.tried).map(|model| model.device_id).collect();
        assert_eq!(tried, [0x100E, 0x100F, 0x10D3]);
    }

    #[test]
    fn the_adapters_on_the_boards_of_pcs_are_known() {
        for (device_id, name, family) in [
            (0x105E, "Intel 82571EB Gigabit Ethernet", Family::Express),
            (0x1502, "Intel 82579LM Gigabit Ethernet", Family::Chipset),
            (0x153B, "Intel I217-V Gigabit Ethernet", Family::Chipset),
            (0x15A2, "Intel I218-LM Gigabit Ethernet", Family::Chipset),
            (0x15B8, "Intel I219-V Gigabit Ethernet", Family::Skylake),
            (0x0D55, "Intel I219-V Gigabit Ethernet", Family::Skylake),
            (0x15BB, "Intel I219-LM Gigabit Ethernet", Family::CannonLake),
            (0x15FC, "Intel I219-V Gigabit Ethernet", Family::TigerLake),
            (0x57BA, "Intel I219-V Gigabit Ethernet", Family::TigerLake),
        ] {
            let model = model(VENDOR_INTEL, device_id).unwrap();
            assert_eq!((model.name, model.family, model.tried), (name, family, false));
        }
        // An 82571EB with a socket for glass fibre, an 82576 and an I210,
        // which take other descriptors.
        for other in [0x105F, 0x10C9, 0x1533] {
            assert_eq!(model(VENDOR_INTEL, other), None);
        }
    }

    #[test]
    fn the_control_register_of_each_family() {
        // What QEMU's 82540EM has after its reset: the link up already.
        assert_eq!(Family::Pci.control(0x0014_0240), 0x0014_0260);
        // A speed that was forced is not, and nothing is reset or inverted.
        let wrong = ctrl::FRCSPD | ctrl::FRCDPX | ctrl::PHY_RST | ctrl::LRST | ctrl::ILOS | ctrl::VME;
        assert_eq!(Family::Express.control(wrong | ctrl::FD), ctrl::FD | ctrl::SLU | ctrl::ASDE);
        // In a chipset the bits for the chip beside it stay as they are.
        assert_eq!(Family::Chipset.control(wrong | 3 << 16), 3 << 16 | ctrl::SLU);
        assert_eq!(Family::Skylake.control(0), ctrl::SLU);
    }

    #[test]
    fn what_the_families_have_that_is_their_own() {
        let all = [
            Family::Pci,
            Family::Express,
            Family::Chipset,
            Family::Skylake,
            Family::CannonLake,
            Family::TigerLake,
        ];
        assert_eq!(all.map(Family::eeprom)[..3], [Some(Eeprom::Classic), Some(Eeprom::Compact), None]);
        assert_eq!(all.map(Family::groups), [128, 128, 32, 32, 32, 32]);
        assert_eq!(all.map(Family::interrupts_by_message), [false, true, true, true, true, true]);
        assert_eq!(all.map(Family::hangs_with_full_rings), [false, false, false, true, true, true]);
        assert_eq!(all.map(|family| family.gaps().is_some()), [true, false, false, false, false, false]);
        assert_eq!(all.map(|family| family.faults().len()), [0, 1, 1, 4, 2, 3]);
        for family in all {
            for change in family.faults().iter().chain(family.rings()) {
                assert!(change.register.is_multiple_of(4) && change.register + 4 <= reg::END);
            }
            // Every I219 gets the bit that keeps it from hanging, and no
            // other adapter does.
            let is_i219 = matches!(family, Family::Skylake | Family::CannonLake | Family::TigerLake);
            assert_eq!(family.faults().contains(&NO_HANG_AT_RESET), is_i219);
            // An adapter on PCI Express does not look into frames. The bit
            // for descriptors of another kind stays off.
            let looks = family.faults().iter().filter(|change| change.register == reg::RFCTL);
            let left_out = looks.fold(0, |value, change| change.of(value));
            assert_eq!(left_out, if family.is_in_chipset() { 0xC0 } else if family == Family::Express { 0x3_0000 } else { 0 });
        }
    }

    #[test]
    fn a_change_leaves_the_other_bits_alone() {
        // Three requests at a time become two.
        assert_eq!(ASK_FOR_TWO.of(0x3780_0403), 0x2780_0403);
        assert_eq!(ASK_FOR_TWO.of(0x0000_0403), 0x2000_0403);
        assert_eq!(NO_HANG_AT_RESET.of(0x0000_0101), 0x0000_2101);
        // The register for sending, where the reset leaves two bits set.
        assert_eq!(tctl::on(0), 0x0004_00FA);
        assert_eq!(tctl::on(0x3000_0000 | 0x3F_FFF0), 0x3004_00FA);
    }

    #[test]
    fn what_empties_the_rings_of_an_i219() {
        let piece = piece_without_end(0x0000_0001_2345_6000);
        assert_eq!(piece, [0x00, 0x60, 0x45, 0x23, 0x01, 0, 0, 0, 0x00, 0x02, 0, 0x02, 0, 0, 0, 0]);
        assert!(!Legacy::is_sent(&piece));
        // The bits that turn the ring on stay.
        assert_eq!(fetch_ahead(0x0203_3F3F), 0x0303_011F);
    }

    #[test]
    fn the_three_adapters_of_the_virtual_machines_are_known() {
        assert_eq!(model(0x8086, 0x100E).unwrap().name, "Intel 82540EM Gigabit Ethernet");
        assert_eq!(model(0x8086, 0x100F).unwrap().name, "Intel 82545EM Gigabit Ethernet");
        assert_eq!(model(0x8086, 0x10D3).unwrap().family, Family::Express);
        // A Realtek, a virtio adapter, and an Intel device that is none.
        assert_eq!(model(0x10EC, 0x8139), None);
        assert_eq!(model(0x1AF4, 0x1000), None);
        assert_eq!(model(0x8086, 0x2922), None);
        // An adapter of another vendor with the same device number.
        assert_eq!(model(0x10EC, 0x100E), None);
    }

    #[test]
    fn the_link_as_the_status_register_tells_it() {
        // What QEMU's adapter says with a cable: up, full duplex, 1000.
        assert_eq!(link(0x8008_0783), (true, 1000, true));
        assert_eq!(link(0x8008_0781), (false, 1000, true));
        assert_eq!(link(status::LINK_UP), (true, 10, false));
        assert_eq!(link(status::LINK_UP | 1 << 6 | status::FULL_DUPLEX), (true, 100, true));
        assert_eq!(link(status::LINK_UP | 3 << 6), (true, 1000, false));
    }

    #[test]
    fn the_address_in_its_registers_and_in_the_eeprom() {
        let mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
        let (low, high) = mac_to_registers(mac);
        assert_eq!((low, high), (0x1200_5452, 0x8000_5634));
        assert_eq!(mac_from_registers(low, high), Some(mac));
        assert_eq!(mac_from_registers(low, high & !RAH_VALID), None);
        assert_eq!(mac_from_eeprom([0x5452, 0x1200, 0x5634]), mac);
    }

    #[test]
    fn reading_the_eeprom() {
        assert_eq!(Eeprom::Classic.read_command(2), 0x0201);
        assert_eq!(Eeprom::Compact.read_command(2), 0x0009);
        assert_eq!(Eeprom::Classic.read_result(0x5634_0010), Some(0x5634));
        assert_eq!(Eeprom::Classic.read_result(0x5634_0002), None);
        assert_eq!(Eeprom::Compact.read_result(0x5634_0002), Some(0x5634));
        assert_eq!(Eeprom::Compact.read_result(0x5634_0010), None);
    }

    #[test]
    fn receive_descriptors() {
        let mut descriptor = Legacy::empty(0x0000_0001_2345_6000);
        assert_eq!(descriptor[..8], [0x00, 0x60, 0x45, 0x23, 0x01, 0, 0, 0]);
        assert_eq!(Legacy::received(&descriptor), None);
        // The adapter writes the length, and "done" with "end of packet".
        descriptor[8..10].copy_from_slice(&342u16.to_le_bytes());
        descriptor[STATUS_OFFSET] = RX_DONE | RX_END_OF_PACKET;
        assert_eq!(
            Legacy::received(&descriptor),
            Some(Received {
                length: 342,
                whole: true,
                damaged: false
            })
        );
        descriptor[STATUS_OFFSET] = RX_DONE;
        descriptor[13] = 1;
        assert_eq!(
            Legacy::received(&descriptor),
            Some(Received {
                length: 342,
                whole: false,
                damaged: true
            })
        );
    }

    #[test]
    fn transmit_descriptors() {
        let descriptor = Legacy::frame(0x7654_3000, 60);
        assert_eq!(descriptor[..8], [0x00, 0x30, 0x54, 0x76, 0, 0, 0, 0]);
        assert_eq!(descriptor[8..10], [60, 0]);
        assert_eq!(descriptor[11], 0x0B, "end of packet, checksum, report");
        assert!(!Legacy::is_sent(&descriptor));
        assert!(Legacy::is_sent(&Legacy::idle()));
    }

    #[test]
    fn rings_of_64_descriptors_have_a_length_the_adapter_takes() {
        assert_eq!((64 * DESCRIPTOR_BYTES) % RING_STEP_BYTES, 0);
        assert_eq!(reg::MTA + Family::Express.groups() * 4, reg::RAL0);
        const { assert!(reg::RAH0 + 4 <= reg::END) };
        const { assert!(adapter::MAX_FRAME <= 2048) };
    }
}
