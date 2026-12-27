//! PCI configuration space: register layout, class names, BAR decoding, the
//! list of what a device can do besides (its capabilities), and which of its
//! registers have to be kept to put it back into the state it was in.
//!
//! What reads the configuration space is a closure here, which takes the
//! offset of a 32-bit register: the tests read recorded devices with it.

/// Offsets of the configuration registers DuffOS uses.
pub mod reg {
    pub const VENDOR_ID: u8 = 0x00;
    pub const DEVICE_ID: u8 = 0x02;
    pub const COMMAND: u8 = 0x04;
    pub const REVISION: u8 = 0x08;
    pub const PROG_IF: u8 = 0x09;
    pub const SUBCLASS: u8 = 0x0A;
    pub const CLASS: u8 = 0x0B;
    /// The register with [`HEADER_TYPE`] in it. Its lower half is the size of
    /// a line of the caches and the latency timer.
    pub const CACHE_LINE_SIZE: u8 = 0x0C;
    pub const HEADER_TYPE: u8 = 0x0E;
    pub const BAR0: u8 = 0x10;
    /// Only in the header of a PCI-to-PCI bridge.
    pub const SECONDARY_BUS: u8 = 0x19;
    /// Where the list of capabilities begins.
    pub const CAPABILITIES: u8 = 0x34;
    pub const INTERRUPT_LINE: u8 = 0x3C;
    pub const INTERRUPT_PIN: u8 = 0x3D;
}

/// Command register: respond to I/O port access.
pub const COMMAND_IO: u16 = 1 << 0;
/// Command register: respond to memory access.
pub const COMMAND_MEMORY: u16 = 1 << 1;
/// Command register: the device may start transfers itself (needed for DMA).
pub const COMMAND_BUS_MASTER: u16 = 1 << 2;
/// Command register: do not assert the legacy interrupt line.
pub const COMMAND_INTERRUPT_DISABLE: u16 = 1 << 10;

/// Header type bit: the device has more than one function.
pub const HEADER_MULTIFUNCTION: u8 = 0x80;
/// Header layout of a PCI-to-PCI bridge (after masking the bit above).
pub const HEADER_BRIDGE: u8 = 0x01;

/// Status register, as the upper half of the register at [`reg::COMMAND`]:
/// the device has a list of capabilities.
const STATUS_CAPABILITIES: u32 = 1 << (16 + 4);
/// Likewise: the device has something to interrupt for by its line, whether it may
/// pull it or not. Devices from before PCI 2.3 do not have the bit.
const STATUS_INTERRUPT: u32 = 1 << (16 + 3);

/// Class code of mass storage controllers.
pub const CLASS_STORAGE: u8 = 0x01;
/// Subclass of controllers that make one disk out of several.
pub const SUBCLASS_RAID: u8 = 0x04;
/// Subclass of Serial ATA controllers.
pub const SUBCLASS_SATA: u8 = 0x06;
/// Programming interface of a SATA controller in AHCI mode.
pub const PROG_IF_AHCI: u8 = 0x01;
/// Class code of serial bus controllers.
pub const CLASS_SERIAL_BUS: u8 = 0x0C;
/// Subclass of USB host controllers.
pub const SUBCLASS_USB: u8 = 0x03;
/// Programming interface of a USB host controller of the xHCI kind.
pub const PROG_IF_XHCI: u8 = 0x30;
/// Programming interface of a USB device controller, which is none for
/// devices to be plugged into.
pub const PROG_IF_USB_DEVICE: u8 = 0xFE;

/// Describes what a device is, from its class code.
pub fn class_name(class: u8, subclass: u8, prog_if: u8) -> &'static str {
    match (class, subclass, prog_if) {
        (0x00, _, _) => "Device without a class",
        (0x01, 0x00, _) => "SCSI controller",
        (0x01, 0x01, _) => "IDE controller",
        (0x01, 0x04, _) => "RAID controller",
        (0x01, 0x06, 0x01) => "SATA controller (AHCI)",
        (0x01, 0x06, _) => "SATA controller",
        (0x01, 0x07, _) => "SAS controller",
        (0x01, 0x08, 0x02) => "NVMe controller",
        (0x01, 0x08, _) => "Non-volatile memory controller",
        (0x01, _, _) => "Mass storage controller",
        (0x02, 0x00, _) => "Ethernet controller",
        (0x02, _, _) => "Network controller",
        (0x03, 0x00, _) => "VGA-compatible display controller",
        (0x03, _, _) => "Display controller",
        (0x04, 0x01, _) | (0x04, 0x03, _) => "Audio device",
        (0x04, _, _) => "Multimedia controller",
        (0x05, _, _) => "Memory controller",
        (0x06, 0x00, _) => "Host bridge",
        (0x06, 0x01, _) => "ISA bridge",
        (0x06, 0x04, _) => "PCI-to-PCI bridge",
        (0x06, 0x80, _) => "System bridge",
        (0x06, _, _) => "Bridge",
        (0x07, 0x00, _) => "Serial port controller",
        (0x07, _, _) => "Communication controller",
        (0x08, _, _) => "System peripheral",
        (0x09, _, _) => "Input device controller",
        (0x0C, 0x03, 0x00) => "USB controller (UHCI)",
        (0x0C, 0x03, 0x10) => "USB controller (OHCI)",
        (0x0C, 0x03, 0x20) => "USB controller (EHCI)",
        (0x0C, 0x03, 0x30) => "USB controller (xHCI)",
        (0x0C, 0x03, _) => "USB controller",
        (0x0C, 0x05, _) => "SMBus controller",
        (0x0C, _, _) => "Serial bus controller",
        (0x0D, _, _) => "Wireless controller",
        (0x10, _, _) => "Encryption controller",
        (0x11, _, _) => "Signal processing controller",
        (0xFF, _, _) => "Vendor-specific device",
        _ => "Unknown device",
    }
}

/// A decoded base address register: where a device's registers are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Memory {
        address: u64,
        size: u64,
        prefetchable: bool,
        /// The register is 64 bits wide and occupies two BAR slots.
        wide: bool,
    },
    Io {
        port: u32,
        size: u32,
    },
}

impl Bar {
    /// Whether the firmware has given it an address.
    pub fn has_address(&self) -> bool {
        match *self {
            Self::Memory { address, .. } => address != 0,
            Self::Io { port, .. } => port != 0,
        }
    }
}

