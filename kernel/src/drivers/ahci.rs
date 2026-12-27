//! AHCI driver: SATA disks behind an AHCI host bus adapter.
//!
//! The driver does what DuffOS needs to read and write sectors, and no more:
//!
//! * One command at a time per port, always in command slot 0. No native command
//!   queuing is used.
//! * The controller interrupts when a port has done its command, by message or by
//!   its line, and the task that waits sleeps until then
//!   ([`crate::drivers::waiting`]).
//! * Data passes through a 64 KiB bounce buffer owned by the driver, because
//!   the buffers of its callers live in the kernel heap, which is not
//!   physically contiguous.
//! * The controller is not reset. The firmware has just brought up the links
//!   (it loaded the kernel from one of the disks), so every port is stopped,
//!   which also detaches it from memory the firmware gave it, and the ports
//!   with a device are pointed at the driver's own memory and started again.
//! * A port whose link is not up at that moment counts as empty. There is no
//!   hot-plug.
//! * If the firmware has left the controller asleep, it begins anew when it is
//!   woken, and so do the links. They are waited for then.
//!
//! Register and structure layouts follow the AHCI specification, revision
//! 1.3.1. Nothing here is specific to one controller model.

use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_fs::block::{BlockDevice, BlockError, Sectors};
use duffos_fs::disk::{About, Disk};
use duffos_kcore::ata::{self, COMMAND_FIS_BYTES, FlushCommand, IDENTIFY_BYTES, Identity, IdentifyError, command};
use duffos_kcore::pci::{Bar, COMMAND_BUS_MASTER, COMMAND_INTERRUPT_DISABLE, COMMAND_MEMORY};

use crate::arch::cpu;
use crate::drivers::pci;
use crate::drivers::waiting::{self, Listening};
use crate::irq::{Interrupts, Kinds};
use crate::mm::dma::DmaBuffer;
use crate::mm::mmio::MmioRegion;
use crate::mm::paging::MapError;
use crate::sync::{Signal, SpinLock};
use crate::time::{self, Deadline};

// --- Host registers ---------------------------------------------------------

const HOST_CAP: usize = 0x00;
const HOST_GHC: usize = 0x04;
/// Which ports have interrupted: a bit for each. Writing a one takes it back.
const HOST_IS: usize = 0x08;
const HOST_PI: usize = 0x0C;
const HOST_VS: usize = 0x10;
const HOST_CAP2: usize = 0x24;
const HOST_BOHC: usize = 0x28;

/// CAP: the controller accepts 64-bit addresses.
const CAP_S64A: u32 = 1 << 31;
/// GHC: interrupts enabled.
const GHC_IE: u32 = 1 << 1;
/// GHC: the controller is in AHCI mode.
const GHC_AE: u32 = 1 << 31;
/// CAP2: the firmware/OS handoff protocol is implemented.
const CAP2_BOH: u32 = 1 << 0;
/// BOHC: the firmware owns the controller.
const BOHC_BOS: u32 = 1 << 0;
/// BOHC: the operating system owns the controller.
const BOHC_OOS: u32 = 1 << 1;
/// BOHC: the firmware is busy finishing its commands.
const BOHC_BB: u32 = 1 << 4;

/// Offset of the first port's registers, and the size of each port's block.
const PORT_BASE: usize = 0x100;
const PORT_SIZE: usize = 0x80;
const MAX_PORTS: u8 = 32;

// --- Port registers ---------------------------------------------------------

const PORT_CLB: usize = 0x00;
const PORT_CLBU: usize = 0x04;
const PORT_FB: usize = 0x08;
const PORT_FBU: usize = 0x0C;
/// Why the port has interrupted. Writing a one takes the bit back.
const PORT_IS: usize = 0x10;
/// Which of these reasons make it interrupt.
const PORT_IE: usize = 0x14;
const PORT_CMD: usize = 0x18;
const PORT_TFD: usize = 0x20;
const PORT_SIG: usize = 0x24;
const PORT_SSTS: usize = 0x28;
const PORT_SCTL: usize = 0x2C;
const PORT_SERR: usize = 0x30;
const PORT_CI: usize = 0x38;

