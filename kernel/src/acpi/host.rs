//! The computer as the programs in the tables of the firmware see it: what
//! [`duffos_aml`] asks for, done on the hardware.
//!
//! These programs run with every right the kernel has, and nobody here has seen
//! them. So everything they do goes through this file, and what belongs to the
//! kernel is kept from them. What that is in this computer is gathered once
//! ([`KernelHost::new`]); the rules are in [`duffos_kcore::acpi_reach`]:
//!
//! * **Memory.** What the kernel uses and what is free, which includes the kernel
//!   itself, all stacks, the heap and the page tables; the registers of the I/O
//!   APICs and all of the addresses of the local APICs; the screen; the registers
//!   of the controllers of the disks; and what the processor has no address for.
//!   What belongs to the services of the firmware can be read, and so can the
//!   ACPI tables, which the kernel reads as well.
//! * **PCI configuration.** That of the controllers of the disks, by whichever way,
//!   and what the bridges before them let through.
//! * **Ports.** Those that Windows and Linux keep from the tables, too, and those of
//!   the controllers of the disks.
//! * **The memory of the clock.** The bytes with the date and the time can be read.
//!
//! What the tables read and write in the embedded controller goes to it as questions
//! ([`super::ec`]).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_aml::{Fault, Host, Space};
use duffos_fs::disk::Place as DiskPlace;
use duffos_kcore::acpi::{AddressSpace, FACS_GLOBAL_LOCK, FACS_LEN, GenericAddress, lock_given_back, lock_taken, parse_facs, parse_mcfg};
use duffos_kcore::acpi_reach::{CONFIG_BYTES, Guard, Place, Port, Reach, Span, Window};
use duffos_kcore::ec::Transaction;
use duffos_kcore::pci::{Bar, CLASS_STORAGE};

use super::ec::Controller;
use super::registers::{self, Reached};
use super::Acpi;
use crate::arch::{apic, cpu, port};
use crate::boot::origin;
use crate::drivers::{disk, framebuffer, pci, rtc, screen};
use crate::klog::log_info;
use crate::mm::memmap::{self, PAGE_SIZE, RegionKind};
use crate::mm::mmio::MmioRegion;
use crate::time::Deadline;
use crate::{task, time};

/// The addresses at which the processors reach their local APICs, and at which
/// devices interrupt by message.
const LOCAL_APICS: Span = Span::new(0xFEE0_0000, 0x10_0000);
/// At most so many pages of registers are mapped for the tables. A computer has
/// some tens of them, and a table that goes through all of its memory would use up
/// that of the kernel with page tables.
const MAX_PAGES: usize = 1024;
/// How long the lock that the firmware shares with the system is waited for.
const LOCK_TIMEOUT_MS: u64 = 1_000;
/// Bit of the PM1 control register that tells the firmware that the lock is free.
const PM1_LOCK_RELEASED: u16 = 1 << 2;
/// How many lines a table may write to the log for whoever wrote it.
const MAX_LINES: u32 = 32;

/// The lock that the firmware shares with the system: four bytes of its memory.
struct SharedLock {
    address: u64,
    /// Where the firmware is told that somebody has given it back.
    control: Option<GenericAddress>,
}

pub struct KernelHost {
    /// The first address the processor cannot form.
    end: u64,
    memory: Vec<(Span, Guard)>,
    /// What can be used as the memory it is, instead of as registers.
    cached: Vec<Span>,
    ports: Vec<Span>,
    windows: Vec<Window>,
    disks: Vec<Place>,
    bridges: Vec<Place>,
    /// The pages with registers that were mapped so far.
    pages: BTreeMap<u64, MmioRegion>,
    lock: Option<SharedLock>,
    /// Whether the tables have it just now.
    has_lock: bool,
    /// The embedded controller, once it was found.
    pub(super) controller: Option<Controller>,
    acpi: &'static Acpi,
    lines: u32,
    /// Whether the log says already that a port was passed over.
    passed_over: bool,
}

fn place_of(location: pci::Location) -> Place {
    Place { bus: location.bus, device: location.device, function: location.function }
}