/// Whether a BAR value belongs to a 64-bit memory BAR, whose upper half is
/// in the following BAR slot.
pub fn bar_is_wide(value: u32) -> bool {
    value & 0x1 == 0 && (value >> 1) & 0x3 == 0x2
}

/// Decodes a BAR.
///
/// `value` is what the register holds and `mask` what it reads back after
/// all ones were written to it. For a 64-bit BAR, `upper` holds the same
/// pair for the following slot. Returns `None` for a BAR that is not
/// implemented.
pub fn decode_bar(value: u32, mask: u32, upper: Option<(u32, u32)>) -> Option<Bar> {
    if value & 0x1 != 0 {
        let mask = mask & !0x3;
        if mask == 0 {
            return None;
        }
        // Devices may implement only the low 16 bits of an I/O BAR.
        let mask = if mask >> 16 == 0 { mask | 0xFFFF_0000 } else { mask };
        return Some(Bar::Io {
            port: value & !0x3,
            size: (!mask).wrapping_add(1),
        });
    }

    let wide = bar_is_wide(value);
    let (upper_value, upper_mask) = match (wide, upper) {
        (true, Some(pair)) => pair,
        (true, None) => return None,
        (false, _) => (0, u32::MAX),
    };
    let mask = (upper_mask as u64) << 32 | (mask & !0xF) as u64;
    if mask == 0 || mask == (u32::MAX as u64) << 32 {
        return None;
    }
    Some(Bar::Memory {
        address: (upper_value as u64) << 32 | (value & !0xF) as u64,
        size: (!mask).wrapping_add(1),
        prefetchable: value & 0x8 != 0,
        wide,
    })
}

/// The address of a memory BAR as it stands, without measuring the region,
/// for which the device would have to be deaf for a moment. `upper` is what
/// the following BAR slot holds; it counts for a 64-bit BAR only. `None` for
/// a BAR that is one for ports, or has no address.
pub fn bar_address(value: u32, upper: u32) -> Option<u64> {
    let upper = if bar_is_wide(value) { upper } else { 0 };
    let address = (upper as u64) << 32 | (value & !0xF) as u64;
    (value & 0x1 == 0 && address != 0).then_some(address)
}

/// What an entry of the list of capabilities is, by its first byte.
pub mod capability {
    /// The states of power.
    pub const POWER: u8 = 0x01;
    /// Interrupts by message.
    pub const MSI: u8 = 0x05;
    /// The device is one of PCI Express.
    pub const EXPRESS: u8 = 0x10;
    /// Interrupts by message, with a table of them in the memory of the device.
    pub const MSI_X: u8 = 0x11;
}

/// One entry of the list of capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability {
    pub id: u8,
    /// Where it begins; a multiple of 4.
    pub offset: u8,
}

/// The header takes the space before this; no capability can be in it.
const FIRST_CAPABILITY: u8 = 0x40;
/// Each entry takes 4 bytes at least, so there cannot be more. A list with
/// more goes round in a circle.
const MAX_CAPABILITIES: usize = (0x100 - FIRST_CAPABILITY as usize) / 4;
/// What is read where nobody answers.
const NOTHING: u8 = 0xFF;

/// The capabilities of the device, in the order of its list. A device that is
/// not there any more has none.
pub fn capabilities(read: impl Fn(u8) -> u32) -> impl Iterator<Item = Capability> {
    let has_list = read(reg::COMMAND) & STATUS_CAPABILITIES != 0 && matches!(header_type(&read), 0 | HEADER_BRIDGE);
    let mut next = if has_list { read(reg::CAPABILITIES) as u8 } else { 0 };
    let mut left = MAX_CAPABILITIES;
    core::iter::from_fn(move || {
        // The two low bits are kept for something else and mean nothing yet.
        let offset = next & !0x3;
        if offset < FIRST_CAPABILITY || left == 0 {
            return None;
        }
        left -= 1;
        let entry = read(offset);
        let id = entry as u8;
        next = (entry >> 8) as u8;
        (id != NOTHING).then_some(Capability { id, offset })
    })
}

fn header_type(read: impl Fn(u8) -> u32) -> u8 {
    (read(reg::CACHE_LINE_SIZE) >> 16) as u8 & !HEADER_MULTIFUNCTION
}

/// The pin that the device pulls when it interrupts by a line, 1 for `INTA#` to 4.
/// `None` if it never does.
pub fn interrupt_pin(read: impl Fn(u8) -> u32) -> Option<u8> {
    let pin = (read(reg::INTERRUPT_LINE) >> 8) as u8;
    (1..=4).contains(&pin).then_some(pin)
}

/// Whether the device pulls that line at this moment, by its own word.
pub fn pulls_line(read: impl Fn(u8) -> u32) -> bool {
    let state = read(reg::COMMAND);
    // One that is gone answers with nothing but ones, the second bit among them.
    state & STATUS_INTERRUPT != 0 && state & COMMAND_INTERRUPT_DISABLE as u32 == 0
}

/// What a device writes, and where, when it interrupts by message. To the
/// chipset it is a write to memory like any other; the address makes it an
/// interrupt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub address: u64,
    pub data: u32,
}

/// The message that raises `vector` on the processor whose local APIC has the
/// number `apic_id`, once for each time it is sent (Intel SDM, volume 3,
/// "Message Signalled Interrupts").
pub fn message(apic_id: u8, vector: u8) -> Message {
    Message {
        address: 0xFEE0_0000 | (apic_id as u64) << 12,
        data: vector as u32,
    }
}

/// The capability to interrupt by message (MSI): where its registers are. The
/// address of the message follows the first register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Msi {
    /// Where its first register is; the others are all in the configuration
    /// space as well.
    pub offset: u8,
    /// It takes an address above 4 GiB: there is a register for the upper half.
    pub wide: bool,
    /// Each message can be masked: there is a register for that.
    pub maskable: bool,
}

/// First register of [`Msi`]: the device interrupts by message.
pub const MSI_ENABLE: u32 = 1 << 16;
/// First register of [`Msi`]: how many different messages the device may send,
/// as a power of two.
pub const MSI_COUNT: u32 = 0b111 << 20;
/// First register of [`MsiX`]: the device interrupts by the messages of its
/// table.
pub const MSI_X_ENABLE: u32 = 1 << 31;
/// First register of [`MsiX`]: no message is sent, whatever the table says.
pub const MSI_X_MASK_ALL: u32 = 1 << 30;