/// CMD: process the command list.
const CMD_ST: u32 = 1 << 0;
/// CMD: spin the device up.
const CMD_SUD: u32 = 1 << 1;
/// CMD: power the device on.
const CMD_POD: u32 = 1 << 2;
/// CMD: store received FISes.
const CMD_FRE: u32 = 1 << 4;
/// CMD: FIS reception is running.
const CMD_FR: u32 = 1 << 14;
/// CMD: the command list is being processed.
const CMD_CR: u32 = 1 << 15;

const TFD_ERR: u32 = 1 << 0;
const TFD_DRQ: u32 = 1 << 3;
const TFD_BSY: u32 = 1 << 7;

/// IS: the device has said how its command ended.
const IS_REGISTERS: u32 = 1 << 0;
/// IS: the same for a command that moves its data without DMA, as IDENTIFY does.
const IS_PIO: u32 = 1 << 1;
/// IS: the bits that report a failed command (interface fatal error, host
/// bus data error, host bus fatal error, task file error).
const IS_ERRORS: u32 = 1 << 27 | 1 << 28 | 1 << 29 | 1 << 30;

/// SSTS: the device detection field, and its value for "device present and
/// link established".
const SSTS_DET: u32 = 0xF;
const SSTS_DET_READY: u32 = 3;
/// SSTS: no device has shown itself.
const SSTS_DET_NOTHING: u32 = 0;
/// SCTL: the detection control field; writing 1 resets the link.
const SCTL_DET: u32 = 0xF;

const SIG_ATAPI: u32 = 0xEB14_0101;
const SIG_ENCLOSURE: u32 = 0xC33C_0101;
const SIG_MULTIPLIER: u32 = 0x9669_0101;

// --- Driver memory ----------------------------------------------------------

/// Layout of the page that holds what the controller reads for one port:
/// the command list (32 headers of 32 bytes), the area for received FISes
/// (256 bytes) and the table of command 0 (FIS, then data buffer entries).
const COMMAND_LIST_OFFSET: usize = 0x000;
const RECEIVED_FIS_OFFSET: usize = 0x400;
const COMMAND_TABLE_OFFSET: usize = 0x800;
const BUFFER_ENTRY_OFFSET: usize = COMMAND_TABLE_OFFSET + 0x80;
const BUFFER_ENTRY_BYTES: usize = 16;
const STRUCTURES_BYTES: usize = 4096;

/// Size of the bounce buffer, and so the most one command moves: a whole number
/// of sectors, whichever size those of the disk have.
const BOUNCE_BYTES: usize = 64 * 1024;

/// After a sleep of the controller: how long a device has to show itself, and how long the link to
/// one that has may take.
const LINK_SHOWN_MS: u64 = 300;
const LINK_UP_MS: u64 = 2_000;
const ENGINE_TIMEOUT_MS: u64 = 500;
const READY_TIMEOUT_MS: u64 = 5_000;
const IO_TIMEOUT_MS: u64 = 10_000;
/// Flushing a cache or stopping a spindle may take a disk a long time.
const FLUSH_TIMEOUT_MS: u64 = 30_000;
/// How long a command that was under way when the kernel panicked is waited for.
const LAST_COMMAND_TIMEOUT_MS: u64 = 2_000;

/// What the log calls a controller.
const WHAT: &str = "AHCI controller";
/// Of the two ways to send messages, the older one: the controllers of computers
/// have it. One that has only the other pulls its line.
const KINDS: Kinds = Kinds { msi_x: false, msi: true };

/// The controllers that interrupt, for the handler. The place in the list is the
/// number that goes with it.
static INTERRUPTING: SpinLock<Vec<Arc<Interrupting>>> = SpinLock::new("ahci-interrupt", Vec::new());

/// A controller that interrupts, and its ports with a disk.
struct Interrupting {
    regs: MmioRegion,
    ports: Vec<Arc<Events>>,
    /// Raised by every interrupt of the controller, whatever it was about.
    arrived: Signal,
    listening: Listening,
}

/// Takes from every port that has interrupted why it has, and has the task that
/// waits for it look. Returns whether any has: something else on the line of the
/// controller may have been it.
fn on_interrupt(context: usize) -> bool {
    let controller = INTERRUPTING.lock().get(context).cloned();
    let Some(Interrupting { regs, ports, arrived, listening }) = controller.as_deref() else {
        return false;
    };
    let interrupted = regs.read32(HOST_IS);
    let mut any = false;
    for port in ports {
        any |= port.on_interrupt(interrupted & port.bit != 0);
    }
    if any {
        listening.has_interrupted();
        arrived.raise();
    }
    any
}

