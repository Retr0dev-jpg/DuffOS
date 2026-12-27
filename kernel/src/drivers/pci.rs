//! PCI bus: configuration space access, device enumeration, and what all
//! devices have in common: how they interrupt by message, and how their
//! configuration is kept and put back, which [`crate::irq`] uses, and how they
//! are woken.
//!
//! DuffOS uses configuration mechanism #1 (I/O ports 0xCF8 and 0xCFC). Every
//! PC chipset and every hypervisor provides it, and it needs no ACPI table.
//! It reaches the first 256 bytes of each function's configuration space,
//! which is all DuffOS reads. Where in them what is, is worked out in
//! [`duffos_kcore::pci`], where it is tested with recorded devices.
//!
//! All 256 buses are scanned by brute force instead of following bridges:
//! that takes a few milliseconds and cannot miss a bus the firmware numbered
//! in an unusual way. A bridge that sleeps is woken on the way: until then what is
//! behind it cannot be seen.

#[cfg(feature = "sleeping-controllers")]
mod played;

use alloc::vec::Vec;
use core::cmp::Reverse;
use core::fmt;

use duffos_kcore::e1000::VENDOR_INTEL;
use duffos_kcore::nvme;
use duffos_kcore::pci::{self as layout, Bar, Kept, Message, Msi, MsiX, reg};
use duffos_kcore::pci_rooms::{Rooms, Span};

use crate::arch::port::{inb, inl, inw, outb, outl, outw};
use crate::klog::{log_info, log_warn};
use crate::mm::mmio::MmioRegion;
use crate::sync::{InitCell, SpinLock};
use crate::time::{self, Deadline};

const CONFIG_ADDRESS: u16 = 0xCF8;
const CONFIG_DATA: u16 = 0xCFC;
/// Bit of the address register that enables configuration access.
const CONFIG_ENABLE: u32 = 1 << 31;
/// Vendor ID read from a function that does not exist.
const NO_DEVICE: u16 = 0xFFFF;
/// The one that a port reads for a device that is not ready yet, if it was told to.
const NOT_READY: u16 = 0x0001;

/// Serializes the address/data port pair.
static CONFIG_PORTS: SpinLock<()> = SpinLock::new("pci-config", ());
static DEVICES: InitCell<Vec<Device>> = InitCell::new();

/// A base address register that was measured.
struct Measured {
    location: Location,
    index: u8,
    /// What it held, and what the one after it did if that is its upper half. With
    /// another address in it, it is measured anew.
    value: (u32, u32),
    bar: Option<Bar>,
}

/// All of them.
static MEASURED: SpinLock<Vec<Measured>> = SpinLock::new("pci-bars", Vec::new());

/// Bus address of one function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02x}:{:02x}.{}", self.bus, self.device, self.function)
    }
}

impl Location {
    fn config_address(self, offset: u8) -> u32 {
        CONFIG_ENABLE
            | (self.bus as u32) << 16
            | (self.device as u32 & 0x1F) << 11
            | (self.function as u32 & 0x7) << 8
            | (offset as u32 & 0xFC)
    }

    /// Reads the 32-bit configuration register that contains `offset`.
    fn read32(self, offset: u8) -> u32 {
        let value = self.read_itself(offset);
        #[cfg(feature = "sleeping-controllers")]
        let value = played::read(self, offset, value);
        value
    }

    fn read_itself(self, offset: u8) -> u32 {
        let _guard = CONFIG_PORTS.lock();
        // SAFETY: the two ports are the standard PCI configuration mechanism;
        // reading configuration space has no side effects on devices.
        unsafe {
            outl(CONFIG_ADDRESS, self.config_address(offset));
            inl(CONFIG_DATA)
        }
    }

    fn read16(self, offset: u8) -> u16 {
        (self.read32(offset) >> ((offset & 2) * 8)) as u16
    }

    fn read8(self, offset: u8) -> u8 {
        (self.read32(offset) >> ((offset & 3) * 8)) as u8
    }