impl Msi {
    /// The capability of the device to interrupt by message, if it has it.
    pub fn find(read: impl Fn(u8) -> u32) -> Option<Self> {
        let offset = capabilities(&read).find(|entry| entry.id == capability::MSI)?.offset;
        Self::decode(offset, read(offset))
    }

    fn decode(offset: u8, first: u32) -> Option<Self> {
        let msi = Self {
            offset,
            wide: first & 1 << (16 + 7) != 0,
            maskable: first & 1 << (16 + 8) != 0,
        };
        // What would run over the end is none.
        (offset as usize + msi.bytes() <= 0x100).then_some(msi)
    }

    /// How much space it takes. Behind the register that masks messages is one
    /// for those that wait for it.
    fn bytes(&self) -> usize {
        12 + if self.wide { 4 } else { 0 } + if self.maskable { 8 } else { 0 }
    }

    /// The register for the address of the message.
    pub fn address_offset(&self) -> u8 {
        self.offset + 4
    }

    /// The register for the upper half of the address.
    pub fn upper_address_offset(&self) -> Option<u8> {
        self.wide.then(|| self.offset + 8)
    }

    /// The register for the data of the message, in its lower half.
    pub fn data_offset(&self) -> u8 {
        self.offset + if self.wide { 12 } else { 8 }
    }

    /// The register that masks messages, one bit for each.
    pub fn mask_offset(&self) -> Option<u8> {
        self.maskable.then(|| self.data_offset() + 4)
    }
}

/// The capability to interrupt by message with a table (MSI-X): where the
/// table is, which has an entry for each of the messages of the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsiX {
    pub offset: u8,
    /// How many entries the table has.
    pub entries: u16,
    /// The BAR whose memory the table is in, and where in it.
    pub bar: u8,
    pub table: u32,
}

/// Size of an entry of the table: the address of the message in two
/// registers, its data, and a register with [`MSI_X_ENTRY_MASKED`].
pub const MSI_X_ENTRY_BYTES: usize = 16;
/// Last register of an entry: this message is not sent.
pub const MSI_X_ENTRY_MASKED: u32 = 1 << 0;

impl MsiX {
    /// The capability of the device to interrupt by message with a table, if
    /// it has it.
    pub fn find(read: impl Fn(u8) -> u32) -> Option<Self> {
        let offset = capabilities(&read).find(|entry| entry.id == capability::MSI_X)?.offset;
        let place = read(offset.checked_add(4)?);
        let bar = (place & 0x7) as u8;
        // There are six BARs.
        (bar < 6).then_some(Self {
            offset,
            entries: (read(offset) >> 16) as u16 % 0x800 + 1,
            bar,
            table: place & !0x7,
        })
    }
}

/// In the register that [`power_control`] finds: the state of the power of the
/// device, from 0 (it works) to 3 (it sleeps: nothing but its configuration space
/// answers, and it may have forgotten what was set there when it wakes).
pub const POWER_STATE: u32 = 0b11;
/// In the same register: the device keeps what was set in it while it sleeps. Without this
/// mark it begins anew when it wakes, and what is behind a bridge does so with it.
pub const KEEPS_ITSELF: u32 = 1 << 3;
/// How long it takes a device to wake. Until then it is not to be asked anything.
pub const WAKING_MS: u64 = 10;
/// How much longer one is waited for that takes its time.
pub const WAKING_PATIENCE_MS: u64 = 100;

/// So long nobody asks for a device behind a bridge that has begun anew, and in that time
/// a link comes up that can (PCI Express Base Specification, section 6.6.1).
pub const LINK_MS: u64 = 100;
/// After this at the latest a device behind a bridge answers.
pub const BEHIND_MS: u64 = 1_000;

/// Whether a port of PCI Express says that nothing is behind it: its slot is empty, or it has
/// none and its link is not up. If something is in the slot its link may still be on its way up. A
/// bridge that does not know says nothing, so this is `false` then.
pub fn has_nothing_behind(read: impl Fn(u8) -> u32) -> bool {
    /// In the registers for the link and the slot: the port can tell whether the link is up;
    /// it is; something is in the slot.
    const TELLS_LINK: u32 = 1 << 20;
    const LINK_IS_UP: u32 = 1 << 29;
    const SLOT_IS_FULL: u32 = 1 << 22;
    let Some(offset) = link_control_of_port(&read) else {
        return false;
    };
    let capability = offset - 0x10;
    if read(capability) & HAS_SLOT != 0 {
        return offset.checked_add(8).is_some_and(|slot| read(slot) & SLOT_IS_FULL == 0);
    }
    read(capability + 0x0C) & TELLS_LINK != 0 && read(offset) & LINK_IS_UP == 0
}

/// The register for the state of the power of the device, if it has any other
/// than on.
pub fn power_control(read: impl Fn(u8) -> u32) -> Option<u8> {
    capabilities(read).find(|entry| entry.id == capability::POWER)?.offset.checked_add(4)
}

/// What is written there for `state`, by what stands there.
pub const fn in_power_state(control: u32, state: u8) -> u32 {
    // The lower half without its highest bit: that is the mark that the device
    // has woken the computer, and a one would take it back.
    control & 0x7FFF & !POWER_STATE | state as u32 & POWER_STATE
}

/// The register that says how a device of PCI Express moves data. `None` for one that
/// is none.
pub fn device_control(read: impl Fn(u8) -> u32) -> Option<u8> {
    capabilities(read).find(|entry| entry.id == capability::EXPRESS)?.offset.checked_add(8)
}

/// What is written there so that every transfer sees what the processors have written and
/// is seen by them, by what stands there: a device that may say otherwise reads what is in
/// memory while the newest is still in a cache.
pub const fn seen_by_all(control: u32) -> u32 {
    const NO_SNOOP: u32 = 1 << 11;
    // In the upper half are marks that a one takes back.
    control & 0xFFFF & !NO_SNOOP
}

/// The register that says how a device of PCI Express handles its link: the
/// two wires each way between it and the chipset. `None` for one that is part
/// of the chipset, and has no link.
pub fn link_control(read: impl Fn(u8) -> u32) -> Option<u8> {
    link_control_if(read, has_link)
}