/// What has happened on a port, for the interrupt handler and for the task that
/// waits for the port.
struct Events {
    host: MmioRegion,
    regs: MmioRegion,
    /// The bit of the port in the registers of the controller.
    bit: u32,
    /// Everything the port has reported since the last command was given, as in
    /// its register.
    seen: SpinLock<u32>,
    /// The task that waits was faster than the interrupt, which is still to come and
    /// finds nothing.
    was_faster: AtomicBool,
    /// Raised by the interrupt.
    happened: Signal,
}

impl Events {
    /// Takes what the port has to report out of its register, and returns all of it
    /// since the last [`Self::forget`]. `by_who_waits` is whether the task that waits
    /// does it, and not the handler.
    ///
    /// The controller sends the next interrupt only when both registers are clear,
    /// first that of the port, and pulls its line until then.
    fn take(&self, by_who_waits: bool) -> u32 {
        let mut seen = self.seen.lock();
        let new = self.regs.read32(PORT_IS);
        if new != 0 {
            if by_who_waits {
                // Before the registers are clear: on another processor the handler can
                // look at them the moment they are, and has to know why.
                self.was_faster.store(true, Ordering::SeqCst);
            }
            self.regs.write32(PORT_IS, new);
            self.host.write32(HOST_IS, self.bit);
            *seen |= new;
        }
        *seen
    }

    /// What the port has reported since the last [`Self::forget`], for whoever waits:
    /// it looks at the port itself, so that nothing is lost with an interrupt that
    /// does not arrive.
    fn collect(&self) -> u32 {
        self.take(true)
    }

    /// The controller may have interrupted, and says whether it was for this port.
    /// Returns whether it was, also if nothing is left of it.
    fn on_interrupt(&self, reported: bool) -> bool {
        if reported {
            self.take(false);
            self.happened.raise();
        }
        self.was_faster.swap(false, Ordering::SeqCst) || reported
    }

    /// Nothing that was reported until now is about the next command.
    fn forget(&self) {
        let mut seen = self.seen.lock();
        self.regs.write32(PORT_IS, u32::MAX);
        self.host.write32(HOST_IS, self.bit);
        *seen = 0;
    }
}

/// Waits until `done` returns true, for at most `timeout_ms`.
fn wait_until(timeout_ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Deadline::after_ms(timeout_ms);
    loop {
        if done() {
            return true;
        }
        if deadline.expired() {
            return done();
        }
        cpu::pause();
    }
}

/// Why a controller could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AhciError {
    /// The controller sleeps and could not be woken.
    Asleep(pci::Asleep),
    /// BAR 5, which locates the registers, is missing or not a memory BAR.
    NoRegisterBlock,
    /// The register block is too small to hold even one port.
    RegisterBlockTooSmall(u64),
    Map(MapError),
    /// The firmware did not hand the controller over.
    FirmwareKeepsControl,
}

impl fmt::Display for AhciError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AhciError::Asleep(error) => error.fmt(f),
            AhciError::NoRegisterBlock => f.write_str("BAR 5 does not describe a register block"),
            AhciError::RegisterBlockTooSmall(size) => write!(f, "register block of {size} bytes is too small"),
            AhciError::Map(error) => write!(f, "cannot map the registers: {error}"),
            AhciError::FirmwareKeepsControl => f.write_str("firmware did not release the controller"),
        }
    }
}

/// Why a port with a device on it could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortError {
    /// The port did not stop processing commands.
    EngineStuck,
    OutOfMemory,
    /// The device stayed busy.
    NotReady,
    /// The IDENTIFY DEVICE command failed.
    Identify(BlockError),
    /// The device answered, but DuffOS cannot use it as a disk.
    Unusable(IdentifyError),
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortError::EngineStuck => f.write_str("port did not stop its command engine"),
            PortError::OutOfMemory => f.write_str("no memory below 4 GiB for the port's buffers"),
            PortError::NotReady => f.write_str("device stays busy"),
            PortError::Identify(error) => write!(f, "identification failed: {error}"),
            PortError::Unusable(error) => write!(f, "{error}"),
        }
    }
}