    /// Writes a whole 32-bit configuration register.
    ///
    /// # Safety
    ///
    /// Configuration writes change how a device responds on the bus. The
    /// caller must write a value that is valid for that register.
    unsafe fn write32(self, offset: u8, value: u32) {
        #[cfg(feature = "sleeping-controllers")]
        if !played::write(self, offset, value) {
            return;
        }
        // SAFETY: the caller's responsibility.
        unsafe { self.write_itself(offset, value) };
    }

    /// # Safety
    ///
    /// As for [`Self::write32`].
    unsafe fn write_itself(self, offset: u8, value: u32) {
        let _guard = CONFIG_PORTS.lock();
        // SAFETY: standard configuration ports; the value is the caller's
        // responsibility.
        unsafe {
            outl(CONFIG_ADDRESS, self.config_address(offset));
            outl(CONFIG_DATA, value);
        }
    }
}

/// Reads `bytes` bytes, 1, 2 or 4, of the configuration of a function in one go,
/// from `offset` on, which is a multiple of that. For the tables of the firmware:
/// they know registers of the chipset that no driver here does.
pub fn config_read(location: Location, offset: u8, bytes: u8) -> u32 {
    let _guard = CONFIG_PORTS.lock();
    let port = CONFIG_DATA + u16::from(offset & 3);
    // SAFETY: the standard ports, as in `read32`; the device answers for the bytes
    // it is asked for.
    unsafe {
        outl(CONFIG_ADDRESS, location.config_address(offset));
        match bytes {
            1 => u32::from(inb(port)),
            2 => u32::from(inw(port & !1)),
            _ => inl(CONFIG_DATA),
        }
    }
}

/// Writes 1, 2 or 4 bytes in the same way.
///
/// # Safety
///
/// As for [`Location::write32`].
pub unsafe fn config_write(location: Location, offset: u8, bytes: u8, value: u32) {
    let _guard = CONFIG_PORTS.lock();
    let port = CONFIG_DATA + u16::from(offset & 3);
    // SAFETY: standard configuration ports; the value is the caller's
    // responsibility. The bytes beside it are not touched: in some registers a one
    // that is written back does something.
    unsafe {
        outl(CONFIG_ADDRESS, location.config_address(offset));
        match bytes {
            1 => outb(port, value as u8),
            2 => outw(port & !1, value as u16),
            _ => outl(CONFIG_DATA, value),
        }
    }
}

/// One function of a PCI device, as found during enumeration.
#[derive(Debug, Clone, Copy)]
pub struct Device {
    pub location: Location,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub revision: u8,
    /// Header layout, without the multi-function bit.
    pub header_type: u8,
    /// For a PCI-to-PCI bridge, the bus behind it.
    pub secondary_bus: Option<u8>,
}