/// The same register of a bridge, if its link is that to the bus behind it: the
/// other end of the link of the device there. `None` for a bridge whose link is
/// the one it is reached by.
pub fn link_control_of_port(read: impl Fn(u8) -> u32) -> Option<u8> {
    link_control_if(read, is_port_down)
}

fn link_control_if(read: impl Fn(u8) -> u32, wanted: impl Fn(u32) -> bool) -> Option<u8> {
    let offset = capabilities(&read).find(|entry| entry.id == capability::EXPRESS)?.offset;
    if wanted(read(offset)) { offset.checked_add(0x10) } else { None }
}

/// What is written there so that the link does not sleep while there is nothing
/// to send (the states L0s and L1 of ASPM), nor its clock is stopped, by what
/// stands there.
pub const fn link_awake(control: u32) -> u32 {
    const MAY_SLEEP: u32 = 0b11;
    const CLOCK_MAY_STOP: u32 = 1 << 8;
    // In the upper half are marks that a one takes back.
    control & 0xFFFF & !(MAY_SLEEP | CLOCK_MAY_STOP)
}

/// In the first register of the capability: the port leads to a slot.
const HAS_SLOT: u32 = 1 << 24;

/// Whether a device of PCI Express has a link, by the first register of the
/// capability: end points, ports, and bridges to the older PCI; not what is part
/// of the chipset.
const fn has_link(first: u32) -> bool {
    matches!(first >> 20 & 0xF, 0 | 1 | 4..=8)
}

/// Whether a device of PCI Express is a port with a link to what is behind it,
/// by the same register: one of the chipset, one of a switch that leads away from
/// the chipset, and a bridge from the older PCI.
const fn is_port_down(first: u32) -> bool {
    matches!(first >> 20 & 0xF, 4 | 6 | 8)
}

/// A register of the configuration space that somebody has set and that is
/// gone when the device is reset or sleeps without power.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    pub offset: u8,
    /// The bits of it that were set. The others are written as zeros: they
    /// cannot be written, or a one would do something, such as take back a
    /// mark that the device has made.
    pub bits: u32,
}

const fn kept_at(offset: u8, bits: u32) -> Kept {
    Kept { offset, bits }
}

/// The header of a device: the BARs, the address of the ROM, and the place for
/// a note about the interrupt line.
const KEPT_OF_DEVICE: [Kept; 9] = [
    kept_at(reg::CACHE_LINE_SIZE, 0xFFFF),
    kept_at(0x10, u32::MAX),
    kept_at(0x14, u32::MAX),
    kept_at(0x18, u32::MAX),
    kept_at(0x1C, u32::MAX),
    kept_at(0x20, u32::MAX),
    kept_at(0x24, u32::MAX),
    kept_at(0x30, u32::MAX),
    kept_at(reg::INTERRUPT_LINE, 0xFF),
];

/// The header of a bridge: two BARs, the numbers of its buses, what it lets
/// through (ports, memory, memory that may be read ahead), the address of its
/// ROM, and its control register without the mark of a transfer that nobody
/// came back for (bit 10).
const KEPT_OF_BRIDGE: [Kept; 12] = [
    kept_at(reg::CACHE_LINE_SIZE, 0xFFFF),
    kept_at(0x10, u32::MAX),
    kept_at(0x14, u32::MAX),
    kept_at(0x18, u32::MAX),
    kept_at(0x1C, 0xFFFF),
    kept_at(0x20, u32::MAX),
    kept_at(0x24, u32::MAX),
    kept_at(0x28, u32::MAX),
    kept_at(0x2C, u32::MAX),
    kept_at(0x30, u32::MAX),
    kept_at(0x38, u32::MAX),
    kept_at(reg::INTERRUPT_LINE, 0xFBFF_00FF),
];

/// The registers that a device needs to be as it was, in the order in which
/// they are written back: what it interrupts with only comes on when the
/// message is right, and it answers on the bus again and uses it when all the
/// rest is in place.
///
/// Not among them: the state of its power, which is changed by whoever sends
/// it to sleep, and what is above the first 256 bytes, which DuffOS does not
/// reach. The table of [`MsiX`] is not in the configuration space at all.
pub fn kept(read: impl Fn(u8) -> u32 + Copy) -> impl Iterator<Item = Kept> {
    let header: &[Kept] = match header_type(read) {
        0 => &KEPT_OF_DEVICE,
        HEADER_BRIDGE => &KEPT_OF_BRIDGE,
        _ => &[],
    };
    header
        .iter()
        .copied()
        .chain(capabilities(read).flat_map(move |entry| kept_of(entry, read(entry.offset))).flatten())
        .chain([kept_at(reg::COMMAND, 0xFFFF)])
}