/// What was found on an implemented port.
pub enum PortOutcome {
    /// No device, or no link to it.
    Empty,
    Disk(AhciDisk),
    /// A device that is not a disk; the text says what it is.
    Other(&'static str),
    Failed(PortError),
}

/// Version of the AHCI specification a controller implements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version(pub u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0 >> 16, (self.0 >> 8) & 0xFF)?;
        match self.0 & 0xFF {
            0 => Ok(()),
            patch => write!(f, ".{patch}"),
        }
    }
}

/// An initialized controller and what its ports hold.
pub struct Host {
    regs: MmioRegion,
    pub version: Version,
    /// Number of ports the controller implements.
    pub port_count: u32,
    pub command_slots: u32,
    pub wide_addresses: bool,
    /// Whether the firmware owned the controller and had to release it.
    pub taken_from_firmware: bool,
    pub ports: Vec<(u8, PortOutcome)>,
}

/// Asks the firmware to release the controller, if it implements the
/// handoff protocol. Returns whether the firmware owned it.
fn take_from_firmware(regs: &MmioRegion) -> Result<bool, AhciError> {
    if regs.read32(HOST_CAP2) & CAP2_BOH == 0 {
        return Ok(false);
    }
    let owned_by_firmware = regs.read32(HOST_BOHC) & BOHC_BOS != 0;
    regs.write32(HOST_BOHC, regs.read32(HOST_BOHC) | BOHC_OOS);
    let released = || regs.read32(HOST_BOHC) & BOHC_BOS == 0;
    // The firmware has 25 ms to answer, and 2 s more if it says it is busy.
    if !wait_until(25, released) && !(regs.read32(HOST_BOHC) & BOHC_BB != 0 && wait_until(2_000, released)) {
        return Err(AhciError::FirmwareKeepsControl);
    }
    Ok(owned_by_firmware)
}

/// Has the ports of a controller that begins anew look for their devices, and waits until
/// they have found them. Nothing on a port says that it is empty, so an empty one takes
/// all the time that a device has to show itself.
fn bring_up_links(ports: &[(u8, MmioRegion)]) {
    for (_, regs) in ports {
        // A controller can have been made to wait with this, so that not all disks start to
        // turn at once.
        regs.write32(PORT_CMD, regs.read32(PORT_CMD) | CMD_POD | CMD_SUD);
    }
    let shown = Deadline::after_ms(LINK_SHOWN_MS);
    wait_until(LINK_UP_MS, || {
        ports.iter().all(|(_, regs)| match regs.read32(PORT_SSTS) & SSTS_DET {
            SSTS_DET_READY => true,
            SSTS_DET_NOTHING => shown.expired(),
            _ => false,
        })
    });
}

/// Takes over an AHCI controller and probes its ports.
pub fn init(device: &pci::Device) -> Result<Host, AhciError> {
    let has_slept = device.rouse(WHAT).map_err(AhciError::Asleep)?;
    let Some(Bar::Memory { address, size, .. }) = device.bar(5) else {
        return Err(AhciError::NoRegisterBlock);
    };
    if size < (PORT_BASE + PORT_SIZE) as u64 {
        return Err(AhciError::RegisterBlockTooSmall(size));
    }
    // The device must answer at its registers and may transfer data by
    // itself. It does not pull its line before somebody listens there.
    device.update_command(COMMAND_MEMORY | COMMAND_BUS_MASTER | COMMAND_INTERRUPT_DISABLE, 0);
    let mapped = size.min((PORT_BASE + MAX_PORTS as usize * PORT_SIZE) as u64) as usize;
    // SAFETY: BAR 5 of an AHCI controller locates its register block, and
    // this driver is the only code that touches it.
    let regs = unsafe { MmioRegion::map(address, mapped) }.map_err(AhciError::Map)?;

    let taken_from_firmware = take_from_firmware(&regs)?;
    regs.write32(HOST_GHC, regs.read32(HOST_GHC) | GHC_AE);
    regs.write32(HOST_GHC, regs.read32(HOST_GHC) & !GHC_IE);

    let capabilities = regs.read32(HOST_CAP);
    let implemented = regs.read32(HOST_PI);
    // A port beyond the end of the register block cannot be driven.
    let registers_of = |port: u8| Some((port, regs.subregion(PORT_BASE + port as usize * PORT_SIZE, PORT_SIZE)?));
    let found: Vec<(u8, MmioRegion)> =
        (0..MAX_PORTS).filter(|port| implemented & (1 << port) != 0).filter_map(registers_of).collect();
    if has_slept {
        bring_up_links(&found);
    }
    let ports = found.into_iter().map(|(port, port_regs)| (port, AhciDisk::probe(&regs, port, port_regs))).collect();
    Ok(Host {
        version: Version(regs.read32(HOST_VS)),
        port_count: implemented.count_ones(),
        command_slots: ((capabilities >> 8) & 0x1F) + 1,
        wide_addresses: capabilities & CAP_S64A != 0,
        taken_from_firmware,
        ports,
        regs,
    })
}