/// The first address that the processor cannot form.
fn end_of_addresses() -> u64 {
    const USUAL_BITS: u32 = 36;
    let says = cpu::cpuid(0x8000_0000, 0).eax >= 0x8000_0008;
    let bits = if says { cpu::cpuid(0x8000_0008, 0).eax & 0xFF } else { USUAL_BITS };
    1 << bits.clamp(32, 52)
}

/// The controllers of the disks. That a disk is on USB is only known of the one the
/// system was started from: no other has been looked for yet.
fn disk_controllers() -> Vec<&'static pci::Device> {
    let started_from = match origin::start().map(|start| &start.origin.place) {
        Some(DiskPlace::Usb { pci, .. }) => Some(pci),
        _ => None,
    };
    let is_one = |device: &&pci::Device| {
        device.class == CLASS_STORAGE || device.is_usb_controller() && started_from == Some(&disk::pci_path(device.location))
    };
    pci::devices().iter().filter(is_one).collect()
}

impl KernelHost {
    /// Gathers what is where in this computer. `None` if the kernel does not know all
    /// of its memory: then it cannot say which of it is its own.
    pub fn new(acpi: &'static Acpi) -> Option<Self> {
        let map = memmap::get().filter(|map| map.reported_regions() == map.regions().len())?;
        let mut memory = Vec::from([(LOCAL_APICS, Guard::Closed), (Span::new(apic::address(), PAGE_SIZE), Guard::Closed)]);
        let mut cached = Vec::new();
        for region in map.regions() {
            let span = Span { start: region.start, end: region.end() };
            match region.kind {
                RegionKind::Usable | RegionKind::BootServices | RegionKind::Loader => memory.push((span, Guard::Closed)),
                // The kernel cannot write there itself: see `mm::paging`.
                RegionKind::RuntimeCode | RegionKind::RuntimeData => memory.push((span, Guard::ReadOnly)),
                RegionKind::AcpiReclaimable | RegionKind::AcpiNvs | RegionKind::Mmio | RegionKind::Reserved => {}
            }
            if region.cached && region.kind != RegionKind::Mmio {
                cached.push(span);
            }
        }
        let io_apics = acpi.madt.iter().flat_map(|madt| madt.io_apics());
        memory.extend(io_apics.map(|entry| (Span::new(u64::from(entry.address) & !(PAGE_SIZE - 1), PAGE_SIZE), Guard::Closed)));
        memory.extend(framebuffer::info().map(|info| (Span::new(info.base, info.size as u64), Guard::Closed)));
        let tables = acpi.tables().chain(&acpi.dsdt);
        memory.extend(tables.map(|table| (Span::new(table.address, table.bytes().len() as u64), Guard::ReadOnly)));

        let controllers = disk_controllers();
        let mut ports = Vec::new();
        // The registers of the display adapter as well, if the system has a driver for it.
        for device in controllers.iter().copied().chain(screen::device()) {
            let mut index = 0;
            while index < 6 {
                let bar = device.bar(index);
                index += 1;
                match bar {
                    Some(Bar::Memory { address, size, wide, .. }) => {
                        memory.push((Span::new(address, size), Guard::Closed));
                        index += u8::from(wide);
                    }
                    Some(Bar::Io { port, size }) => ports.push(Span::new(port.into(), size.into())),
                    None => {}
                }
            }
        }
        // The kernel knows the buses of the first segment alone, and so do its disks.
        let entries = acpi.find(b"MCFG").into_iter().flat_map(|table| parse_mcfg(table.bytes()));
        let windows = entries.filter(|entry| entry.segment == 0);
        let mut host = Self {
            end: end_of_addresses(),
            memory,
            cached,
            ports,
            windows: windows.map(|entry| Window { base: entry.base, first_bus: entry.first_bus, last_bus: entry.last_bus }).collect(),
            bridges: controllers.iter().flat_map(|device| pci::bridges_before(device.location)).map(|bridge| place_of(bridge.location)).collect(),
            disks: controllers.iter().map(|device| place_of(device.location)).collect(),
            pages: BTreeMap::new(),
            lock: None,
            has_lock: false,
            controller: None,
            acpi,
            lines: 0,
            passed_over: false,
        };
        // It is written to like anything else in memory, and only the firmware says
        // where it is.
        host.lock = shared_lock(acpi).filter(|lock| host.reach().memory(lock.address, size_of::<u32>() as u64, true));
        Some(host)
    }