impl Device {
    /// What kind of device this is.
    pub fn class_name(&self) -> &'static str {
        layout::class_name(self.class, self.subclass, self.prog_if)
    }

    /// Whether this is a SATA controller in AHCI mode.
    pub fn is_ahci(&self) -> bool {
        (self.class, self.subclass, self.prog_if)
            == (layout::CLASS_STORAGE, layout::SUBCLASS_SATA, layout::PROG_IF_AHCI)
    }

    /// Whether this is a controller for Intel HD Audio. Intel calls some of its own
    /// something else, those with a processor for sound beside them; they are the same if
    /// they have registers in memory, which the older kind of controller has not.
    pub fn is_hd_audio(&self) -> bool {
        const INTEL: u16 = 0x8086;
        match (self.class, self.subclass) {
            (0x04, 0x03) => true,
            (0x04, 0x01 | 0x80) => self.vendor_id == INTEL && matches!(self.bar(0), Some(Bar::Memory { .. })),
            _ => false,
        }
    }

    /// Whether this is an NVMe controller, which is a disk as well.
    pub fn is_nvme(&self) -> bool {
        (self.class, self.subclass, self.prog_if) == nvme::PCI_CLASS
    }

    /// Whether this is a RAID controller of Intel. The chipsets hide the disks of
    /// the computer behind one if the setup of the firmware says so, also where
    /// there is a single disk, and DuffOS does not get to them then.
    pub fn is_intel_raid(&self) -> bool {
        (self.vendor_id, self.class, self.subclass) == (VENDOR_INTEL, layout::CLASS_STORAGE, layout::SUBCLASS_RAID)
    }

    /// Whether this is a USB host controller of any kind.
    pub fn is_usb_controller(&self) -> bool {
        (self.class, self.subclass) == (layout::CLASS_SERIAL_BUS, layout::SUBCLASS_USB)
            && self.prog_if != layout::PROG_IF_USB_DEVICE
    }

    /// Whether this is a USB host controller of the xHCI kind.
    pub fn is_xhci(&self) -> bool {
        self.is_usb_controller() && self.prog_if == layout::PROG_IF_XHCI
    }

    /// The current command register.
    pub fn command(&self) -> u16 {
        self.location.read16(reg::COMMAND)
    }

    /// Sets and clears bits of the command register; returns the new value
    /// as the device reports it.
    pub fn update_command(&self, set: u16, clear: u16) -> u16 {
        // The status register shares the 32-bit register with the command
        // register. Its bits are cleared by writing ones, so zeros are
        // written there to leave them alone.
        let command = (self.command() | set) & !clear;
        // SAFETY: only the command half carries a value; enabling address
        // decoding and bus mastering is what a driver for the device needs.
        unsafe { self.location.write32(reg::COMMAND, command as u32) };
        self.command()
    }

    /// The pin that the device pulls when it interrupts by a line, 1 for `INTA#` to 4.
    /// `None` if it has none.
    pub fn interrupt_pin(&self) -> Option<u8> {
        layout::interrupt_pin(self.reader())
    }

    /// Whether the device wants to interrupt by its line at this moment, as it says of
    /// itself. For the handler of one that has no register of its own for that.
    pub fn pulls_line(&self) -> bool {
        layout::pulls_line(self.reader())
    }

    /// How many base address registers the device has.
    fn bar_slots(&self) -> u8 {
        if self.header_type == layout::HEADER_BRIDGE { 2 } else { 6 }
    }

    /// Decodes base address register `index` (0 to 5) with its size. To measure that,
    /// the device is made deaf for a moment, in which its driver or the firmware may
    /// want something of it, so it is done once. `None` if there is no such register, or
    /// if the firmware has given it no address.
    pub fn bar(&self, index: u8) -> Option<Bar> {
        let slots = self.bar_slots();
        if index >= slots {
            return None;
        }
        let offset = reg::BAR0 + index * 4;
        let location = self.location;
        let has_next = index + 1 < slots;
        let low = location.read32(offset);
        if low == 0 {
            return None;
        }
        let value = (low, if has_next && layout::bar_is_wide(low) { location.read32(offset + 4) } else { 0 });
        let is_this = |known: &Measured| (known.location, known.index) == (location, index);
        if let Some(known) = MEASURED.lock().iter().find(|known| is_this(known) && known.value == value) {
            return known.bar;
        }
        // The bits beside the address say that the register is wide, or for ports, so one without an
        // address is not always zero.
        let bar = self.measure_bar(offset, has_next).filter(Bar::has_address);
        let mut measured = MEASURED.lock();
        measured.retain(|known| !is_this(known));
        measured.push(Measured { location, index, value, bar });
        bar
    }

    /// Decodes the base address register at `offset`, measuring its size. `has_next` is
    /// whether another one follows, which can be its upper half.
    fn measure_bar(&self, offset: u8, has_next: bool) -> Option<Bar> {
        let original_command = self.command();
        // While a BAR holds the all-ones pattern used for sizing, the device
        // must not respond to the addresses that pattern stands for.
        self.update_command(0, layout::COMMAND_IO | layout::COMMAND_MEMORY);
        let measure = |offset: u8| {
            let value = self.location.read32(offset);
            // SAFETY: writing all ones and restoring the value is the
            // standard way to size a BAR; address decoding is off meanwhile.
            unsafe {
                self.location.write32(offset, u32::MAX);
                let mask = self.location.read32(offset);
                self.location.write32(offset, value);
                (value, mask)
            }
        };
        let (value, mask) = measure(offset);
        let upper = (layout::bar_is_wide(value) && has_next).then(|| measure(offset + 4));
        // SAFETY: restores the command register to what it was.
        unsafe { self.location.write32(reg::COMMAND, original_command as u32) };
        layout::decode_bar(value, mask, upper)
    }

    /// Reads a register of the configuration space that only this kind of
    /// device has, for its driver.
    pub fn own_register(&self, offset: u8) -> u16 {
        self.location.read16(offset)
    }

    /// Changes bits of a register of the configuration space that only this kind of
    /// device has, for its driver. `offset` is a multiple of four.
    ///
    /// # Safety
    ///
    /// What the bits do is the caller's responsibility; and the register must have none
    /// that a one does something to by being written back as it was read.
    pub unsafe fn change_own_register(&self, offset: u8, set: u32, clear: u32) {
        // SAFETY: the caller's responsibility.
        unsafe { self.change(offset, set, clear) };
    }

    /// Has every transfer of a device of PCI Express seen by the processors, and see what
    /// they have written. That is so unless the firmware or another system has allowed the
    /// device to do without.
    pub fn keep_transfers_seen(&self) {
        if let Some(offset) = layout::device_control(self.reader()) {
            let control = layout::seen_by_all(self.location.read32(offset));
            // SAFETY: the register is that of the capability, and the device is only
            // forbidden something.
            unsafe { self.location.write32(offset, control) };
        }
    }

    /// In which state the power of the device is: from 0, in which it works, to
    /// 3, in which it sleeps and does not answer where its registers are. They
    /// are known as D0 to D3.
    pub fn power_state(&self) -> u8 {
        let control = layout::power_control(self.reader());
        control.map_or(0, |offset| (self.location.read32(offset) & layout::POWER_STATE) as u8)
    }

    fn set_power_state(&self, state: u8) {
        if let Some(offset) = layout::power_control(self.reader()) {
            let control = layout::in_power_state(self.location.read32(offset), state);
            // SAFETY: the register is that of the capability, and the value
            // changes nothing but the state.
            unsafe { self.location.write32(offset, control) };
        }
    }

    /// Sends the device to sleep. It must have nothing to do.
    pub fn sleep(&self) {
        self.set_power_state(3);
    }

    /// Wakes the device, and puts back what it has forgotten of its
    /// configuration. Returns whether it is awake.
    pub fn wake(&self) -> bool {
        // Where this is can be told only as long as the device answers.
        let Some(control) = layout::power_control(self.reader()) else {
            return true;
        };
        // This can be read in every state.
        let before = self.save();
        self.set_power_state(0);
        // Until this is over the device is not to be touched.
        time::delay_us(layout::WAKING_MS * 1000);
        // One that takes longer answers with ones until then, or is in its old state.
        let patience = Deadline::after_ms(layout::WAKING_PATIENCE_MS);
        while self.location.read32(control) & layout::POWER_STATE != 0 {
            if patience.expired() {
                return false;
            }
            time::delay_us(1000);
        }
        before.restore();
        true
    }

    /// For a driver, before it does anything else with its device: wakes it if it sleeps,
    /// and says so in the log, in which the device is a `what`. The firmware leaves
    /// asleep what it has not used, and so may a system that was here before.
    ///
    /// Returns whether it slept. The firmware has set nothing in its registers then
    /// that is still there.
    pub fn rouse(&self, what: &str) -> Result<bool, Asleep> {
        let state = self.power_state();
        if state == 0 {
            return Ok(false);
        }
        if !self.wake() {
            return Err(Asleep(state));
        }
        log_info!("Woke the {what} at {} (it was left in power state D{state})", self.location);
        Ok(true)
    }

    /// Wakes a bridge that sleeps, and waits until what is behind it can be asked for.
    fn open_way(&self, bus: u8) {
        let keeps_itself = layout::power_control(self.reader())
            .is_none_or(|control| self.location.read32(control) & layout::KEEPS_ITSELF != 0);
        match self.rouse(self.class_name()) {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                log_warn!("{} at {} — {error}; what is behind it is not found", self.class_name(), self.location);
                return;
            }
        }
        let link = Deadline::after_ms(layout::LINK_MS);
        let patience = Deadline::after_ms(layout::BEHIND_MS);
        if !keeps_itself {
            // It has reset what is behind it.
            time::delay_us(layout::LINK_MS * 1000);
        }
        let answers = |device| {
            let vendor = Location { bus, device, function: 0 }.read16(reg::VENDOR_ID);
            vendor != NO_DEVICE && vendor != NOT_READY
        };
        while !(0..32).any(answers) {
            // Its link has had its time by now, if nothing says that one is still to come.
            if patience.expired() || link.expired() && layout::has_nothing_behind(self.reader()) {
                return;
            }
            time::delay_us(1000);
        }
        if !keeps_itself {
            self.give_addresses(bus);
        }
    }

    /// Gives the devices on `bus`, which this bridge has reset, addresses for their registers
    /// again: the firmware does that once, before the system starts. What they get is what the
    /// bridge lets through, so nobody else has it.
    fn give_addresses(&self, bus: u8) {
        let mut taken: Vec<Span> = Vec::new();
        let mut lost: Vec<(Device, Block)> = Vec::new();
        for device in functions_on(bus) {
            if device.secondary_bus == Some(0) {
                // Which buses are behind it was for the firmware to say, too.
                log_warn!(
                    "{} at {} — the bridge at {} has reset it, and it does not know any more which bus is behind it; what is there is not found",
                    device.class_name(),
                    device.location,
                    self.location
                );
            }
            for block in device.blocks() {
                match Span::of_bar(&block.bar) {
                    Some(span) => taken.push(span),
                    None => lost.push((device, block)),
                }
            }
        }
        lost.sort_by_key(|(_, block)| Reverse(block.size));
        let rooms = Rooms::of_bridge(self.reader());
        let mut told: Vec<Location> = Vec::new();
        for (device, block) in lost {
            let (what, location) = (device.class_name(), device.location);
            let Some(place) = rooms.place_for(&block.bar, &taken) else {
                log_warn!(
                    "{what} at {location} — the bridge at {} has reset it, and lets no {} bytes through that its registers could have",
                    self.location,
                    block.size
                );
                continue;
            };
            device.move_block(&block, place.first);
            taken.push(place);
            if !told.contains(&location) {
                log_info!("{what} at {location}: the bridge at {} has reset it; gave its registers an address again", self.location);
                told.push(location);
            }
        }
    }

    /// The blocks of registers that the device has in memory, with an address or without.
    /// While they are measured it does not answer.
    fn blocks(&self) -> Vec<Block> {
        let slots = self.bar_slots();
        let mut blocks = Vec::new();
        let mut index = 0;
        while index < slots {
            let offset = reg::BAR0 + index * 4;
            let bar = self.measure_bar(offset, index + 1 < slots);
            index += 1;
            if let Some(bar @ Bar::Memory { size, wide, .. }) = bar {
                blocks.push(Block { offset, size, wide, bar });
                index += u8::from(wide);
            }
        }
        blocks
    }

    /// Gives one of the [`Self::blocks`] another address.
    fn move_block(&self, block: &Block, address: u64) {
        let answers = self.command() & layout::COMMAND_MEMORY;
        self.update_command(0, layout::COMMAND_MEMORY);
        // SAFETY: the registers are those for an address in memory, and the device does not answer
        // there meanwhile, so nothing is moved from under anybody.
        unsafe {
            self.location.write32(block.offset, address as u32);
            if block.wide {
                self.location.write32(block.offset + 4, (address >> 32) as u32);
            }
        }
        self.update_command(answers, 0);
    }

    /// Does not let the link of a device of PCI Express sleep. Returns whether it
    /// could have before.
    ///
    /// A link has two ends. Each sends by wires of its own and may let them rest
    /// by its own setting (the state L0s), so the port that the device is behind
    /// is told as well. The deeper state (L1) is entered when the device asks for
    /// it, and is taken from the device first, before the port refuses it.
    pub fn keep_link_awake(&self) -> bool {
        let Some(here) = layout::link_control(self.reader()) else {
            return false;
        };
        let port = bridges_before(self.location).next();
        let there = port.and_then(|port| Some((port, layout::link_control_of_port(port.reader())?)));
        let could_sleep = self.wake_end_of_link(here);
        there.is_some_and(|(port, offset)| port.wake_end_of_link(offset)) || could_sleep
    }

    /// Does the same for the end of a link whose register is at `offset`.
    fn wake_end_of_link(&self, offset: u8) -> bool {
        let before = self.location.read32(offset);
        let awake = layout::link_awake(before);
        if before & 0xFFFF == awake {
            return false;
        }
        // SAFETY: the register is that of the capability. The link is only
        // asked for less than it could do.
        unsafe { self.location.write32(offset, awake) };
        true
    }

    /// Reads the configuration space for the functions of `duffos_kcore::pci`.
    fn reader(&self) -> impl Fn(u8) -> u32 + Copy {
        let location = self.location;
        move |offset| location.read32(offset)
    }

    /// Changes some bits of a register of a capability.
    ///
    /// # Safety
    ///
    /// As for [`Location::write32`]; and the register must have no bit that a
    /// one does something to by being written back as it was read.
    unsafe fn change(&self, offset: u8, set: u32, clear: u32) {
        // SAFETY: the caller's responsibility.
        unsafe { self.location.write32(offset, (self.location.read32(offset) | set) & !clear) };
    }

    /// Has the device interrupt with `message` by way of its table (MSI-X):
    /// with the first entry, and none of the others. Returns whether it does;
    /// if not, nothing has changed. Its registers must be reachable already.
    pub fn enable_msi_x(&self, message: Message) -> bool {
        let Some(msix) = MsiX::find(self.reader()) else {
            return false;
        };
        let slot = reg::BAR0 + msix.bar * 4;
        // The last BAR has none after it that could be its upper half.
        let upper = if msix.bar < 5 { self.location.read32(slot + 4) } else { 0 };
        let bar = layout::bar_address(self.location.read32(slot), upper);
        // What the device says about the table is not checked any further, but
        // it must not bring the kernel down.
        let Some(address) = bar.and_then(|bar| bar.checked_add(msix.table as u64)) else {
            return false;
        };
        let bytes = msix.entries as usize * layout::MSI_X_ENTRY_BYTES;
        // SAFETY: the capability says that the table of the device is there.
        // Its driver may have mapped the same registers; it leaves the table
        // to this function, and mapping them twice changes nothing.
        let Ok(table) = (unsafe { MmioRegion::map(address, bytes) }) else {
            return false;
        };
        // SAFETY: turns the messages of the device on with all of them masked;
        // the other bits of the register can only be read.
        unsafe { self.change(msix.offset, layout::MSI_X_ENABLE | layout::MSI_X_MASK_ALL, 0) };
        for entry in 0..msix.entries as usize {
            let last = entry * layout::MSI_X_ENTRY_BYTES + 12;
            table.write32(last, table.read32(last) | layout::MSI_X_ENTRY_MASKED);
        }
        table.write32(0, message.address as u32);
        table.write32(4, (message.address >> 32) as u32);
        table.write32(8, message.data);
        table.write32(12, table.read32(12) & !layout::MSI_X_ENTRY_MASKED);
        // Reading brings what was written on its way to its end; and a table
        // that did not take the message is none.
        if (table.read32(0), table.read32(8)) != (message.address as u32, message.data) {
            self.silence_messages();
            return false;
        }
        // SAFETY: as above. What is sent from here on is `message`.
        unsafe { self.change(msix.offset, 0, layout::MSI_X_MASK_ALL) };
        self.update_command(layout::COMMAND_INTERRUPT_DISABLE, 0);
        true
    }

    /// Has the device interrupt with `message` (MSI). Returns whether it does.
    pub fn enable_msi(&self, message: Message) -> bool {
        let Some(msi) = Msi::find(self.reader()) else {
            return false;
        };
        let upper = (message.address >> 32) as u32;
        if upper != 0 && !msi.wide {
            return false;
        }
        // SAFETY: the registers of the capability, with a message that is an
        // interrupt for this computer; the device sends it only from the last
        // write on. One message out of the many it could send.
        unsafe {
            self.change(msi.offset, 0, layout::MSI_ENABLE | layout::MSI_COUNT);
            self.location.write32(msi.address_offset(), message.address as u32);
            if let Some(offset) = msi.upper_address_offset() {
                self.location.write32(offset, upper);
            }
            self.location.write32(msi.data_offset(), message.data);
            if let Some(offset) = msi.mask_offset() {
                self.change(offset, 0, 1);
            }
            self.change(msi.offset, layout::MSI_ENABLE, 0);
        }
        self.update_command(layout::COMMAND_INTERRUPT_DISABLE, 0);
        self.location.read32(msi.offset) & layout::MSI_ENABLE != 0
    }

    /// Has the device not interrupt by message.
    pub fn silence_messages(&self) {
        if let Some(msix) = MsiX::find(self.reader()) {
            // SAFETY: turns the messages of the device off.
            unsafe { self.change(msix.offset, 0, layout::MSI_X_ENABLE | layout::MSI_X_MASK_ALL) };
        }
        if let Some(msi) = Msi::find(self.reader()) {
            // SAFETY: likewise.
            unsafe { self.change(msi.offset, 0, layout::MSI_ENABLE) };
        }
    }

    /// Reads all that has been set in the configuration space of the device,
    /// so that it can be put back later.
    pub fn save(&self) -> Saved {
        let registers = layout::kept(self.reader()).map(|kept| (kept, self.location.read32(kept.offset))).collect();
        Saved {
            device: *self,
            registers,
        }
    }
}