impl Host {
    /// Has the controller interrupt from now on, if it has a disk and if that
    /// works. The interrupts of all ports are one.
    pub fn let_interrupt(&mut self, device: &pci::Device) {
        let mut disks: Vec<&mut AhciDisk> = self
            .ports
            .iter_mut()
            .filter_map(|(_, outcome)| if let PortOutcome::Disk(disk) = outcome { Some(disk) } else { None })
            .collect();
        if disks.is_empty() {
            return;
        }
        let controller = Arc::new(Interrupting {
            regs: self.regs.clone(),
            ports: disks.iter().map(|disk| disk.port.events.clone()).collect(),
            arrived: Signal::new(),
            listening: Listening::new(WHAT, device.location),
        });
        // Until now nobody was to be interrupted, so nothing is still to come.
        for port in &controller.ports {
            port.was_faster.store(false, Ordering::Relaxed);
        }
        let context = {
            let mut list = INTERRUPTING.lock();
            list.push(controller.clone());
            list.len() - 1
        };
        let Some(irq) = waiting::attach(WHAT, device, KINDS, on_interrupt, context) else {
            return;
        };
        // No port interrupts at this moment, but the firmware may have left behind
        // that one has, perhaps one without a disk that nobody looks at. Some
        // controllers send a message only when the first bit is set, and with such
        // a bit there would never be a first one.
        self.regs.write32(HOST_IS, u32::MAX);
        for disk in &mut disks {
            disk.port.events.forget();
            disk.port.regs.write32(PORT_IE, IS_REGISTERS | IS_PIO | IS_ERRORS);
            disk.port.interrupts = irq.interrupts();
            disk.port.controller = Some(controller.clone());
        }
        self.regs.write32(HOST_GHC, self.regs.read32(HOST_GHC) | GHC_IE);
        // A command that changes nothing. The disk has answered it before, and
        // whatever it says this time, it interrupts.
        let _ = disks[0].port.identify();
        if waiting::has_arrived(WHAT, device, irq, &controller.arrived).is_none() {
            self.regs.write32(HOST_GHC, self.regs.read32(HOST_GHC) & !GHC_IE);
            for disk in disks {
                disk.port.interrupts = Interrupts::NONE;
            }
        }
    }
}

/// Stops command processing and FIS reception on a port.
fn stop_engine(regs: &MmioRegion) -> bool {
    let command = regs.read32(PORT_CMD);
    if command & (CMD_ST | CMD_CR | CMD_FRE | CMD_FR) == 0 {
        return true;
    }
    regs.write32(PORT_CMD, command & !CMD_ST);
    if !wait_until(ENGINE_TIMEOUT_MS, || regs.read32(PORT_CMD) & CMD_CR == 0) {
        return false;
    }
    regs.write32(PORT_CMD, regs.read32(PORT_CMD) & !CMD_FRE);
    wait_until(ENGINE_TIMEOUT_MS, || regs.read32(PORT_CMD) & CMD_FR == 0)
}

/// Direction and size of the data that goes with a command.
#[derive(Clone, Copy)]
enum Transfer {
    None,
    /// The device fills this many bytes of the bounce buffer.
    FromDevice(usize),
    /// The device takes this many bytes from the bounce buffer.
    ToDevice(usize),
}

/// A started port: its registers and the memory it shares with the driver.
struct Port {
    regs: MmioRegion,
    events: Arc<Events>,
    /// Whether the controller interrupts when the port has done a command.
    interrupts: Interrupts,
    /// The controller, once it was to interrupt.
    controller: Option<Arc<Interrupting>>,
    structures: DmaBuffer,
    bounce: DmaBuffer,
}