    fn reach(&self) -> Reach<'_> {
        Reach {
            end: self.end,
            memory: &self.memory,
            ports: &self.ports,
            windows: &self.windows,
            disks: &self.disks,
            bridges: &self.bridges,
        }
    }

    /// Whether a driver may have the registers at `address` for itself, which only the tables tell
    /// of.
    pub(super) fn may_use(&self, address: u64, bytes: u64) -> bool {
        self.reach().memory(address, bytes, true)
    }

    /// A register of 8 bits that the tables tell of; `None` if it belongs to the kernel,
    /// or there is no way to it.
    pub(super) fn register(&self, register: &GenericAddress) -> Option<Reached> {
        let is_free = match register.space {
            AddressSpace::Io => self.reach().port(register.address) == Port::Open,
            AddressSpace::Memory => self.reach().memory(register.address, 1, true),
            _ => false,
        };
        Reached::narrow(register).filter(|_| is_free)
    }

    /// Asks the embedded controller something. If the firmware talks to it as well, with
    /// the lock that the two share.
    pub(super) fn ask_controller(&mut self, transaction: Transaction) -> Result<u8, Fault> {
        let mut controller = self.controller.take().ok_or(Fault::NoSuchSpace)?;
        // A field can have been declared with the lock, and then it is held already.
        let takes_lock = controller.needs_lock() && !self.has_lock;
        let answer = if takes_lock && !self.global_lock(true) { Err(controller.cannot_be_asked()) } else { controller.ask(transaction) };
        if takes_lock && self.has_lock {
            self.global_lock(false);
        }
        self.controller = Some(controller);
        answer
    }

    /// Reads or writes some of the 256 bytes of the controller, one after the other.
    fn controller_bytes(&mut self, address: u64, bytes: u8, transaction: impl Fn(u8, u8) -> Transaction) -> Result<u64, Fault> {
        let mut value = 0;
        for at in 0..bytes {
            let address = u8::try_from(address + u64::from(at)).map_err(|_| Fault::Refused)?;
            value |= u64::from(self.ask_controller(transaction(address, at))?) << (8 * at);
        }
        Ok(value)
    }

    /// The page with an address in it, and where in it the address is.
    fn page(&mut self, address: u64, bytes: u8, write: bool) -> Result<(&MmioRegion, usize), Fault> {
        if !address.is_multiple_of(bytes.into()) || !self.reach().memory(address, bytes.into(), write) {
            return Err(Fault::Refused);
        }
        let page = address & !(PAGE_SIZE - 1);
        if !self.pages.contains_key(&page) {
            if self.pages.len() == MAX_PAGES {
                return Err(Fault::Refused);
            }
            let is_memory = self.cached.iter().any(|span| (span.start..span.end).contains(&page));
            // SAFETY: the firmware's own tables use this memory. The kernel has no
            // reference to it but to the tables themselves, and `Reach` says no to
            // whoever wants to write to those.
            let memory = is_memory.then(|| unsafe { MmioRegion::memory(page, PAGE_SIZE as usize) }).flatten();
            let region = match memory {
                Some(region) => region,
                // SAFETY: what is there is no memory the kernel uses, which `Reach` has
                // looked at; the tables of the firmware know which registers it is.
                None => unsafe { MmioRegion::map(page, PAGE_SIZE as usize) }.map_err(|_| Fault::Refused)?,
            };
            self.pages.insert(page, region);
        }
        let region = self.pages.get(&page).ok_or(Fault::Refused)?;
        Ok((region, (address - page) as usize))
    }

    fn read_memory(&mut self, address: u64, bytes: u8) -> Result<u64, Fault> {
        let (region, offset) = self.page(address, bytes, false)?;
        Ok(match bytes {
            1 => region.read::<u8>(offset).into(),
            2 => region.read::<u16>(offset).into(),
            4 => region.read::<u32>(offset).into(),
            _ => region.read::<u64>(offset),
        })
    }

    fn write_memory(&mut self, address: u64, bytes: u8, value: u64) -> Result<(), Fault> {
        let (region, offset) = self.page(address, bytes, true)?;
        match bytes {
            1 => region.write(offset, value as u8),
            2 => region.write(offset, value as u16),
            4 => region.write(offset, value as u32),
            _ => region.write(offset, value),
        }
        Ok(())
    }

    /// What becomes of an access to several ports: all of it at once if nothing
    /// speaks against that.
    fn ports(&mut self, address: u64, bytes: u8) -> Result<Port, Fault> {
        let reach = self.reach();
        let each = |at: u8| reach.port(address.saturating_add(at.into()));
        if (0..bytes).any(|at| each(at) == Port::Kept) {
            return Err(Fault::Refused);
        }
        if (0..bytes).all(|at| each(at) == Port::Open) {
            return Ok(Port::Open);
        }
        if !self.passed_over {
            self.passed_over = true;
            log_info!("The tables of the firmware use port {address:#x}, which belongs to the system; it is passed over");
        }
        Ok(Port::PassedOver)
    }

    /// Whether the configuration of a function may be used there. `Err` with its
    /// address in memory for a register that the ports do not reach.
    fn configuration(&self, place: Place, register: u64, bytes: u8, write: bool) -> Result<Result<u8, u64>, Fault> {
        if !self.reach().config(place, register, bytes.into(), write) {
            return Err(Fault::Refused);
        }
        if let Ok(offset) = u8::try_from(register) {
            return Ok(Ok(offset));
        }
        let start = self.windows.iter().find_map(|window| window.address(place)).ok_or(Fault::NoSuchSpace)?;
        Ok(Err(start + register % CONFIG_BYTES))
    }
}

