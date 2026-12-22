//! The Intel "e1000" family of Ethernet adapters: which devices belong to
//! it, their registers, and the descriptors the adapter and its driver
//! hand frames over with.
//!
//! The family is what virtual machines offer: QEMU's `e1000` is an
//! 82540EM, VMware's `e1000` an 82545EM, and `e1000e` in both an 82574L.
//! All three take the same registers for what DuffOS does and the same
//! ("legacy") descriptors; they differ in how the little memory with the
//! adapter's address (the EEPROM) is read.

/// The vendor all of them have.
pub const VENDOR_INTEL: u16 = 0x8086;

/// How the adapter's little memory is read through the register `EERD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eeprom {
    /// The 8254x: the word's number from bit 8, "done" in bit 4.
    Classic,
    /// The 82574: the word's number from bit 2, "done" in bit 1.
    Compact,
}

/// One kind of adapter the driver knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub device_id: u16,
    /// What the adapter is called.
    pub name: &'static str,
    pub eeprom: Eeprom,
    /// Somebody has run the driver with one, be it one that a virtual
    /// machine makes up. The log says so of a model it is not true of.
    pub tried: bool,
}

/// The adapters the driver knows.
pub const MODELS: [Model; 3] = [
    Model {
        device_id: 0x100E,
        name: "Intel 82540EM Gigabit Ethernet",
        eeprom: Eeprom::Classic,
        tried: true,
    },
    Model {
        device_id: 0x100F,
        name: "Intel 82545EM Gigabit Ethernet",
        eeprom: Eeprom::Classic,
        tried: true,
    },
    Model {
        device_id: 0x10D3,
        name: "Intel 82574L Gigabit Ethernet",
        eeprom: Eeprom::Compact,
        tried: true,
    },
];

/// The model with these numbers, if the driver knows it.
pub fn model(vendor_id: u16, device_id: u16) -> Option<&'static Model> {
    if vendor_id != VENDOR_INTEL {
        return None;
    }
    MODELS.iter().find(|model| model.device_id == device_id)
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
    /// The receive ring: its address (low and high half), its length in
    /// bytes, and the two places in it: `RDH` is where the adapter writes
    /// next, `RDT` is the first descriptor it may not use.
    pub const RDBAL: usize = 0x2800;
    pub const RDBAH: usize = 0x2804;
    pub const RDLEN: usize = 0x2808;
    pub const RDH: usize = 0x2810;
    pub const RDT: usize = 0x2818;
    /// The transmit ring, likewise: `TDH` is what the adapter sends next,
    /// `TDT` the first descriptor that is not ready.
    pub const TDBAL: usize = 0x3800;
    pub const TDBAH: usize = 0x3804;
    pub const TDLEN: usize = 0x3808;
    pub const TDH: usize = 0x3810;
    pub const TDT: usize = 0x3818;
    /// Frames the adapter had no room for; reading clears the count.
    pub const MPC: usize = 0x4010;
    /// The table of group addresses to take: 128 registers.
    pub const MTA: usize = 0x5200;
    pub const MTA_ENTRIES: usize = 128;
    /// The adapter's own address: its first four bytes, and its last two
    /// with [`super::RAH_VALID`].
    pub const RAL0: usize = 0x5400;
    pub const RAH0: usize = 0x5404;
    /// The registers end before this.
    pub const END: usize = 0x5800;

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
    /// Take frames to everybody.
    pub const BAM: u32 = 1 << 15;
    /// Leave the checksum at the end of a frame out.
    pub const SECRC: u32 = 1 << 26;
    // Buffers of 2048 bytes are what the size bits say when they are zero.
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
}

/// The gaps between frames, as the manual gives them for copper.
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

/// The size of a descriptor of either ring, in bytes.
pub const DESCRIPTOR_BYTES: usize = 16;
/// A ring's length in bytes has to be a multiple of this.
pub const RING_STEP_BYTES: usize = 128;
/// The least an Ethernet frame can be without its checksum; a shorter one
/// is filled up with zeros.
pub const MIN_FRAME: usize = 60;
/// The most an Ethernet frame can be without its checksum.
pub const MAX_FRAME: usize = 1514;

/// Where in a receive descriptor its status byte is.
pub const RX_STATUS_OFFSET: usize = 12;
/// The adapter has put a frame into the descriptor's buffer.
pub const RX_DONE: u8 = 1 << 0;
/// The frame ends in this buffer.
pub const RX_END_OF_PACKET: u8 = 1 << 1;

/// A receive descriptor that names its buffer and holds nothing yet.
pub fn rx_descriptor(buffer: u64) -> [u8; DESCRIPTOR_BYTES] {
    let mut descriptor = [0u8; DESCRIPTOR_BYTES];
    descriptor[..8].copy_from_slice(&buffer.to_le_bytes());
    descriptor
}

/// What the adapter wrote into a receive descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    /// How many bytes it put into the buffer.
    pub length: usize,
    /// The whole frame is in this one buffer.
    pub whole: bool,
    /// The adapter found the frame damaged.
    pub damaged: bool,
}

/// What the adapter has put into a receive buffer; `None` while there is
/// nothing. `read` copies the descriptor of that buffer out of the ring.
///
/// The adapter may be writing the descriptor while it is being copied: the
/// copy can then say that a frame is there, and give the length from before.
/// What counts is therefore read once more, after the status has said that
/// the frame is there.
pub fn rx_take(mut read: impl FnMut() -> [u8; DESCRIPTOR_BYTES]) -> Option<Received> {
    rx_result(&read())?;
    rx_result(&read())
}