impl Drop for Port {
    fn drop(&mut self) {
        // The memory may only be reused once the controller has let go of it.
        if !stop_engine(&self.regs) {
            self.structures.abandon();
            self.bounce.abandon();
        }
    }
}

impl Port {
    /// Points a stopped port at memory of the driver and starts it.
    fn start(regs: MmioRegion, events: Events) -> Result<Self, PortError> {
        let (Some(structures), Some(bounce)) = (DmaBuffer::new(STRUCTURES_BYTES), DmaBuffer::new(BOUNCE_BYTES))
        else {
            return Err(PortError::OutOfMemory);
        };
        // From here on, dropping the port stops it before the memory is freed.
        let port = Self {
            regs,
            events: Arc::new(events),
            interrupts: Interrupts::NONE,
            controller: None,
            structures,
            bounce,
        };
        let regs = &port.regs;
        let command_list = port.structures.phys() + COMMAND_LIST_OFFSET as u64;
        let received_fis = port.structures.phys() + RECEIVED_FIS_OFFSET as u64;
        regs.write32(PORT_CLB, command_list as u32);
        regs.write32(PORT_CLBU, (command_list >> 32) as u32);
        regs.write32(PORT_FB, received_fis as u32);
        regs.write32(PORT_FBU, (received_fis >> 32) as u32);
        regs.write32(PORT_SERR, u32::MAX);
        port.events.forget();
        regs.write32(PORT_CMD, regs.read32(PORT_CMD) | CMD_FRE | CMD_POD | CMD_SUD);
        if !wait_until(READY_TIMEOUT_MS, || regs.read32(PORT_TFD) & (TFD_BSY | TFD_DRQ) == 0) {
            return Err(PortError::NotReady);
        }
        regs.write32(PORT_CMD, regs.read32(PORT_CMD) | CMD_ST);
        Ok(port)
    }

    /// Runs one command and waits for it to finish.
    fn execute(
        &mut self,
        fis: &[u8; COMMAND_FIS_BYTES],
        transfer: Transfer,
        timeout_ms: u64,
    ) -> Result<(), BlockError> {
        let (bytes, to_device) = match transfer {
            Transfer::None => (0, false),
            Transfer::FromDevice(bytes) => (bytes, false),
            Transfer::ToDevice(bytes) => (bytes, true),
        };
        if bytes > BOUNCE_BYTES || bytes % 2 != 0 {
            return Err(BlockError::OutOfRange);
        }

        // The command table: the command FIS and one entry that describes
        // the data buffer.
        self.structures.clear(COMMAND_TABLE_OFFSET, 0x80 + BUFFER_ENTRY_BYTES);
        self.structures.write(COMMAND_TABLE_OFFSET, fis);
        if bytes > 0 {
            let buffer = self.bounce.phys();
            let mut entry = [0u8; BUFFER_ENTRY_BYTES];
            entry[0..4].copy_from_slice(&(buffer as u32).to_le_bytes());
            entry[4..8].copy_from_slice(&((buffer >> 32) as u32).to_le_bytes());
            // The length is stored minus one.
            entry[12..16].copy_from_slice(&(bytes as u32 - 1).to_le_bytes());
            self.structures.write(BUFFER_ENTRY_OFFSET, &entry);
        }

        // Command header 0: FIS length in 32-bit words, direction, number of
        // buffer entries, and where the table is.
        let table = self.structures.phys() + COMMAND_TABLE_OFFSET as u64;
        let flags = (COMMAND_FIS_BYTES / 4) as u16 | if to_device { 1 << 6 } else { 0 };
        let mut header = [0u8; 32];
        header[0..2].copy_from_slice(&flags.to_le_bytes());
        header[2..4].copy_from_slice(&((bytes > 0) as u16).to_le_bytes());
        header[8..12].copy_from_slice(&(table as u32).to_le_bytes());
        header[12..16].copy_from_slice(&((table >> 32) as u32).to_le_bytes());
        self.structures.write(COMMAND_LIST_OFFSET, &header);

        self.events.forget();
        self.regs.write32(PORT_CI, 1);

        let deadline = Deadline::after_ms(timeout_ms);
        let mut in_vain = false;
        let outcome = loop {
            // The clock is looked at first: if other tasks had the processor until
            // the time was over, there is one more look at what has happened.
            let late = deadline.expired();
            // A failed command stays set in CI, so errors are looked at before it.
            if self.events.collect() & IS_ERRORS != 0 {
                break Err(BlockError::DeviceError);
            }
            if self.regs.read32(PORT_CI) & 1 == 0 {
                break if self.regs.read32(PORT_TFD) & TFD_ERR != 0 { Err(BlockError::DeviceError) } else { Ok(()) };
            }
            if late {
                break Err(BlockError::Timeout);
            }
            in_vain = waiting::rest(&self.events.happened, self.interrupts.arrive());
        };
        if let Some(controller) = self.controller.as_ref().filter(|_| in_vain && outcome != Err(BlockError::Timeout)) {
            controller.listening.found_by_looking();
        }
        match outcome {
            Ok(()) => {}
            // The device has not answered. It may still do so later, and
            // that answer must not be taken for the one to a later
            // command, so the device is made to drop what it is doing.
            Err(BlockError::Timeout) => self.recover(true),
            Err(_) => self.recover(false),
        }
        outcome
    }