/// A block of registers that a device has in memory.
struct Block {
    /// Where its address stands.
    offset: u8,
    size: u64,
    /// The address takes two registers.
    wide: bool,
    bar: Bar,
}

/// A device that sleeps and does not wake, and its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asleep(u8);

impl fmt::Display for Asleep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "it sleeps (power state D{}) and does not wake", self.0)
    }
}

/// How the configuration space of a device was at one moment.
pub struct Saved {
    device: Device,
    registers: Vec<(Kept, u32)>,
}

impl Saved {
    /// Where the device is.
    pub fn location(&self) -> Location {
        self.device.location
    }

    /// Puts the configuration space back to how it was. The device must not be
    /// at work. What is the same still is not written.
    pub fn restore(&self) {
        // A message that is half the old one and half the new would go
        // somewhere.
        self.device.silence_messages();
        let location = self.device.location;
        for &(kept, value) in &self.registers {
            if (location.read32(kept.offset) ^ value) & kept.bits != 0 {
                // SAFETY: the register held this value before, and the bits
                // that would do something are written as zeros.
                unsafe { location.write32(kept.offset, value & kept.bits) };
            }
        }
    }
}

/// Why the bus could not be enumerated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PciError {
    /// The configuration ports do not behave like mechanism #1.
    NoConfigMechanism,
    /// `enumerate` was called twice.
    AlreadyEnumerated,
}