/// Reads as many ports side by side as there are bytes. `address` has been looked at.
fn read_ports(address: u64, bytes: u8) -> u64 {
    // SAFETY: the tables of the firmware ask for these ports, and none of them
    // belongs to the kernel. What reading them does, only they know.
    unsafe {
        match bytes {
            1 => port::inb(address as u16).into(),
            2 => port::inw(address as u16).into(),
            _ => port::inl(address as u16).into(),
        }
    }
}

fn write_ports(address: u64, bytes: u8, value: u64) {
    // SAFETY: as in `read_ports`.
    unsafe {
        match bytes {
            1 => port::outb(address as u16, value as u8),
            2 => port::outw(address as u16, value as u16),
            _ => port::outl(address as u16, value as u32),
        }
    }
}

/// Finds the lock in the memory of the firmware, if there is one.
fn shared_lock(acpi: &Acpi) -> Option<SharedLock> {
    let fadt = acpi.fadt.as_ref()?;
    let address = fadt.facs_address?;
    if !address.is_multiple_of(4) {
        return None;
    }
    // SAFETY: the FACS is memory that the firmware has set aside for this; both may
    // change it at any time, and it is only copied here.
    let region = unsafe { MmioRegion::memory(address, FACS_LEN) }?;
    let mut bytes = [0; FACS_LEN];
    for (offset, byte) in bytes.iter_mut().enumerate() {
        *byte = region.read(offset);
    }
    parse_facs(&bytes)?;
    Some(SharedLock { address: address + FACS_GLOBAL_LOCK as u64, control: fadt.pm1a_control })
}

impl SharedLock {
    fn word(&self) -> &AtomicU32 {
        // SAFETY: the address is that of the lock in the FACS, which was found to be
        // mapped and is a multiple of four. Nobody reads or writes these four bytes
        // but by this and by the firmware, which uses locked instructions as well.
        unsafe { AtomicU32::from_ptr(self.address as *mut u32) }
    }

    /// Takes it, waiting a while for the firmware if that has it.
    fn take(&self) -> bool {
        let deadline = Deadline::after_ms(LOCK_TIMEOUT_MS);
        loop {
            // The closure always gives a new value, so this cannot fail.
            let before = self.word().fetch_update(Ordering::AcqRel, Ordering::Acquire, |lock| Some(lock_taken(lock).0));
            if before.is_ok_and(|lock| lock_taken(lock).1) {
                return true;
            }
            if deadline.expired() {
                return false;
            }
            task::sleep_ms(time::MS_PER_TICK);
        }
    }