    /// Asks the device what it is. The answer is in the bounce buffer then.
    fn identify(&mut self) -> Result<(), BlockError> {
        let fis = ata::command_fis(command::IDENTIFY_DEVICE, 0, 0);
        self.execute(&fis, Transfer::FromDevice(IDENTIFY_BYTES), IO_TIMEOUT_MS)
    }

    /// Gets the port ready for commands after a panic, whatever it was doing.
    /// Nothing it reports leads to an interrupt any more. Returns whether the device
    /// is there and takes commands.
    fn take_over(&mut self) -> bool {
        self.events.seen.break_open();
        self.interrupts = Interrupts::NONE;
        self.regs.write32(PORT_IE, 0);
        // A command that is under way is done in a moment, and then the disk is as
        // good as new. One that does not end is broken off with the link.
        let is_done = || self.regs.read32(PORT_CI) == 0 || self.events.collect() & IS_ERRORS != 0;
        let done = wait_until(LAST_COMMAND_TIMEOUT_MS, is_done);
        self.recover(!done);
        self.regs.read32(PORT_SSTS) & SSTS_DET == SSTS_DET_READY
            && self.regs.read32(PORT_TFD) & (TFD_BSY | TFD_DRQ) == 0
    }

    /// Brings the port back to a state in which it accepts commands, after
    /// one failed or did not finish (AHCI 1.3.1, section 6.2.2.1). With
    /// `reset_link` the link to the device is reset in any case, which
    /// makes the device abort every command it still has.
    fn recover(&mut self, reset_link: bool) {
        let regs = &self.regs;
        regs.write32(PORT_CMD, regs.read32(PORT_CMD) & !CMD_ST);
        wait_until(ENGINE_TIMEOUT_MS, || regs.read32(PORT_CMD) & CMD_CR == 0);
        regs.write32(PORT_SERR, u32::MAX);
        self.events.forget();
        if reset_link || regs.read32(PORT_TFD) & (TFD_BSY | TFD_DRQ) != 0 {
            // A busy device does not take commands, and only a reset of
            // the link gets it out of that state.
            let control = regs.read32(PORT_SCTL) & !SCTL_DET;
            regs.write32(PORT_SCTL, control | 1);
            time::delay_us(1_500);
            regs.write32(PORT_SCTL, control);
            wait_until(1_000, || regs.read32(PORT_SSTS) & SSTS_DET == SSTS_DET_READY);
            regs.write32(PORT_SERR, u32::MAX);
            wait_until(READY_TIMEOUT_MS, || regs.read32(PORT_TFD) & (TFD_BSY | TFD_DRQ) == 0);
        }
        regs.write32(PORT_CMD, regs.read32(PORT_CMD) | CMD_ST);
    }
}

/// A SATA disk on an AHCI port.
pub struct AhciDisk {
    port: Port,
    identity: Identity,
}