impl fmt::Display for PciError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PciError::NoConfigMechanism => "configuration mechanism #1 does not respond",
            PciError::AlreadyEnumerated => "bus was already enumerated",
        })
    }
}

/// Checks that the configuration address port latches what is written to it.
fn config_mechanism_present() -> bool {
    let _guard = CONFIG_PORTS.lock();
    // SAFETY: the address port only selects a register; the previous value
    // is put back.
    unsafe {
        let previous = inl(CONFIG_ADDRESS);
        outl(CONFIG_ADDRESS, CONFIG_ENABLE);
        let latched = inl(CONFIG_ADDRESS);
        outl(CONFIG_ADDRESS, previous);
        latched == CONFIG_ENABLE
    }
}

fn read_function(location: Location) -> Option<(Device, bool)> {
    let vendor_id = location.read16(reg::VENDOR_ID);
    if vendor_id == NO_DEVICE {
        return None;
    }
    let raw_header = location.read8(reg::HEADER_TYPE);
    let header_type = raw_header & !layout::HEADER_MULTIFUNCTION;
    let device = Device {
        location,
        vendor_id,
        device_id: location.read16(reg::DEVICE_ID),
        class: location.read8(reg::CLASS),
        subclass: location.read8(reg::SUBCLASS),
        prog_if: location.read8(reg::PROG_IF),
        revision: location.read8(reg::REVISION),
        header_type,
        secondary_bus: (header_type == layout::HEADER_BRIDGE).then(|| location.read8(reg::SECONDARY_BUS)),
    };
    Some((device, raw_header & layout::HEADER_MULTIFUNCTION != 0))
}