/// The registers to be kept of a capability. `first` is its first register.
fn kept_of(entry: Capability, first: u32) -> [Option<Kept>; 6] {
    let kept = |distance: u8, bits: u32| entry.offset.checked_add(distance).map(|offset| kept_at(offset, bits));
    let control = kept(0, 0xFFFF_0000);
    match entry.id {
        capability::MSI => {
            let Some(msi) = Msi::decode(entry.offset, first) else {
                return [None; 6];
            };
            let whole = |offset: u8| kept_at(offset, u32::MAX);
            [
                Some(whole(msi.address_offset())),
                msi.upper_address_offset().map(whole),
                Some(whole(msi.data_offset())),
                msi.mask_offset().map(whole),
                control,
                None,
            ]
        }
        capability::MSI_X => [control, None, None, None, None, None],
        capability::EXPRESS => {
            // Which registers there are depends on what the device is to the
            // bus and on the version of the capability: where one is missing,
            // another capability may begin (PCI Express Base Specification,
            // section 7.5.3).
            let version = first >> 16 & 0xF;
            let kind = first >> 20 & 0xF;
            let has_slot = first & HAS_SLOT != 0;
            let has_link = has_link(first);
            let is_port_down = is_port_down(first);
            let is_root = matches!(kind, 4 | 10);
            // The control registers are lower halves. Above each are the
            // marks of the device, which a one takes back.
            let when = |there: bool, distance: u8| if there { kept(distance, 0xFFFF) } else { None };
            [
                when(true, 0x08),
                when(has_link, 0x10),
                when(is_port_down && has_slot, 0x18),
                when(is_root, 0x1C),
                when(version >= 2, 0x28),
                when(version >= 2 && has_link, 0x30),
            ]
        }
        _ => [None; 6],
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn names_the_devices_duffos_meets() {
        assert_eq!(class_name(0x01, 0x06, 0x01), "SATA controller (AHCI)");
        assert_eq!(class_name(0x01, 0x06, 0x00), "SATA controller");
        assert_eq!(class_name(0x01, 0x08, 0x02), "NVMe controller");
        assert_eq!(class_name(0x06, 0x00, 0x00), "Host bridge");
        assert_eq!(class_name(0x06, 0x04, 0x00), "PCI-to-PCI bridge");
        assert_eq!(class_name(0x03, 0x00, 0x00), "VGA-compatible display controller");
        assert_eq!(class_name(0x0C, 0x03, 0x30), "USB controller (xHCI)");
        assert_eq!(class_name(0x0C, 0x05, 0x00), "SMBus controller");
        assert_eq!(class_name(0x42, 0x00, 0x00), "Unknown device");
    }

    #[test]
    fn decodes_32_bit_memory_bars() {
        // 4 KiB of registers at 0xFEBF1000, as the AHCI controller of QEMU.
        assert_eq!(
            decode_bar(0xFEBF_1000, 0xFFFF_F000, None),
            Some(Bar::Memory {
                address: 0xFEBF_1000,
                size: 0x1000,
                prefetchable: false,
                wide: false
            })
        );
        // The flag bits read back with the mask as well.
        assert_eq!(
            decode_bar(0xE000_0008, 0xFF00_0008, None),
            Some(Bar::Memory {
                address: 0xE000_0000,
                size: 0x0100_0000,
                prefetchable: true,
                wide: false
            })
        );
    }

    #[test]
    fn decodes_64_bit_memory_bars() {
        assert!(bar_is_wide(0x0000_000C));
        assert!(!bar_is_wide(0x0000_0008));
        assert!(!bar_is_wide(0x0000_0005));
        assert_eq!(
            decode_bar(0xC000_000C, 0xFFFF_C00C, Some((0x0000_0001, 0xFFFF_FFFF))),
            Some(Bar::Memory {
                address: 0x1_C000_0000,
                size: 0x4000,
                prefetchable: true,
                wide: true
            })
        );
        // A region of 8 GiB only shows in the upper half of the mask.
        assert_eq!(
            decode_bar(0x0000_0004, 0x0000_0004 & 0xF, Some((0x8, 0xFFFF_FFFE))),
            Some(Bar::Memory {
                address: 0x8_0000_0000,
                size: 0x2_0000_0000,
                prefetchable: false,
                wide: true
            })
        );
        // The upper half is required.
        assert_eq!(decode_bar(0xC000_000C, 0xFFFF_C00C, None), None);
    }

    #[test]
    fn a_bar_without_an_address_is_told_from_one_with() {
        let has_address = |value, mask, upper| decode_bar(value, mask, upper).unwrap().has_address();
        // A wide one says that it is wide, address or not, and so does one for ports.
        assert!(!has_address(0x0000_0004, 0xFFFF_C004, Some((0, u32::MAX))));
        assert!(has_address(0x0000_0004, 0xFFFF_C004, Some((0xC0, u32::MAX))));
        assert!(!has_address(0, 0xFFFF_F000, None));
        assert!(has_address(0xFEBF_1000, 0xFFFF_F000, None));
        assert!(!has_address(0x0000_0001, 0xFFFF_FFE1, None));
        assert!(has_address(0x0000_C041, 0xFFFF_FFE1, None));
    }

    #[test]
    fn decodes_io_bars() {
        assert_eq!(decode_bar(0x0000_C041, 0xFFFF_FFE1, None), Some(Bar::Io { port: 0xC040, size: 32 }));
        // Only 16 bits implemented.
        assert_eq!(decode_bar(0x0000_C041, 0x0000_FFE1, None), Some(Bar::Io { port: 0xC040, size: 32 }));
    }

    /// The first 256 bytes of the configuration space of devices of QEMU 8.2.2,
    /// after its firmware has set them up.
    pub(crate) mod recorded {
        pub type Space = [u32; 64];

        const fn space(parts: &[(usize, &[u32])]) -> Space {
            let mut space = [0; 64];
            let mut part = 0;
            while part < parts.len() {
                let (offset, words) = parts[part];
                let mut index = 0;
                while index < words.len() {
                    space[offset / 4 + index] = words[index];
                    index += 1;
                }
                part += 1;
            }
            space
        }

        /// USB controller: MSI-X, PCI Express.
        pub const QEMU_XHCI: Space = space(&[
            (0x00, &[0x000D_1B36, 0x0010_0007, 0x0C03_3001, 0, 0x2004_C004, 0xC0, 0, 0]),
            (0x20, &[0, 0, 0, 0x1100_1AF4, 0, 0x90, 0, 0x010A, 0, 0, 0, 0, 0, 0, 0, 0, 0x30]),
            (0x90, &[0x000F_A011, 0x3000, 0x3800, 0]),
            (0xA0, &[0x0092_0010, 0x8000, 0, 0x0411, 0x0011_0000, 0, 0, 0, 0, 0x0030_0000]),
        ]);
        /// The same with MSI: 64-bit address, no masks.
        pub const NEC_XHCI: Space = space(&[
            (0x00, &[0x0194_1033, 0x0010_0007, 0x0C03_3003, 0, 0x2004_8004, 0xC0, 0, 0]),
            (0x20, &[0, 0, 0, 0x1100_1AF4, 0, 0xA0, 0, 0x010A, 0, 0, 0, 0, 0, 0, 0, 0, 0x30]),
            (0x70, &[0x0088_0005]),
            (0xA0, &[0x0092_7010, 0x8000, 0, 0x0411, 0x0011_0000, 0, 0, 0, 0, 0x0030_0000]),
        ]);
        /// Network adapter 82574L: power management, MSI, PCI Express, MSI-X.
        pub const E1000E: Space = space(&[
            (0x00, &[0x10D3_8086, 0x0010_0007, 0x0200_0000, 0, 0x8030_0000, 0x802E_0000, 0x60C1, 0x8032_0000]),
            (0x20, &[0, 0, 0, 0x8086, 0xFFF8_0000, 0xC8, 0, 0x010B]),
            (0xA0, &[0x0004_0011, 0x0003, 0x2003]),
            (0xC8, &[0x0022_D001, 0, 0x0080_E005, 0, 0, 0, 0x0091_A010, 0x8000, 0, 0x0411, 0x0011_0000]),
        ]);
        /// Network adapter 82540EM, from before the list of capabilities.
        pub const E1000: Space = space(&[
            (0x00, &[0x100E_8086, 0x0007, 0x0200_0003, 0, 0x802C_0000, 0x6041]),
            (0x20, &[0, 0, 0, 0x1100_1AF4, 0xFFF8_0000, 0, 0, 0x010B]),
        ]);
        /// SATA controller of the chipset: MSI, a capability of SATA.
        pub const ICH9_AHCI: Space = space(&[
            (0x00, &[0x2922_8086, 0x0010_0007, 0x0106_0102, 0x0080_0000]),
            (0x20, &[0x6081, 0x8032_4000, 0, 0x1100_1AF4, 0, 0x80, 0, 0x010A]),
            (0x80, &[0x0080_A805]),
            (0xA8, &[0x0010_0012, 0x48]),
        ]);
        /// NVMe disk: MSI-X with more entries, power management, PCI Express.
        pub const NVME: Space = space(&[
            (0x00, &[0x0010_1B36, 0x0010_0007, 0x0108_0202, 0, 0x2004_4004, 0xC0]),
            (0x20, &[0, 0, 0, 0x1100_1AF4, 0, 0x40, 0, 0x010A, 0x0040_8011, 0x2000, 0x3000]),
            (0x60, &[0x0003_0001, 0x08]),
            (0x80, &[0x0092_6010, 0x1000_8000, 0, 0x0411, 0x0011_0000, 0, 0, 0, 0, 0x0030_0000]),
        ]);
        /// A port of the chipset, which is a bridge to a bus of its own.
        pub const ROOT_PORT: Space = space(&[
            (0x00, &[0x000C_1B36, 0x0010_0007, 0x0604_0000, 0x0001_0000, 0x8032_5000, 0, 0x0001_0100, 0xF0]),
            (0x20, &[0x8010_8000, 0x1FF1_0001, 0xC0, 0xC0, 0, 0x54, 0, 0x010A, 0x000D, 0x1B36, 0x4011, 0]),
            (0x50, &[0x0800, 0x0142_4810, 0x8000, 0, 0x0030_0604, 0x0204_0000, 0x0002_007B, 0x07C0]),
            (0x78, &[0x0030_0020, 0, 0x1E, 0x04]),
        ]);
    }
    use recorded::Space;

    pub(crate) fn reader(space: &Space) -> impl Fn(u8) -> u32 + Copy + '_ {
        |offset| {
            assert!(offset.is_multiple_of(4), "register {offset:#x} does not begin at a multiple of 4");
            space[offset as usize / 4]
        }
    }

    fn listed(space: &Space) -> Vec<(u8, u8)> {
        capabilities(reader(space)).map(|entry| (entry.id, entry.offset)).collect()
    }

    #[test]
    fn follows_the_list_of_capabilities() {
        assert_eq!(listed(&recorded::QEMU_XHCI), [(capability::MSI_X, 0x90), (capability::EXPRESS, 0xA0)]);
        assert_eq!(listed(&recorded::NEC_XHCI), [(capability::EXPRESS, 0xA0), (capability::MSI, 0x70)]);
        assert_eq!(
            listed(&recorded::E1000E),
            [(1, 0xC8), (capability::MSI, 0xD0), (capability::EXPRESS, 0xE0), (capability::MSI_X, 0xA0)]
        );
        assert_eq!(listed(&recorded::E1000), []);
        assert_eq!(listed(&recorded::ICH9_AHCI), [(capability::MSI, 0x80), (0x12, 0xA8)]);
        assert_eq!(listed(&recorded::NVME), [(capability::MSI_X, 0x40), (capability::EXPRESS, 0x80), (1, 0x60)]);
        assert_eq!(
            listed(&recorded::ROOT_PORT),
            [(capability::EXPRESS, 0x54), (capability::MSI_X, 0x48), (0x0D, 0x40)]
        );
    }

    #[test]
    fn a_device_says_which_line_it_pulls_and_when() {
        assert_eq!(interrupt_pin(reader(&recorded::E1000)), Some(1));
        let mut device = recorded::E1000;
        for (register, pin) in [(0x040B, Some(4)), (0x050B, None), (0x000B, None), (u32::MAX, None)] {
            device[0x3C / 4] = register;
            assert_eq!(interrupt_pin(reader(&device)), pin, "{register:#x}");
        }
        // Something has happened, and it may say so or not; and it is gone.
        for (state, pulls) in
            [(0x0000_0007, false), (0x0008_0007, true), (0x0008_0407, false), (0x0000_0407, false), (u32::MAX, false)]
        {
            device[0x04 / 4] = state;
            assert_eq!(pulls_line(reader(&device)), pulls, "{state:#x}");
        }
    }

    #[test]
    fn a_damaged_list_of_capabilities_ends() {
        // An entry that names itself as the next, and one that names an earlier.
        let mut circle = recorded::NVME;
        circle[0x40 / 4] = 0x0040_4011;
        assert_eq!(listed(&circle).len(), 48);
        circle[0x40 / 4] = 0x0040_8011;
        circle[0x80 / 4] = 0x0092_4010;
        assert_eq!(listed(&circle).len(), 48);
        // One that leads into the header.
        let mut outside = recorded::NVME;
        outside[0x40 / 4] = 0x0040_3C11;
        assert_eq!(listed(&outside), [(capability::MSI_X, 0x40)]);
        // The two low bits of a place do not count.
        let mut odd = recorded::NVME;
        odd[0x34 / 4] = 0x43;
        assert_eq!(listed(&odd), listed(&recorded::NVME));
        // A device that is gone answers with ones everywhere.
        assert_eq!(listed(&[u32::MAX; 64]), []);
        // One that says it has no list, though there is something in its place.
        let mut none = recorded::NVME;
        none[0x04 / 4] = 0x0007;
        assert_eq!(listed(&none), []);
        // A header that has something else in this place.
        let mut card_bus = recorded::NVME;
        card_bus[0x0C / 4] = 0x0002_0000;
        assert_eq!(listed(&card_bus), []);
    }

    #[test]
    fn finds_what_a_device_interrupts_with() {
        assert_eq!(Msi::find(reader(&recorded::QEMU_XHCI)), None);
        assert_eq!(
            MsiX::find(reader(&recorded::QEMU_XHCI)),
            Some(MsiX { offset: 0x90, entries: 16, bar: 0, table: 0x3000 })
        );
        let msi = Msi::find(reader(&recorded::NEC_XHCI)).unwrap();
        assert_eq!(msi, Msi { offset: 0x70, wide: true, maskable: false });
        assert_eq!((msi.address_offset(), msi.upper_address_offset(), msi.data_offset()), (0x74, Some(0x78), 0x7C));
        assert_eq!(msi.mask_offset(), None);
        assert_eq!(MsiX::find(reader(&recorded::NEC_XHCI)), None);
        assert_eq!(Msi::find(reader(&recorded::E1000E)), Some(Msi { offset: 0xD0, wide: true, maskable: false }));
        assert_eq!(
            MsiX::find(reader(&recorded::E1000E)),
            Some(MsiX { offset: 0xA0, entries: 5, bar: 3, table: 0 })
        );
        assert_eq!(
            MsiX::find(reader(&recorded::NVME)),
            Some(MsiX { offset: 0x40, entries: 65, bar: 0, table: 0x2000 })
        );
        assert_eq!(Msi::find(reader(&recorded::E1000)), None);
        assert_eq!(MsiX::find(reader(&recorded::E1000)), None);
    }

    #[test]
    fn the_registers_of_msi_move_with_what_it_can_do() {
        let msi = |control: u32| Msi::decode(0x50, control << 16 | 0x05).unwrap();
        let places = |msi: Msi| (msi.upper_address_offset(), msi.data_offset(), msi.mask_offset());
        assert_eq!(places(msi(0x0000)), (None, 0x58, None));
        assert_eq!(places(msi(0x0080)), (Some(0x58), 0x5C, None));
        assert_eq!(places(msi(0x0100)), (None, 0x58, Some(0x5C)));
        assert_eq!(places(msi(0x0180)), (Some(0x58), 0x5C, Some(0x60)));
        // At the end of the configuration space there is not room for all.
        assert!(Msi::decode(0xF4, 0x0000_0005).is_some());
        assert!(Msi::decode(0xF4, 0x0080_0005).is_none());
        assert!(Msi::decode(0xF0, 0x0100_0005).is_none());
        assert!(Msi::decode(0xE8, 0x0180_0005).is_some());
        assert!(Msi::decode(0xEC, 0x0180_0005).is_none());
    }

    #[test]
    fn a_device_is_woken_and_nothing_else_about_its_power_changes() {
        assert_eq!(power_control(reader(&recorded::E1000E)), Some(0xCC));
        assert_eq!(power_control(reader(&recorded::NVME)), Some(0x64));
        assert_eq!(power_control(reader(&recorded::E1000)), None);
        // The entry begins in the last register.
        let mut space = recorded::NVME;
        space[0x34 / 4] = 0xFC;
        space[0xFC / 4] = 0x0003_0001;
        assert_eq!(power_control(reader(&space)), None);
        // Asleep; may wake the computer, and has done it.
        assert_eq!(in_power_state(0x1234_810B, 0), 0x0108);
        assert_eq!(in_power_state(0x1234_8108, 3), 0x010B);
    }

    #[test]
    fn a_port_says_when_nothing_is_behind_it() {
        // It can tell, its link is down and its slot is empty.
        assert!(has_nothing_behind(reader(&recorded::ROOT_PORT)));
        let port = |tells: bool, up: bool, full: bool, slot: bool| {
            let mut space = recorded::ROOT_PORT;
            let mark = |space: &mut Space, register: usize, bit: u32, set: bool| {
                space[register / 4] = space[register / 4] & !bit | if set { bit } else { 0 };
            };
            mark(&mut space, 0x54, 1 << 24, slot);
            mark(&mut space, 0x60, 1 << 20, tells);
            mark(&mut space, 0x64, 1 << 29, up);
            mark(&mut space, 0x6C, 1 << 22, full);
            has_nothing_behind(reader(&space))
        };
        assert!(!port(true, true, true, true));
        assert!(port(true, true, false, true));
        // Something is there, and takes its time.
        assert!(!port(true, false, true, true));
        // Without a slot what the register of the slot says does not count, and a port that
        // cannot tell about its link is not believed that it is down.
        assert!(!port(true, true, false, false));
        assert!(port(true, false, true, false));
        assert!(!port(false, false, true, true));
        assert!(!port(false, false, false, false));
        // One that is no port, and one that is gone.
        assert!(!has_nothing_behind(reader(&recorded::E1000E)));
        assert!(!has_nothing_behind(reader(&recorded::E1000)));
        assert!(!has_nothing_behind(|_| u32::MAX));
    }

    #[test]
    fn a_link_is_kept_awake_where_there_is_one() {
        // Part of the chipset.
        assert_eq!(link_control(reader(&recorded::NVME)), None);
        assert_eq!(link_control(reader(&recorded::E1000)), None);
        assert_eq!(link_control(reader(&recorded::ROOT_PORT)), Some(0x64));
        assert_eq!(device_control(reader(&recorded::ROOT_PORT)), Some(0x5C));
        assert_eq!(device_control(reader(&recorded::E1000)), None);
        // What an Intel controller for sound had after its firmware: the marks go, and what
        // may be done by itself otherwise stays.
        assert_eq!(seen_by_all(0x0010_2810), 0x2010);
        // The same adapter behind a port.
        let mut space = recorded::E1000E;
        space[0xE0 / 4] = 0x0001_A010;
        assert_eq!(link_control(reader(&space)), Some(0xF0));
        // It is no port, and the port has the other end of the link.
        assert_eq!(link_control_of_port(reader(&space)), None);
        assert_eq!(link_control_of_port(reader(&recorded::ROOT_PORT)), Some(0x64));
        assert_eq!(link_control_of_port(reader(&recorded::E1000)), None);
        // What a bridge is decides whether its link is that to the bus behind it:
        // the end of a switch at the chipset, then the other end; a bridge to the
        // older PCI, and one from there.
        let of_kind = |kind: u32| {
            let mut port = recorded::ROOT_PORT;
            port[0x54 / 4] = 0x0002_4810 | kind << 20;
            link_control_of_port(reader(&port))
        };
        assert_eq!([5, 6, 7, 8].map(of_kind), [None, Some(0x64), None, Some(0x64)]);
        // Both states and the clock, with the marks of the link above.
        assert_eq!(link_awake(0xC011_0143), 0x0040);
        assert_eq!(link_awake(0x1011_0040), 0x0040);
    }

    #[test]
    fn a_table_of_messages_that_cannot_be_is_none() {
        // BAR 6 does not exist.
        let mut space = recorded::NVME;
        space[0x44 / 4] = 0x2006;
        assert_eq!(MsiX::find(reader(&space)), None);
        // The entry begins in the last register.
        let mut space = recorded::NVME;
        space[0x34 / 4] = 0xFC;
        space[0xFC / 4] = 0x0040_0011;
        assert_eq!(MsiX::find(reader(&space)), None);
        // The most entries there can be, and the two bits above the count.
        let mut space = recorded::NVME;
        space[0x40 / 4] = 0xC7FF_8011;
        assert_eq!(MsiX::find(reader(&space)).unwrap().entries, 2048);
    }

    #[test]
    fn a_message_names_the_processor_and_the_vector() {
        assert_eq!(message(0, 0x50), Message { address: 0xFEE0_0000, data: 0x50 });
        assert_eq!(message(0xFE, 0x7F), Message { address: 0xFEEF_E000, data: 0x7F });
    }

    #[test]
    fn reads_the_address_of_a_bar_without_measuring_it() {
        assert_eq!(bar_address(0x8032_0000, 0x1234), Some(0x8032_0000));
        assert_eq!(bar_address(0x2004_C004, 0xC0), Some(0xC0_2004_C000));
        // Below 4 GiB only the lower half says something, above only the upper.
        assert_eq!(bar_address(0x0000_000C, 0x8), Some(0x8_0000_0000));
        assert_eq!(bar_address(0x0000_6041, 0), None);
        assert_eq!(bar_address(0, 0), None);
    }

    fn kept_of_space(space: &Space) -> Vec<(u8, u32)> {
        kept(reader(space)).map(|kept| (kept.offset, kept.bits)).collect()
    }

    #[test]
    fn keeps_what_a_device_needs_to_be_as_it_was() {
        const ALL: u32 = u32::MAX;
        const HEADER: [(u8, u32); 9] = [
            (0x0C, 0xFFFF),
            (0x10, ALL),
            (0x14, ALL),
            (0x18, ALL),
            (0x1C, ALL),
            (0x20, ALL),
            (0x24, ALL),
            (0x30, ALL),
            (0x3C, 0xFF),
        ];
        const COMMAND: [(u8, u32); 1] = [(0x04, 0xFFFF)];
        assert_eq!(kept_of_space(&recorded::E1000), [&HEADER[..], &COMMAND].concat());
        // MSI: the message before what turns it on. PCI Express: part of the
        // chipset, without a link. MSI-X: its one register.
        assert_eq!(
            kept_of_space(&recorded::NEC_XHCI),
            [
                &HEADER[..],
                &[(0xA8, 0xFFFF), (0xC8, 0xFFFF)],
                &[(0x74, ALL), (0x78, ALL), (0x7C, ALL), (0x70, 0xFFFF_0000)],
                &COMMAND
            ]
            .concat()
        );
        assert_eq!(
            kept_of_space(&recorded::NVME),
            [&HEADER[..], &[(0x40, 0xFFFF_0000), (0x88, 0xFFFF), (0xA8, 0xFFFF)], &COMMAND].concat()
        );
        // A capability of the first version: where the second control registers
        // would be is somebody else's place.
        assert_eq!(
            kept_of_space(&recorded::E1000E),
            [
                &HEADER[..],
                &[(0xD4, ALL), (0xD8, ALL), (0xDC, ALL), (0xD0, 0xFFFF_0000)],
                &[(0xE8, 0xFFFF)],
                &[(0xA0, 0xFFFF_0000)],
                &COMMAND
            ]
            .concat()
        );
    }

    #[test]
    fn keeps_what_a_bridge_lets_through() {
        const ALL: u32 = u32::MAX;
        assert_eq!(
            kept_of_space(&recorded::ROOT_PORT),
            [
                (0x0C, 0xFFFF),
                (0x10, ALL),
                (0x14, ALL),
                (0x18, ALL),
                (0x1C, 0xFFFF),
                (0x20, ALL),
                (0x24, ALL),
                (0x28, ALL),
                (0x2C, ALL),
                (0x30, ALL),
                (0x38, ALL),
                (0x3C, 0xFBFF_00FF),
                // PCI Express: device, link, slot, root, and the second ones.
                (0x5C, 0xFFFF),
                (0x64, 0xFFFF),
                (0x6C, 0xFFFF),
                (0x70, 0xFFFF),
                (0x7C, 0xFFFF),
                (0x84, 0xFFFF),
                (0x48, 0xFFFF_0000),
                (0x04, 0xFFFF),
            ]
        );
    }

    #[test]
    fn what_is_kept_is_inside_the_configuration_space() {
        // Every kind of PCI Express at every place, and MSI likewise: nothing
        // is asked for that begins beyond the end, and nothing panics.
        for id in [capability::MSI, capability::EXPRESS, capability::MSI_X] {
            for offset in (0x40..=0xFC).step_by(4) {
                for control in 0..=u16::MAX {
                    let first = (control as u32) << 16 | id as u32;
                    for kept in kept_of(Capability { id, offset }, first).into_iter().flatten() {
                        assert!(kept.offset >= offset && kept.offset.is_multiple_of(4));
                    }
                }
            }
        }
        // A device that is gone.
        assert_eq!(kept_of_space(&[u32::MAX; 64]), [(0x04, 0xFFFF)]);
    }

    #[test]
    fn unimplemented_bars_are_none() {
        assert_eq!(decode_bar(0, 0, None), None);
        assert_eq!(decode_bar(1, 1, None), None);
        assert_eq!(decode_bar(0x4, 0x4, Some((0, 0))), None);
    }
}