impl AhciDisk {
    /// Takes over one port of the controller with the registers `host` and starts
    /// the disk on it, if there is one.
    fn probe(host: &MmioRegion, number: u8, regs: MmioRegion) -> PortOutcome {
        // Whatever the firmware wanted to hear of, nobody listens to it now.
        regs.write32(PORT_IE, 0);
        // Every port is stopped first, with or without a device: the firmware
        // may have left it running on memory that is no longer the firmware's.
        if !stop_engine(&regs) {
            return PortOutcome::Failed(PortError::EngineStuck);
        }
        if regs.read32(PORT_SSTS) & SSTS_DET != SSTS_DET_READY {
            return PortOutcome::Empty;
        }
        let events = Events {
            host: host.clone(),
            regs: regs.clone(),
            bit: 1 << number,
            seen: SpinLock::new("ahci-port", 0),
            was_faster: AtomicBool::new(false),
            happened: Signal::new(),
        };
        let mut port = match Port::start(regs, events) {
            Ok(port) => port,
            Err(error) => return PortOutcome::Failed(error),
        };
        match port.regs.read32(PORT_SIG) {
            SIG_ATAPI => return PortOutcome::Other("ATAPI device (optical drive)"),
            SIG_ENCLOSURE => return PortOutcome::Other("enclosure management bridge"),
            SIG_MULTIPLIER => return PortOutcome::Other("port multiplier"),
            // A disk, or a signature that got lost: asking the device tells.
            _ => {}
        }

        if let Err(error) = port.identify() {
            return PortOutcome::Failed(PortError::Identify(error));
        }
        let mut data = [0u8; IDENTIFY_BYTES];
        port.bounce.read(0, &mut data);
        match ata::parse_identify(&data) {
            Ok(identity) => PortOutcome::Disk(AhciDisk { port, identity }),
            Err(error) => PortOutcome::Failed(PortError::Unusable(error)),
        }
    }

    /// What the disk said about itself.
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    fn sectors(&self) -> Sectors {
        Sectors {
            count: self.identity.sectors,
            bytes: self.identity.sector_bytes,
        }
    }
}

impl Disk for AhciDisk {
    fn about(&self) -> About {
        About {
            model: self.identity.model.to_string(),
            serial: self.identity.serial.to_string(),
            removable: false,
        }
    }

    fn stop(&mut self, power_off: bool) -> Result<&'static str, BlockError> {
        let flushed = self.flush();
        // A disk that is told beforehand parks its heads in an orderly way
        // instead of doing an emergency retract when the power goes away.
        let parked = if power_off {
            let fis = ata::command_fis(command::STANDBY_IMMEDIATE, 0, 0);
            self.port.execute(&fis, Transfer::None, FLUSH_TIMEOUT_MS)
        } else {
            Ok(())
        };
        let stopped = stop_engine(&self.port.regs);
        self.port.regs.write32(PORT_IE, 0);
        flushed?;
        parked?;
        if !stopped {
            return Err(BlockError::Timeout);
        }
        Ok(if power_off { "write cache flushed, put on standby" } else { "write cache flushed" })
    }

    fn emergency(&mut self) -> bool {
        self.port.take_over()
    }
}

impl BlockDevice for AhciDisk {
    fn sector_count(&self) -> u64 {
        self.sectors().units()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.identity.sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let mut first = self.sectors().first_of(lba, buffer.len())?;
        for chunk in buffer.chunks_mut(BOUNCE_BYTES) {
            let sectors = (chunk.len() / self.identity.sector_bytes as usize) as u16;
            let fis = ata::command_fis(command::READ_DMA_EXT, first, sectors);
            self.port.execute(&fis, Transfer::FromDevice(chunk.len()), IO_TIMEOUT_MS)?;
            self.port.bounce.read(0, chunk);
            first += sectors as u64;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let mut first = self.sectors().first_of(lba, data.len())?;
        for chunk in data.chunks(BOUNCE_BYTES) {
            let sectors = (chunk.len() / self.identity.sector_bytes as usize) as u16;
            self.port.bounce.write(0, chunk);
            let fis = ata::command_fis(command::WRITE_DMA_EXT, first, sectors);
            self.port.execute(&fis, Transfer::ToDevice(chunk.len()), IO_TIMEOUT_MS)?;
            first += sectors as u64;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        let code = match self.identity.flush {
            FlushCommand::FlushExt => command::FLUSH_CACHE_EXT,
            FlushCommand::Flush => command::FLUSH_CACHE,
            FlushCommand::None => return Ok(()),
        };
        self.port.execute(&ata::command_fis(code, 0, 0), Transfer::None, FLUSH_TIMEOUT_MS)
    }
}