    fn give_back(&self) {
        let before = self.word().fetch_update(Ordering::AcqRel, Ordering::Acquire, |lock| Some(lock_given_back(lock).0));
        if before.is_ok_and(|lock| lock_given_back(lock).1)
            && let Some(control) = &self.control
            && let Some(value) = registers::read16(control)
        {
            registers::write16(control, value | PM1_LOCK_RELEASED);
        }
    }
}

impl Host for KernelHost {
    fn read(&mut self, space: Space, address: u64, bytes: u8) -> Result<u64, Fault> {
        match space {
            Space::Memory => self.read_memory(address, bytes),
            Space::Io => match self.ports(address, bytes)? {
                Port::Open => Ok(read_ports(address, bytes)),
                // Some of the bytes can still be ones that may be read.
                _ => Ok((0..bytes).rev().fold(0, |value, at| {
                    let address = address + u64::from(at);
                    let byte = if self.reach().port(address) == Port::Open { read_ports(address, 1) } else { 0 };
                    value << 8 | byte
                })),
            },
            Space::PciConfig { bus, device, function } => {
                match self.configuration(Place { bus, device, function }, address, bytes, false)? {
                    Ok(offset) => Ok(pci::config_read(pci::Location { bus, device, function }, offset, bytes).into()),
                    Err(address) => self.read_memory(address, bytes),
                }
            }
            Space::EmbeddedControl => self.controller_bytes(address, bytes, |address, _| Transaction::read(address)),
            Space::Cmos => rtc::cmos_read(address).map(u64::from).ok_or(Fault::Refused),
        }
    }

    fn write(&mut self, space: Space, address: u64, bytes: u8, value: u64) -> Result<(), Fault> {
        match space {
            Space::Memory => self.write_memory(address, bytes, value),
            Space::Io => {
                match self.ports(address, bytes)? {
                    Port::Open => write_ports(address, bytes, value),
                    _ => {
                        for at in 0..bytes {
                            let address = address + u64::from(at);
                            if self.reach().port(address) == Port::Open {
                                write_ports(address, 1, value >> (8 * at));
                            }
                        }
                    }
                }
                Ok(())
            }
            Space::PciConfig { bus, device, function } => {
                match self.configuration(Place { bus, device, function }, address, bytes, true)? {
                    // SAFETY: the tables of the firmware know this register, and it is
                    // none of what the kernel has set up for its disks.
                    Ok(offset) => unsafe { pci::config_write(pci::Location { bus, device, function }, offset, bytes, value as u32) },
                    Err(address) => return self.write_memory(address, bytes, value),
                }
                Ok(())
            }
            Space::EmbeddedControl => {
                self.controller_bytes(address, bytes, |address, at| Transaction::write(address, (value >> (8 * at)) as u8)).map(drop)
            }
            Space::Cmos => rtc::cmos_write(address, value as u8).then_some(()).ok_or(Fault::Refused),
        }
    }

    fn sleep_ms(&mut self, ms: u64) {
        task::sleep_ms(ms);
    }

    fn stall_us(&mut self, us: u64) {
        time::delay_us(us);
    }

    fn now_100ns(&mut self) -> u64 {
        time::microseconds(time::stamp()) * 10
    }

    fn global_lock(&mut self, take: bool) -> bool {
        // Without a FACS there is nobody to share it with.
        let Some(lock) = &self.lock else { return true };
        if take {
            self.has_lock = lock.take();
            return self.has_lock;
        }
        lock.give_back();
        self.has_lock = false;
        true
    }

    fn table(&mut self, number: usize) -> Option<&'static [u8]> {
        self.acpi.tables().chain(&self.acpi.dsdt).nth(number).map(|table| table.bytes())
    }

    fn debug(&mut self, text: &str) {
        self.lines += 1;
        if self.lines <= MAX_LINES {
            log_info!("The firmware says: {text}");
        }
    }
}