/// Reads a receive descriptor; `None` while the adapter has not filled it.
fn rx_result(descriptor: &[u8; DESCRIPTOR_BYTES]) -> Option<Received> {
    let status = descriptor[RX_STATUS_OFFSET];
    if status & RX_DONE == 0 {
        return None;
    }
    Some(Received {
        length: u16::from_le_bytes([descriptor[8], descriptor[9]]) as usize,
        whole: status & RX_END_OF_PACKET != 0,
        damaged: descriptor[13] != 0,
    })
}

/// Where in a transmit descriptor its status byte is.
pub const TX_STATUS_OFFSET: usize = 12;
/// The adapter has sent the frame of this descriptor.
pub const TX_DONE: u8 = 1 << 0;
/// Commands of a transmit descriptor: the frame ends here, add the
/// checksum of the frame, and say when it is sent.
const TX_END_OF_PACKET: u8 = 1 << 0;
const TX_INSERT_CHECKSUM: u8 = 1 << 1;
const TX_REPORT_STATUS: u8 = 1 << 3;

/// A transmit descriptor for one whole frame of `length` bytes in `buffer`.
pub fn tx_descriptor(buffer: u64, length: usize) -> [u8; DESCRIPTOR_BYTES] {
    let mut descriptor = [0u8; DESCRIPTOR_BYTES];
    descriptor[..8].copy_from_slice(&buffer.to_le_bytes());
    descriptor[8..10].copy_from_slice(&(length as u16).to_le_bytes());
    descriptor[11] = TX_END_OF_PACKET | TX_INSERT_CHECKSUM | TX_REPORT_STATUS;
    descriptor
}

/// A transmit descriptor that was never used: it counts as sent.
pub fn tx_idle_descriptor() -> [u8; DESCRIPTOR_BYTES] {
    let mut descriptor = [0u8; DESCRIPTOR_BYTES];
    descriptor[TX_STATUS_OFFSET] = TX_DONE;
    descriptor
}

/// Whether the frame of a transmit descriptor is out, so that the
/// descriptor and its buffer can be used again.
pub fn tx_is_done(descriptor: &[u8; DESCRIPTOR_BYTES]) -> bool {
    descriptor[TX_STATUS_OFFSET] & TX_DONE != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_adapters_of_the_virtual_machines_are_known() {
        assert_eq!(model(0x8086, 0x100E).unwrap().name, "Intel 82540EM Gigabit Ethernet");
        assert_eq!(model(0x8086, 0x100F).unwrap().name, "Intel 82545EM Gigabit Ethernet");
        assert_eq!(model(0x8086, 0x10D3).unwrap().eeprom, Eeprom::Compact);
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
        let mut descriptor = rx_descriptor(0x0000_0001_2345_6000);
        assert_eq!(descriptor[..8], [0x00, 0x60, 0x45, 0x23, 0x01, 0, 0, 0]);
        assert_eq!(rx_result(&descriptor), None);
        // The adapter writes the length, and "done" with "end of packet".
        descriptor[8..10].copy_from_slice(&342u16.to_le_bytes());
        descriptor[RX_STATUS_OFFSET] = RX_DONE | RX_END_OF_PACKET;
        assert_eq!(
            rx_result(&descriptor),
            Some(Received {
                length: 342,
                whole: true,
                damaged: false
            })
        );
        descriptor[RX_STATUS_OFFSET] = RX_DONE;
        descriptor[13] = 1;
        assert_eq!(
            rx_result(&descriptor),
            Some(Received {
                length: 342,
                whole: false,
                damaged: true
            })
        );
    }

    #[test]
    fn a_descriptor_that_is_written_while_it_is_copied_is_read_whole() {
        let empty = rx_descriptor(0x1000);
        assert_eq!(rx_take(|| empty), None);

        let mut written = empty;
        written[8..10].copy_from_slice(&342u16.to_le_bytes());
        written[RX_STATUS_OFFSET] = RX_DONE | RX_END_OF_PACKET;
        // The first copy began before the adapter wrote and ended after it.
        let mut torn = empty;
        torn[RX_STATUS_OFFSET] = written[RX_STATUS_OFFSET];
        let mut copies = [torn, written].into_iter();
        let received = rx_take(|| copies.next().unwrap());
        assert_eq!(received.map(|received| received.length), Some(342));
    }

    #[test]
    fn transmit_descriptors() {
        let descriptor = tx_descriptor(0x7654_3000, 60);
        assert_eq!(descriptor[..8], [0x00, 0x30, 0x54, 0x76, 0, 0, 0, 0]);
        assert_eq!(descriptor[8..10], [60, 0]);
        assert_eq!(descriptor[11], 0x0B, "end of packet, checksum, report");
        assert!(!tx_is_done(&descriptor));
        assert!(tx_is_done(&tx_idle_descriptor()));
    }

    #[test]
    fn rings_of_64_descriptors_have_a_length_the_adapter_takes() {
        assert_eq!((64 * DESCRIPTOR_BYTES) % RING_STEP_BYTES, 0);
        const { assert!(reg::MTA + reg::MTA_ENTRIES * 4 == reg::RAL0) };
        const { assert!(reg::RAH0 + 4 <= reg::END) };
        const { assert!(MAX_FRAME <= 2048) };
    }
}