/// Every function on a bus that answers.
fn functions_on(bus: u8) -> impl Iterator<Item = Device> {
    (0..32).flat_map(move |device| {
        let read = move |function| read_function(Location { bus, device, function });
        let first = read(0);
        let last = if first.is_some_and(|(_, multifunction)| multifunction) { 7 } else { 0 };
        first.into_iter().chain((1..=last).filter_map(read)).map(|(device, _)| device)
    })
}

/// Finds every function on every bus, and wakes the bridges on the way. Called once
/// during boot.
pub fn enumerate() -> Result<&'static [Device], PciError> {
    if !config_mechanism_present() {
        return Err(PciError::NoConfigMechanism);
    }
    #[cfg(feature = "sleeping-controllers")]
    played::put_to_sleep();
    let mut devices = Vec::new();
    for bus in 0..=u8::MAX {
        for found in functions_on(bus) {
            // The bus behind a bridge has a higher number than its own, so it is still to come.
            if let Some(behind) = found.secondary_bus.filter(|&behind| behind > bus) {
                found.open_way(behind);
            }
            devices.push(found);
        }
    }
    DEVICES.set(devices).map_err(|_| PciError::AlreadyEnumerated)?;
    Ok(self::devices())
}

/// The devices found by [`enumerate`]; empty before it has run.
pub fn devices() -> &'static [Device] {
    DEVICES.get().map_or(&[], Vec::as_slice)
}

/// The bridges that a device is behind, from the one next to it on. The bus behind a
/// bridge has a higher number than the one it is on; a bridge that the firmware did
/// not set up says otherwise and leads nowhere.
pub fn bridges_before(location: Location) -> impl Iterator<Item = &'static Device> {
    let mut bus = location.bus;
    core::iter::from_fn(move || {
        let bridge = devices().iter().find(|device| device.secondary_bus == Some(bus) && device.location.bus < bus)?;
        bus = bridge.location.bus;
        Some(bridge)
    })
}

/// The device at `location`, if [`enumerate`] has found one there.
pub fn device_at(location: Location) -> Option<&'static Device> {
    devices().iter().find(|device| device.location == location)
}
