//! xHCI driver: the USB host controller of current PCs.
//!
//! The driver does what DuffOS needs to talk to its devices, and no more:
//!
//! * The controller is taken from the firmware, stopped, reset and set up
//!   from nothing, with memory of the driver.
//! * The controller writes what happens to its event ring and interrupts, by
//!   message or by its line ([`let_interrupt`]). The handler takes the events out
//!   of the ring, passes reports on, and raises the [`Signal`] of whoever waits for
//!   a command, a transfer or a port; that task sleeps meanwhile. An interrupt
//!   can get lost, so it looks at the ring itself after a hundredth of a second,
//!   and the system tick does once a second.
//! * If the controller has no interrupt that the system can route, or one that
//!   does not arrive, the tick looks at the ring a hundred times a second, and
//!   whoever waits looks as often as it can.
//! * One command at a time, and one transfer at a time per endpoint, of up to
//!   1 MiB. A control or bulk transfer is started and waited for; an interrupt
//!   endpoint that carries the reports of a keyboard, a mouse or a hub is
//!   asked again as soon as it has delivered one.
//! * Sound, video and the frames of a network adapter do not wait for the driver:
//!   for them an endpoint has many packets under way at a time ([`stream`]).
//! * A device behind a hub is a device like any other: the controller finds the
//!   way there by itself, once it knows where the device is and which of the
//!   others are hubs. If a slow device is behind a fast hub, that hub talks to
//!   it, and the driver has a little more to do when a transfer fails
//!   ([`forget_failed_transfer`]).
//! * An interface can be put into another of its settings, with other endpoints
//!   ([`set_interface`]).
//! * A program that drives a device itself says how long it waits, can be ended
//!   meanwhile, and wants to know how far a transfer came ([`limited`]).
//! * What USB 3 calls the streams of a bulk endpoint is not used.
//!
//! Everything the controller and the driver share lies in [`DmaBuffer`]s,
//! and the registers are reached through [`MmioRegion`]s, so the only
//! unsafe step is mapping the register block. The layouts of registers and
//! structures come from `duffos_kcore::xhci` and follow the xHCI
//! specification, revision 1.2. Nothing here is specific to one controller
//! model.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_kcore::pci::{Bar, COMMAND_BUS_MASTER, COMMAND_INTERRUPT_DISABLE, COMMAND_MEMORY};
use duffos_kcore::unheard::{self, Unheard};
use duffos_kcore::usb::path::Path;
use duffos_kcore::usb::{self, Setup, Speed, TransferType, hub};
use duffos_kcore::xhci::{
    self as layout, ALL_CAPABILITY_WORDS, BcdVersion, CAPABILITY_WORDS, CONTEXT_WORDS, CONTROL_ENDPOINT, Capabilities,
    Chain, Consumer, EndpointKind, EndpointSetup, Event, HubSetup, Link, MAX_CHAIN, PortStatus, Producer, Protocol,
    SlotSetup, TRB_BYTES, Translator, Trb, completion, endpoint_state, extended, interrupt_interval, isochronous_interval,
};

use crate::arch::cpu;
use crate::drivers::pci;
use crate::irq::{self, Irq, Kinds, Mode};
use crate::klog::log_warn;
use crate::mm::dma::DmaBuffer;
use crate::mm::mmio::MmioRegion;
use crate::mm::paging::MapError;
use crate::room;
use crate::sync::{Mutex, Signal};
use crate::time::{self, Deadline};

use super::topology::Place;

use self::limited::Limit;
use self::stream::Queue;

pub mod limited;
pub mod stream;

// --- Operational registers ----------------------------------------------------

const OP_USBCMD: usize = 0x00;
const OP_USBSTS: usize = 0x04;
const OP_PAGESIZE: usize = 0x08;
const OP_CRCR: usize = 0x18;
const OP_DCBAAP: usize = 0x30;
const OP_CONFIG: usize = 0x38;
/// Offset of the first port's registers, and the size of each port's block.
const OP_PORTS: usize = 0x400;
const PORT_BYTES: usize = 0x10;

/// USBCMD: the controller works on its rings.
const CMD_RUN: u32 = 1 << 0;
/// USBCMD: reset the controller.
const CMD_RESET: u32 = 1 << 1;
/// USBCMD: the controller may raise interrupts.
const CMD_INTERRUPTS: u32 = 1 << 2;
/// USBSTS: the controller has stopped.
const STS_HALTED: u32 = 1 << 0;
/// USBSTS: a serious error on the side of the computer.
const STS_HOST_ERROR: u32 = 1 << 2;
/// USBSTS: an interrupter has an interrupt pending; cleared by writing a one.
const STS_EVENT: u32 = 1 << 3;
/// USBSTS: the controller is not ready to have its registers written.
const STS_NOT_READY: u32 = 1 << 11;
/// USBSTS: a serious error inside the controller.
const STS_CONTROLLER_ERROR: u32 = 1 << 12;
/// CONFIG: the field that holds the number of device slots in use.
const CONFIG_SLOTS: u32 = 0xFF;

// --- Runtime registers of interrupter 0 ----------------------------------------

const RT_IMAN: usize = 0x20;
const RT_IMOD: usize = 0x24;
const RT_ERSTSZ: usize = 0x28;
const RT_ERSTBA: usize = 0x30;
const RT_ERDP: usize = 0x38;
const RUNTIME_BYTES: usize = 0x40;

/// IMAN: an interrupt is pending; cleared by writing a one.
const IMAN_PENDING: u32 = 1 << 0;
/// IMAN: this interrupter may interrupt.
const IMAN_ENABLE: u32 = 1 << 1;
/// IMOD: the least time between two interrupts, 40 microseconds in steps of
/// 250 ns. Nobody notices so short a delay, and a disk that is busy cannot
/// keep the processor busy with interrupts.
const IMOD_INTERVAL: u32 = 160;
/// ERDP: the driver is busy with the event ring; cleared by writing a one.
/// Until then the controller does not interrupt again.
const ERDP_BUSY: u64 = 1 << 3;

// --- Sizes and times ------------------------------------------------------------

/// The driver maps no more of a register block than this.
const MAX_REGISTER_BYTES: u64 = 1 << 20;
/// Most device slots the driver switches on. Every device takes one, and so
/// does every hub.
const MAX_SLOTS: u8 = 64;
/// TRBs in the command ring and in each transfer ring: one page.
const RING_TRBS: usize = 256;
/// Where in a TRB its last word begins, which has the cycle bit.
const TRB_CONTROL: usize = 12;
/// TRBs in the event ring. A fast stream fills eight every millisecond, and a
/// controller that does not interrupt is only looked at every ten.
const EVENT_TRBS: usize = 1024;
/// After how many events the controller is told that their places are free.
const EVENTS_PER_PASS: usize = 64;
/// Most such passes in one go, so that a controller that floods the ring cannot
/// keep the system busy with interrupts masked.
const PASSES: usize = 8;
/// Size of the buffer a device gets for the data of control transfers. It gets
/// a larger one when it is asked for more, see [`make_room`].
const CONTROL_DATA_BYTES: usize = 4096;
/// Longest report an interrupt endpoint is asked for: what fits into the
/// largest packet there is, and as much as `duffos-hid` lets a report have.
const MAX_REPORT_BYTES: usize = 1024;
/// The page size the driver works with, and its bit in the PAGESIZE register.
const PAGE_BYTES: usize = 4096;
const PAGESIZE_4K: u32 = 1 << 0;

/// What the log calls a controller.
const WHAT: &str = "USB controller";
const HALT_TIMEOUT_MS: u64 = 1_000;
const RESET_TIMEOUT_MS: u64 = 5_000;
const HANDOFF_TIMEOUT_MS: u64 = 1_000;
const COMMAND_TIMEOUT_MS: u64 = 5_000;
/// The time the USB specification gives a device for a control request.
const CONTROL_TIMEOUT_MS: u64 = 5_000;
/// How long the first interrupt may take, which the controller is asked for.
const INTERRUPT_TIMEOUT_MS: u64 = 100;
/// How long whoever waits for an interrupt sleeps before it looks at the event
/// ring itself.
const LOOK_AGAIN_MS: u64 = 10;
/// So many seconds in a row the system tick may be the first to see what a controller has to
/// say that interrupts. After that it is said not to interrupt any more.
const SECONDS_UNHEARD: u32 = 4;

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

/// Writes a 64-bit register: the lower half first, as the controller
/// expects it.
fn write64(regs: &MmioRegion, offset: usize, value: u64) {
    regs.write32(offset, value as u32);
    regs.write32(offset + 4, (value >> 32) as u32);
}

/// Why a controller could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XhciError {
    /// The controller sleeps and could not be woken.
    Asleep(pci::Asleep),
    /// BAR 0, which locates the registers, is missing or not a memory BAR.
    NoRegisterBlock,
    Map(MapError),
    /// The capability registers describe something the block cannot hold.
    BadLayout(&'static str),
    /// The controller cannot work with pages of 4 KiB.
    PageSize(u32),
    /// The controller did not stop when it was told to.
    DoesNotStop,
    /// The controller did not come out of its reset.
    ResetTimeout,
    OutOfMemory,
    /// The controller did not start to run.
    DoesNotStart,
}

impl fmt::Display for XhciError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            XhciError::Asleep(error) => error.fmt(f),
            XhciError::NoRegisterBlock => f.write_str("BAR 0 does not describe a register block"),
            XhciError::Map(error) => write!(f, "cannot map the registers: {error}"),
            XhciError::BadLayout(what) => write!(f, "its capability registers make no sense ({what})"),
            XhciError::PageSize(sizes) => write!(f, "it does not work with 4 KiB pages (page size register {sizes:#x})"),
            XhciError::DoesNotStop => f.write_str("it did not stop"),
            XhciError::ResetTimeout => f.write_str("it did not finish its reset"),
            XhciError::OutOfMemory => f.write_str("no memory below 4 GiB for its structures"),
            XhciError::DoesNotStart => f.write_str("it did not start to run"),
        }
    }
}

/// Why a command or a transfer did not do what it was meant to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbError {
    /// The device is no longer connected.
    Removed,
    /// The device refused the request.
    Stall,
    /// The transfer failed; the completion code of the controller says how.
    Transfer(u8),
    /// The device did not answer in time.
    Timeout,
    /// Whoever wanted the transfer does not want it any more.
    CalledOff,
    /// The controller refused a command; its completion code says why.
    Command(u8),
    /// What an endpoint wants in every one of its periods does not fit onto the
    /// bus beside what the others have.
    Bandwidth,
    /// The controller has stopped working, or was stopped.
    Controller,
    OutOfMemory,
    /// The endpoint could not be put back into use after a failed transfer.
    Endpoint,
    /// The device has no such endpoint, or the endpoint is busy.
    Misuse,
}

impl fmt::Display for UsbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UsbError::Removed => f.write_str("device is no longer connected"),
            UsbError::Stall => f.write_str("device refused the request (stall)"),
            UsbError::Transfer(code) => write!(f, "transfer failed ({})", completion::name(*code)),
            UsbError::Timeout => f.write_str("device did not answer in time"),
            UsbError::CalledOff => f.write_str("it was called off"),
            UsbError::Command(code) => write!(f, "controller refused the command ({})", completion::name(*code)),
            UsbError::Bandwidth => f.write_str("bus has no room for it"),
            UsbError::Controller => f.write_str("host controller does not work any more"),
            UsbError::OutOfMemory => f.write_str("no memory below 4 GiB for its buffers"),
            UsbError::Endpoint => f.write_str("endpoint could not be put back into use after a failed transfer"),
            UsbError::Misuse => f.write_str("request does not fit the device"),
        }
    }
}

impl UsbError {
    /// The error of a transfer that has ended with this completion code.
    fn of_transfer(code: u8) -> Self {
        match code {
            completion::STALL => UsbError::Stall,
            code => UsbError::Transfer(code),
        }
    }
}

/// How the controller came from the firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handoff {
    /// The firmware did not own the controller.
    NotOwned,
    /// The firmware owned it and let go when asked.
    Released,
    /// The firmware owned it and did not answer; it was taken anyway.
    Taken,
}

/// What [`init`] found out about a controller.
#[derive(Debug, Clone, Copy)]
pub struct HostInfo {
    pub version: BcdVersion,
    pub ports: u8,
    /// Device slots the controller has, and how many of them are in use.
    pub slots: u8,
    pub slots_enabled: u8,
    pub wide_addresses: bool,
    pub context_bytes: usize,
    /// Pages of memory the controller asked for, for its own use.
    pub scratchpad_pages: usize,
    pub handoff: Handoff,
}

/// Names a device: the controller, its slot there, and a number that tells
/// the device apart from one that had the same slot before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId {
    pub host: u8,
    slot: u8,
    serial: u32,
}

/// A ring the driver writes and the controller reads: the command ring or
/// the transfer ring of an endpoint.
struct Ring {
    memory: DmaBuffer,
    producer: Producer,
}

impl Ring {
    fn new() -> Option<Self> {
        let mut ring = Self {
            memory: DmaBuffer::new(RING_TRBS * TRB_BYTES)?,
            producer: Producer::new(RING_TRBS),
        };
        ring.write_link(Link { cycle: false, chained: false });
        Some(ring)
    }

    /// Address of the first TRB.
    fn base(&self) -> u64 {
        self.memory.phys()
    }

    fn write_link(&mut self, link: Link) {
        let trb = Trb::link(self.base()).with_chain(link.chained).with_cycle(link.cycle);
        self.write(self.producer.link_index(), trb);
        self.hand_over(self.producer.link_index(), trb);
    }

    /// Writes a TRB, all but the word that says that it is new.
    fn write(&mut self, index: usize, trb: Trb) {
        self.memory.write(index * TRB_BYTES, &trb.to_bytes()[..TRB_CONTROL]);
    }

    /// Writes that word. The controller may be at work on the ring and look at the
    /// TRB at this very moment.
    fn hand_over(&mut self, index: usize, trb: Trb) {
        self.memory.write_word(index * TRB_BYTES + TRB_CONTROL, trb.control);
    }

    /// Appends the TRBs of one transfer and passes their addresses to `placed`.
    /// The controller looks at them when the doorbell of the ring is rung, or
    /// when it comes to them. The first is handed over last, so that it never
    /// finds a part of a transfer.
    fn push_all(&mut self, trbs: impl Iterator<Item = Trb>, mut placed: impl FnMut(u64)) {
        let mut first = None;
        for trb in trbs {
            let place = self.producer.place(trb.is_chained());
            if let Some(link) = place.link {
                self.write_link(link);
            }
            let trb = trb.with_cycle(place.cycle);
            self.write(place.index, trb);
            if first.is_none() {
                first = Some((place.index, trb));
            } else {
                self.hand_over(place.index, trb);
            }
            placed(self.base() + (place.index * TRB_BYTES) as u64);
        }
        if let Some((index, trb)) = first {
            self.hand_over(index, trb);
        }
    }

    /// Appends a TRB that is a transfer or a command of its own, and returns its
    /// address.
    fn push(&mut self, trb: Trb) -> u64 {
        let mut pointer = 0;
        self.push_all([trb].into_iter(), |address| pointer = address);
        pointer
    }

    /// Empties the ring. The controller has to be told to start again at
    /// its first TRB.
    fn reset(&mut self) {
        self.memory.clear(0, RING_TRBS * TRB_BYTES);
        self.producer = Producer::new(RING_TRBS);
        self.write_link(Link { cycle: false, chained: false });
    }
}

/// The ring the controller writes and the driver reads.
struct EventRing {
    memory: DmaBuffer,
    /// The table that tells the controller where the ring is.
    table: DmaBuffer,
    consumer: Consumer,
}

impl EventRing {
    fn new() -> Option<Self> {
        // At a multiple of its size, so that it does not cross a boundary of 64 KiB.
        let memory = DmaBuffer::aligned(EVENT_TRBS * TRB_BYTES, EVENT_TRBS * TRB_BYTES)?;
        let mut table = DmaBuffer::new(16)?;
        let mut entry = [0u8; 16];
        entry[0..8].copy_from_slice(&memory.phys().to_le_bytes());
        entry[8..12].copy_from_slice(&(EVENT_TRBS as u32).to_le_bytes());
        table.write(0, &entry);
        Some(Self {
            memory,
            table,
            consumer: Consumer::new(EVENT_TRBS),
        })
    }
}

/// A transfer the controller is working on, and where its TRBs are.
enum Transfer {
    Control {
        /// The data stage, if there is one.
        data: Option<u64>,
        /// The last one, which ends the transfer.
        status: u64,
        /// Bytes of data the transfer was to move, and those it has moved.
        data_bytes: u32,
        transferred: u32,
    },
    Data { chain: Chain, trbs: [u64; MAX_CHAIN] },
}

impl Transfer {
    /// Takes what the controller says about the TRB at `pointer`. Returns how the
    /// transfer has ended, if that was its end.
    fn settle(&mut self, code: u8, residual: u32, pointer: u64) -> Option<Result<usize, UsbError>> {
        if !matches!(code, completion::SUCCESS | completion::SHORT_PACKET) {
            return Some(Err(UsbError::of_transfer(code)));
        }
        match self {
            Transfer::Control { data, status, data_bytes, transferred } => {
                if *data == Some(pointer) {
                    // The status stage follows.
                    *transferred = data_bytes.saturating_sub(residual);
                }
                (*status == pointer).then_some(Ok(*transferred as usize))
            }
            Transfer::Data { chain, trbs } => {
                // It can be one of an earlier transfer that ended early: the
                // controller may speak of the end of that one twice.
                let index = trbs[..chain.count()].iter().position(|&trb| trb == pointer)?;
                let is_over = index + 1 == chain.count() || code == completion::SHORT_PACKET || residual != 0;
                is_over.then(|| Ok(chain.moved(index, residual)))
            }
        }
    }

    /// How many bytes it had moved, if the controller says that it has stopped at the
    /// TRB at `pointer`.
    fn moved_when_stopped(&self, code: u8, length: u32, pointer: u64) -> Option<usize> {
        let Transfer::Data { chain, trbs } = self else {
            return None;
        };
        let index = trbs[..chain.count()].iter().position(|&trb| trb == pointer)?;
        Some(chain.moved_when_stopped(index, code, length))
    }
}

/// What is done with a report of an interrupt endpoint: the device, the index
/// of the endpoint, and the report. Returns whether the USB task has to do
/// something about the device.
///
/// This runs while the controllers are locked and interrupts are masked, so it
/// has to be short, and must not ask a controller for anything.
pub type OnReport = fn(DeviceId, u8, &[u8]) -> bool;

/// The buffer of an interrupt endpoint whose reports are passed on as they
/// come in.
struct ReportBuffer {
    memory: DmaBuffer,
    /// A report, once it is there, where the device cannot change it any more
    /// while it is read. As long as the longest that is asked for.
    copy: Vec<u8>,
    /// Who gets the reports, if somebody wants them at the moment.
    listener: Option<OnReport>,
    /// The completion code of a transfer that failed, until the endpoint
    /// is put back into use.
    failed: Option<u8>,
}

/// An endpoint of a device.
struct Endpoint {
    /// Its index in the device context.
    index: u8,
    kind: EndpointKind,
    /// The interface it belongs to; `None` for the control endpoint.
    interface: Option<u8>,
    max_packet: u16,
    max_burst: u8,
    /// The most bytes it moves in one of its periods, if it has any.
    period_bytes: u16,
    ring: Ring,
    transfer: Option<Transfer>,
    /// How the last transfer ended, until the task that started it asks.
    outcome: Option<Result<usize, UsbError>>,
    /// Raised when there is an outcome, and when there never will be one
    /// because the device or the controller is gone.
    over: Arc<Signal>,
    report: Option<ReportBuffer>,
    /// Its packets, if it has many of them under way at a time.
    stream: Option<Box<Queue>>,
    /// Where the bytes of a program are while they are on their way
    /// ([`limited`]). It belongs to the endpoint because the controller may still
    /// write to it when the program is gone already.
    room: Option<DmaBuffer>,
    /// How many bytes its transfer had moved when the controller was told to stop,
    /// until somebody asks.
    stopped_after: Option<usize>,
    /// Set when the endpoint could not be stopped after a failure: the
    /// controller may still be using its ring and the buffer of its last
    /// transfer.
    broken: bool,
}

impl Endpoint {
    /// The endpoint every device has from the beginning.
    fn control() -> Option<Self> {
        Some(Self {
            index: CONTROL_ENDPOINT,
            kind: EndpointKind::Control,
            interface: None,
            max_packet: 0,
            max_burst: 0,
            period_bytes: 0,
            ring: Ring::new()?,
            transfer: None,
            outcome: None,
            over: Arc::new(Signal::new()),
            report: None,
            stream: None,
            room: None,
            stopped_after: None,
            broken: false,
        })
    }

    fn new(spec: &EndpointSpec) -> Option<Self> {
        let report = match spec.report_bytes {
            0 => None,
            bytes => Some(ReportBuffer {
                memory: DmaBuffer::new(MAX_REPORT_BYTES)?,
                copy: vec![0; bytes],
                listener: None,
                failed: None,
            }),
        };
        Some(Self {
            index: spec.index(),
            kind: spec.kind,
            interface: Some(spec.interface),
            max_packet: spec.max_packet,
            max_burst: spec.max_burst,
            period_bytes: spec.period_bytes,
            report,
            ..Self::control()?
        })
    }

    /// Queues a transfer to or from memory, for a controller of this version.
    fn queue(&mut self, chain: Chain, version: BcdVersion) {
        let mut trbs = [0; MAX_CHAIN];
        let mut places = trbs.iter_mut();
        self.ring.push_all(chain.trbs(version), |pointer| {
            if let Some(place) = places.next() {
                *place = pointer;
            }
        });
        self.transfer = Some(Transfer::Data { chain, trbs });
    }

    /// Asks an interrupt endpoint for its next report.
    fn queue_report(&mut self, version: BcdVersion) -> bool {
        let report = self.report.as_ref().map(|report| (report.memory.phys(), report.copy.len()));
        let Some(chain) = report.and_then(|(buffer, length)| Chain::new(buffer, length, self.max_packet)) else {
            return false;
        };
        self.queue(chain, version);
        true
    }

    /// Whether the controller is at work on it, or may be at any moment.
    fn is_busy(&self) -> bool {
        self.transfer.is_some() || self.stream.is_some()
    }

    fn abandon(&mut self) {
        self.ring.memory.abandon();
        if let Some(report) = self.report.as_mut() {
            report.memory.abandon();
        }
        if let Some(stream) = self.stream.as_mut() {
            stream.abandon();
        }
        if let Some(room) = self.room.as_mut() {
            room.abandon();
        }
    }
}

/// Where a device is connected, and how.
#[derive(Debug, Clone, Copy)]
pub struct Connection {
    pub place: Place,
    /// The hub it is connected to; `None` for a port of the controller.
    pub hub: Option<DeviceId>,
    pub speed: Speed,
    /// The speed as the port of the controller numbers it, or would.
    pub speed_id: u8,
}

/// What the driver keeps about a device slot.
struct Slot {
    serial: u32,
    path: Path,
    /// The speed of the device, as its port numbers it.
    speed_id: u8,
    speed: Speed,
    /// For a slow device behind a fast hub: that hub, and the port of it that
    /// leads to the device.
    translator: Option<(DeviceId, u8)>,
    /// What the controller has been told about a hub.
    hub: Option<HubSetup>,
    /// Whoever holds it carries out a control transfer on the device. There is
    /// one for each device, so one that does not answer keeps nobody from
    /// asking a hub what has changed there.
    control_turn: Arc<Mutex<()>>,
    context_bytes: usize,
    /// The device context, which the controller writes.
    output: DmaBuffer,
    /// The input context, which carries the parameters of commands.
    input: DmaBuffer,
    /// Data stage of control transfers.
    control_data: DmaBuffer,
    endpoints: Vec<Endpoint>,
    /// Endpoints that the controller is being told about at this moment.
    coming: Vec<Endpoint>,
    /// Highest endpoint index the controller knows of.
    highest_endpoint: u8,
    /// Set as soon as the device is known to be gone, or is being let go.
    removed: bool,
    /// Memory of a driver that has ended, which a transfer may still go to
    /// ([`leave_memory`]).
    left: Vec<DmaBuffer>,
}

impl Slot {
    fn endpoint(&mut self, index: u8) -> Result<&mut Endpoint, UsbError> {
        if self.removed {
            return Err(UsbError::Removed);
        }
        self.endpoints.iter_mut().find(|endpoint| endpoint.index == index).ok_or(UsbError::Misuse)
    }

    fn write_input(&mut self, offset: usize, words: &[u32; CONTEXT_WORDS]) {
        self.input.write(offset, &layout::context_bytes(words));
    }

    /// Starts an input context that drops and adds the given contexts (a
    /// bit per context, bit 0 for the slot). The slot context is filled in.
    fn prepare_input(&mut self, drop: u32, add: u32, highest_endpoint: u8) {
        self.input.clear(0, layout::input_context_bytes(self.context_bytes));
        self.write_input(0, &layout::input_control(drop, add));
        let slot = layout::slot_context(&SlotSetup {
            speed_id: self.speed_id,
            entries: highest_endpoint,
            path: self.path,
            translator: self.translator.map(|(hub, port)| Translator { slot: hub.slot, port }),
            hub: self.hub,
        });
        self.write_input(layout::input_slot_offset(self.context_bytes), &slot);
    }

    fn write_input_endpoint(&mut self, index: u8, setup: &EndpointSetup) {
        let offset = layout::input_endpoint_offset(self.context_bytes, index);
        self.write_input(offset, &layout::endpoint_context(setup));
    }

    /// A word that the controller has written about the device.
    fn output_word(&mut self, offset: usize) -> u32 {
        let mut word = [0u8; 4];
        self.output.read(offset, &mut word);
        u32::from_le_bytes(word)
    }

    /// The state of an endpoint as the controller sees it.
    fn endpoint_state(&mut self, index: u8) -> u8 {
        endpoint_state(self.output_word(layout::device_endpoint_offset(self.context_bytes, index)))
    }

    /// Has everybody who waits for a transfer of the device look again.
    fn wake_waiting(&self) {
        for endpoint in &self.endpoints {
            endpoint.over.raise();
            if let Some(stream) = &endpoint.stream {
                stream.tell(0);
            }
        }
    }

    /// Keeps all memory of the slot out of circulation: the controller may
    /// still use it.
    fn abandon(&mut self) {
        self.output.abandon();
        self.input.abandon();
        self.control_data.abandon();
        self.left.iter_mut().for_each(DmaBuffer::abandon);
        for endpoint in self.endpoints.iter_mut().chain(&mut self.coming) {
            endpoint.abandon();
        }
    }
}

/// An endpoint to add to a device, besides its control endpoint.
#[derive(Debug, Clone, Copy)]
pub struct EndpointSpec {
    /// The number of the interface it belongs to.
    interface: u8,
    /// The address of the endpoint, as its descriptor gives it.
    address: u8,
    kind: EndpointKind,
    max_packet: u16,
    max_burst: u8,
    /// How many bursts beyond the first an isochronous endpoint of USB 3 has in a
    /// period.
    extra_bursts: u8,
    /// How long its periods are, if it has any, as `duffos_kcore::xhci` gives it,
    /// and the most bytes it moves in one.
    interval: u8,
    period_bytes: u16,
    /// For an interrupt endpoint whose reports are to be passed on: the
    /// size of a report. Zero for other endpoints.
    report_bytes: usize,
}

impl EndpointSpec {
    /// An endpoint of an interface of a device that is connected at `speed`. `None`
    /// for a further control endpoint: no device that there is a driver for has one.
    pub fn new(speed: Speed, interface: u8, endpoint: &usb::Endpoint) -> Option<Self> {
        let kind = match (endpoint.transfer_type(), endpoint.is_in()) {
            (TransferType::Control, _) => return None,
            (TransferType::Isochronous, false) => EndpointKind::IsochronousOut,
            (TransferType::Isochronous, true) => EndpointKind::IsochronousIn,
            (TransferType::Bulk, false) => EndpointKind::BulkOut,
            (TransferType::Bulk, true) => EndpointKind::BulkIn,
            (TransferType::Interrupt, false) => EndpointKind::InterruptOut,
            (TransferType::Interrupt, true) => EndpointKind::InterruptIn,
        };
        Some(Self {
            interface,
            address: endpoint.address,
            kind,
            max_packet: endpoint.packet_size(),
            max_burst: endpoint.burst(speed),
            extra_bursts: endpoint.extra_bursts(speed),
            interval: match endpoint.transfer_type() {
                TransferType::Isochronous => isochronous_interval(speed, endpoint.interval),
                TransferType::Interrupt => interrupt_interval(speed, endpoint.interval),
                _ => 0,
            },
            period_bytes: endpoint.period_bytes(speed),
            report_bytes: 0,
        })
    }

    /// The same interrupt endpoint as one whose reports are passed on. They have up
    /// to `bytes` bytes, as far as is known yet (see [`expect_reports`]).
    pub fn with_reports(self, bytes: usize) -> Self {
        Self {
            report_bytes: bytes.clamp(1, MAX_REPORT_BYTES),
            ..self
        }
    }

    /// The address of the endpoint, as its descriptor gives it.
    pub fn address(&self) -> u8 {
        self.address
    }

    /// Whether [`limited::send`] or [`limited::receive`] is for it.
    pub fn is_for_transfers(&self) -> bool {
        !matches!(self.kind, EndpointKind::Control) && !self.kind.is_isochronous()
    }

    /// Whether it sends to the computer at a steady pace, and a [`stream::Stream`] is for it.
    pub fn is_for_streams(&self) -> bool {
        matches!(self.kind, EndpointKind::IsochronousIn)
    }

    /// The most bytes that an endpoint with periods moves in one, and how many of them there are in
    /// a second: one at least.
    pub fn period_bytes(&self) -> u16 {
        self.period_bytes
    }

    pub fn periods_per_second(&self) -> u32 {
        (8000 >> self.interval.min(12)).max(1)
    }

    /// The largest packet of the endpoint, in bytes.
    pub fn packet_bytes(&self) -> usize {
        self.max_packet.max(1).into()
    }

    /// The index of the endpoint in the device context, which is also how
    /// the driver names it.
    pub fn index(&self) -> u8 {
        layout::endpoint_index(self.address, self.address & 0x80 != 0)
    }
}

/// A running controller.
pub struct Host {
    index: u8,
    location: pci::Location,
    capabilities: Capabilities,
    operational: MmioRegion,
    runtime: MmioRegion,
    doorbells: MmioRegion,
    protocols: Vec<Protocol>,
    slots_enabled: u8,
    /// The table through which the controller finds the device contexts.
    device_contexts: DmaBuffer,
    /// Memory the controller asked for: the list of its pages, and the pages.
    scratchpad: Option<(DmaBuffer, DmaBuffer)>,
    commands: Ring,
    events: EventRing,
    /// The last command that finished: its address, completion code and slot.
    command_done: Option<(u64, u8, u8)>,
    /// The slots in use, by slot number.
    slots: Vec<Option<Slot>>,
    next_serial: u32,
    /// Its interrupt, if it has one that arrives.
    irq: Option<Irq>,
    /// Set when it has interrupted for the first time.
    has_interrupted: bool,
    /// Whether it still does.
    unheard: Unheard,
    /// Set when the last look at the event ring ended before the ring did.
    behind: bool,
    /// Set when the controller reported a fatal error or stopped answering.
    failed: bool,
    /// Set when the driver has stopped the controller.
    stopped: bool,
    /// Set when it did not give up a slot when it was told to.
    keeps_slot: bool,
}

/// Follows the list of extended capabilities: takes the controller from
/// the firmware and collects which ports speak which version of USB.
fn read_extended_capabilities(regs: &MmioRegion, first: usize) -> (Handoff, Vec<Protocol>) {
    let mut handoff = Handoff::NotOwned;
    let mut protocols = Vec::new();
    let mut offset = first;
    // The list ends with a zero link; the count guards against a loop.
    for _ in 0..256 {
        if offset == 0 || regs.subregion(offset, 16).is_none() {
            break;
        }
        let (id, next) = layout::extended_capability(regs.read32(offset));
        match id {
            extended::LEGACY_SUPPORT => handoff = take_from_firmware(regs, offset),
            extended::SUPPORTED_PROTOCOL => {
                let words = [regs.read32(offset), regs.read32(offset + 4), regs.read32(offset + 8), regs.read32(offset + 12)];
                protocols.extend(Protocol::parse(&words));
            }
            _ => {}
        }
        if next == 0 {
            break;
        }
        offset += next;
    }
    (handoff, protocols)
}

/// Asks the firmware to let go of the controller and to stop taking its
/// interrupts for itself (xHCI 1.2, section 4.22.1).
fn take_from_firmware(regs: &MmioRegion, offset: usize) -> Handoff {
    let mut handoff = Handoff::NotOwned;
    if regs.read32(offset) & layout::LEGACY_FIRMWARE_OWNED != 0 {
        regs.write32(offset, regs.read32(offset) | layout::LEGACY_OS_OWNED);
        handoff = if wait_until(HANDOFF_TIMEOUT_MS, || regs.read32(offset) & layout::LEGACY_FIRMWARE_OWNED == 0) {
            Handoff::Released
        } else {
            // Firmware that does not answer is taken at its word no longer.
            regs.write32(offset, (regs.read32(offset) | layout::LEGACY_OS_OWNED) & !layout::LEGACY_FIRMWARE_OWNED);
            Handoff::Taken
        };
    }
    regs.write32(offset + 4, layout::legacy_control_quiet(regs.read32(offset + 4)));
    handoff
}

/// Takes over an xHCI controller: resets it, gives it its memory and
/// starts it. `index` is the number the driver knows the controller by.
pub fn init(device: &pci::Device, index: u8) -> Result<(Host, HostInfo), XhciError> {
    device.rouse(WHAT).map_err(XhciError::Asleep)?;
    let Some(Bar::Memory { address, size, .. }) = device.bar(0) else {
        return Err(XhciError::NoRegisterBlock);
    };
    // The device must answer at its registers and may transfer data by
    // itself. It does not pull its line before somebody listens there.
    device.update_command(COMMAND_MEMORY | COMMAND_BUS_MASTER | COMMAND_INTERRUPT_DISABLE, 0);
    let mapped = size.min(MAX_REGISTER_BYTES) as usize;
    if mapped < CAPABILITY_WORDS * 4 {
        return Err(XhciError::BadLayout("register block too small"));
    }
    // SAFETY: BAR 0 of an xHCI controller locates its register block, and
    // this driver is the only code that touches it.
    let regs = unsafe { MmioRegion::map(address, mapped) }.map_err(XhciError::Map)?;

    let mut words = [0u32; ALL_CAPABILITY_WORDS];
    for (index, word) in words[..CAPABILITY_WORDS].iter_mut().enumerate() {
        *word = regs.read32(index * 4);
    }
    let mut capabilities = Capabilities::parse(&words);
    if capabilities.operational_offset >= ALL_CAPABILITY_WORDS * 4 && mapped >= ALL_CAPABILITY_WORDS * 4 {
        // It has the last one of them as well.
        words[CAPABILITY_WORDS] = regs.read32(CAPABILITY_WORDS * 4);
        capabilities = Capabilities::parse(&words);
    }
    if capabilities.max_ports == 0 || capabilities.max_slots == 0 {
        return Err(XhciError::BadLayout("no ports or no device slots"));
    }
    if !capabilities.operational_offset.is_multiple_of(4) || capabilities.operational_offset < CAPABILITY_WORDS * 4 {
        return Err(XhciError::BadLayout("offset of the operational registers"));
    }
    let slots_enabled = capabilities.max_slots.min(MAX_SLOTS);
    let operational = regs
        .subregion(capabilities.operational_offset, OP_PORTS + capabilities.max_ports as usize * PORT_BYTES)
        .ok_or(XhciError::BadLayout("operational registers outside of the register block"))?;
    let runtime = regs
        .subregion(capabilities.runtime_offset, RUNTIME_BYTES)
        .ok_or(XhciError::BadLayout("runtime registers outside of the register block"))?;
    let doorbells = regs
        .subregion(capabilities.doorbell_offset, (slots_enabled as usize + 1) * 4)
        .ok_or(XhciError::BadLayout("doorbell registers outside of the register block"))?;

    let (handoff, protocols) = read_extended_capabilities(&regs, capabilities.extended_offset);

    // Stop and reset: whatever the firmware set up is gone afterwards.
    operational.write32(OP_USBCMD, operational.read32(OP_USBCMD) & !(CMD_RUN | CMD_INTERRUPTS));
    if !wait_until(HALT_TIMEOUT_MS, || operational.read32(OP_USBSTS) & STS_HALTED != 0) {
        return Err(XhciError::DoesNotStop);
    }
    operational.write32(OP_USBCMD, CMD_RESET);
    // Some controllers do not answer at their registers right after this.
    time::delay_us(1_000);
    let reset_done =
        || operational.read32(OP_USBCMD) & CMD_RESET == 0 && operational.read32(OP_USBSTS) & STS_NOT_READY == 0;
    if !wait_until(RESET_TIMEOUT_MS, reset_done) {
        return Err(XhciError::ResetTimeout);
    }
    let page_sizes = operational.read32(OP_PAGESIZE);
    if page_sizes & PAGESIZE_4K == 0 {
        return Err(XhciError::PageSize(page_sizes));
    }

    // The memory the controller works with.
    let mut device_contexts = DmaBuffer::new((slots_enabled as usize + 1) * 8).ok_or(XhciError::OutOfMemory)?;
    let scratchpad_pages = capabilities.scratchpad_buffers;
    let scratchpad = if scratchpad_pages == 0 {
        None
    } else {
        let mut list = DmaBuffer::new(scratchpad_pages * 8).ok_or(XhciError::OutOfMemory)?;
        let pages = DmaBuffer::new(scratchpad_pages * PAGE_BYTES).ok_or(XhciError::OutOfMemory)?;
        for page in 0..scratchpad_pages {
            list.write(page * 8, &(pages.phys() + (page * PAGE_BYTES) as u64).to_le_bytes());
        }
        // The first entry of the device context table points to the list.
        device_contexts.write(0, &list.phys().to_le_bytes());
        Some((list, pages))
    };
    let commands = Ring::new().ok_or(XhciError::OutOfMemory)?;
    let events = EventRing::new().ok_or(XhciError::OutOfMemory)?;

    operational.write32(OP_CONFIG, (operational.read32(OP_CONFIG) & !CONFIG_SLOTS) | slots_enabled as u32);
    write64(&operational, OP_DCBAAP, device_contexts.phys());
    // Bit 0: the cycle bit the ring starts with.
    write64(&operational, OP_CRCR, commands.base() | 1);
    runtime.write32(RT_ERSTSZ, 1);
    write64(&runtime, RT_ERDP, events.memory.phys());
    write64(&runtime, RT_ERSTBA, events.table.phys());
    // No interrupts yet: the enable bit stays clear, a pending one is cleared.
    runtime.write32(RT_IMAN, IMAN_PENDING);

    // As many as the controller says that it has.
    let mut slots = room::list(slots_enabled as usize + 1).map_err(|_| XhciError::OutOfMemory)?;
    slots.resize_with(slots_enabled as usize + 1, || None);
    let mut host = Host {
        index,
        location: device.location,
        capabilities,
        operational,
        runtime,
        doorbells,
        protocols,
        slots_enabled,
        device_contexts,
        scratchpad,
        commands,
        events,
        command_done: None,
        slots,
        next_serial: 1,
        irq: None,
        has_interrupted: false,
        unheard: Unheard::new(),
        behind: false,
        failed: false,
        stopped: false,
        keeps_slot: false,
    };
    host.operational.write32(OP_USBCMD, CMD_RUN);
    if !wait_until(HALT_TIMEOUT_MS, || host.operational.read32(OP_USBSTS) & STS_HALTED == 0) {
        // The memory stays with a controller that is in an unknown state.
        host.abandon_memory();
        return Err(XhciError::DoesNotStart);
    }
    // A port without power sees no device.
    for port in 1..=host.port_count() {
        let status = host.port_status(port);
        if !status.powered() {
            host.port_write(port, PortStatus::POWER);
        }
    }
    let info = HostInfo {
        version: capabilities.version,
        ports: capabilities.max_ports,
        slots: capabilities.max_slots,
        slots_enabled,
        wide_addresses: capabilities.wide_addresses,
        context_bytes: capabilities.context_bytes,
        scratchpad_pages,
        handoff,
    };
    Ok((host, info))
}

impl Host {
    /// The number the driver knows the controller by.
    pub fn index(&self) -> u8 {
        self.index
    }

    /// Where the controller is on the PCI bus.
    pub fn location(&self) -> pci::Location {
        self.location
    }

    /// Number of ports; they are numbered from 1.
    pub fn port_count(&self) -> u8 {
        self.capabilities.max_ports
    }

    /// Whether the controller can be worked with.
    pub fn usable(&self) -> bool {
        !self.failed && !self.stopped
    }

    /// Whether the controller broke down while it was in use.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Whether the controller says so when something has happened. If not,
    /// somebody has to look.
    fn interrupts(&self) -> bool {
        self.irq.as_ref().is_some_and(|irq| irq.mode() != Mode::Polled)
    }

    /// Whether the system tick has to look at the event ring: nobody else
    /// does, or the last one to look left something in it.
    pub fn needs_a_look(&self) -> bool {
        self.behind || !self.interrupts()
    }

    /// Lets the controller interrupt.
    fn allow_interrupts(&mut self, irq: Irq) {
        self.irq = Some(irq);
        self.has_interrupted = false;
        self.runtime.write32(RT_IMOD, IMOD_INTERVAL);
        self.runtime.write32(RT_IMAN, IMAN_ENABLE | IMAN_PENDING);
        self.operational.write32(OP_USBCMD, self.operational.read32(OP_USBCMD) | CMD_INTERRUPTS);
    }

    /// Has the controller not interrupt any more.
    fn forbid_interrupts(&self) {
        self.operational.write32(OP_USBCMD, self.operational.read32(OP_USBCMD) & !CMD_INTERRUPTS);
        self.runtime.write32(RT_IMAN, IMAN_PENDING);
    }

    /// Has everybody who waits for the controller look again.
    fn wake_waiting(&self) {
        COMMAND_DONE.raise();
        PORT_CHANGED.raise();
        self.slots.iter().flatten().for_each(Slot::wake_waiting);
    }

    /// The controller is of no more use. Nobody has to wait for it any longer.
    fn give_up(&mut self) {
        self.failed = true;
        self.wake_waiting();
    }

    fn port_offset(&self, port: u8) -> usize {
        assert!(port >= 1 && port <= self.port_count(), "USB port {port} does not exist");
        OP_PORTS + (port as usize - 1) * PORT_BYTES
    }

    /// The status register of a port.
    pub fn port_status(&self, port: u8) -> PortStatus {
        PortStatus(self.operational.read32(self.port_offset(port)))
    }

    /// Sets bits of the status register of a port: a request, or change
    /// bits to acknowledge. Everything else stays as it is.
    pub fn port_write(&self, port: u8, bits: u32) {
        let offset = self.port_offset(port);
        let status = PortStatus(self.operational.read32(offset));
        self.operational.write32(offset, status.write_value(bits));
    }

    /// The version of USB a port speaks, if the controller says.
    pub fn port_protocol(&self, port: u8) -> Option<Protocol> {
        self.protocols.iter().copied().find(|protocol| protocol.contains(port))
    }

    fn abandon_memory(&mut self) {
        self.device_contexts.abandon();
        if let Some((list, pages)) = self.scratchpad.as_mut() {
            list.abandon();
            pages.abandon();
        }
        self.commands.memory.abandon();
        self.events.memory.abandon();
        self.events.table.abandon();
        for slot in self.slots.iter_mut().flatten() {
            slot.abandon();
        }
    }

    fn slot(&mut self, id: DeviceId) -> Result<&mut Slot, UsbError> {
        if !self.usable() {
            return Err(UsbError::Controller);
        }
        self.slots
            .get_mut(id.slot as usize)
            .and_then(Option::as_mut)
            .filter(|slot| slot.serial == id.serial)
            .ok_or(UsbError::Removed)
    }

    fn ring_doorbell(&self, slot: u8, target: u8) {
        self.doorbells.write32(slot as usize * 4, target as u32);
    }

    /// Hands a command to the controller and returns its address, by which
    /// its completion is recognized.
    fn start_command(&mut self, trb: Trb) -> u64 {
        self.command_done = None;
        let pointer = self.commands.push(trb);
        self.ring_doorbell(0, 0);
        pointer
    }

    /// Hands the controller a control transfer on a device. Data that goes
    /// to the device is taken from `out`. Returns what is raised when it is
    /// over.
    fn start_control(&mut self, id: DeviceId, setup: &Setup, out: &[u8]) -> Result<Arc<Signal>, UsbError> {
        let slot = self.slot(id)?;
        let length = setup.length as usize;
        if length > slot.control_data.len() || (!setup.is_in() && out.len() < length) {
            return Err(UsbError::Misuse);
        }
        if length > 0 && !setup.is_in() {
            slot.control_data.write(0, &out[..length]);
        }
        let data = slot.control_data.phys();
        let endpoint = slot.endpoint(CONTROL_ENDPOINT)?;
        if endpoint.broken {
            return Err(UsbError::Endpoint);
        }
        if endpoint.transfer.is_some() {
            return Err(UsbError::Misuse);
        }
        endpoint.outcome = None;
        endpoint.ring.push(Trb::setup_stage(setup));
        let data = (length > 0).then(|| endpoint.ring.push(Trb::data_stage(data, setup.length, setup.is_in())));
        let status = endpoint.ring.push(Trb::status_stage(setup));
        endpoint.transfer = Some(Transfer::Control {
            data,
            status,
            data_bytes: length as u32,
            transferred: 0,
        });
        let over = endpoint.over.clone();
        self.ring_doorbell(id.slot, CONTROL_ENDPOINT);
        Ok(over)
    }

    /// Hands the controller a transfer of `length` bytes to or from the
    /// memory at `buffer`, on a bulk or interrupt endpoint. Returns what is
    /// raised when it is over.
    fn start_transfer(&mut self, id: DeviceId, index: u8, buffer: u64, length: usize) -> Result<Arc<Signal>, UsbError> {
        let version = self.capabilities.version;
        let endpoint = self.slot(id)?.endpoint(index)?;
        if endpoint.broken {
            return Err(UsbError::Endpoint);
        }
        if endpoint.is_busy() || endpoint.kind == EndpointKind::Control || endpoint.kind.is_isochronous() {
            return Err(UsbError::Misuse);
        }
        let chain = Chain::new(buffer, length, endpoint.max_packet).ok_or(UsbError::Misuse)?;
        endpoint.outcome = None;
        endpoint.stopped_after = None;
        endpoint.queue(chain, version);
        let over = endpoint.over.clone();
        self.ring_doorbell(id.slot, index);
        Ok(over)
    }

    /// How the transfer on an endpoint ended, if it has: the number of
    /// bytes moved, or the error.
    fn take_outcome(&mut self, id: DeviceId, index: u8) -> Result<Option<usize>, UsbError> {
        let endpoint = self.slot(id)?.endpoint(index)?;
        endpoint.outcome.take().transpose()
    }

    /// Asks the controller whether it still works. Returns whether something
    /// came up that the USB task has to look at.
    pub fn check_health(&mut self) -> bool {
        self.usable() && self.is_broken(self.operational.read32(OP_USBSTS))
    }

    /// Whether the controller has broken down, by its status register. If so
    /// it is given up.
    fn is_broken(&mut self, status: u32) -> bool {
        // All ones: the controller itself is gone from the bus.
        let broken = status == u32::MAX || status & (STS_HOST_ERROR | STS_CONTROLLER_ERROR | STS_HALTED) != 0;
        if broken {
            self.give_up();
        }
        broken
    }

    /// Called when the controller may have interrupted: takes the interrupt
    /// back from it, then does what [`Host::process_events`] does. Returns
    /// whether it had, and whether something came up that the USB task has to
    /// look at.
    pub fn on_interrupt(&mut self) -> (bool, bool) {
        let status = self.operational.read32(OP_USBSTS);
        let mine = status != u32::MAX && status & STS_EVENT != 0;
        if mine {
            self.has_interrupted = true;
            self.unheard.has_interrupted();
            // The bit for all interrupters before that of this one, or an
            // interrupt in between would be lost (xHCI 1.2, section 5.4.2).
            self.operational.write32(OP_USBSTS, STS_EVENT);
            self.runtime.write32(RT_IMAN, self.runtime.read32(RT_IMAN) | IMAN_PENDING);
        }
        if !self.usable() {
            return (mine, false);
        }
        if self.is_broken(status) {
            return (mine, true);
        }
        let (_, attention) = self.take_events();
        // Also if somebody else had taken them all: the controller waits for
        // this before it interrupts again.
        self.tell_position(ERDP_BUSY);
        (mine, attention)
    }

    /// Reads what the controller wrote to its event ring since the last
    /// time and acts on it. Reports of interrupt endpoints go to who listens
    /// to them ([`listen`]).
    ///
    /// Returns whether something came up that the USB task has to look at.
    pub fn process_events(&mut self) -> bool {
        self.look(1)
    }

    /// The same for the system tick, which looks at a controller that interrupts once
    /// a second. What it finds may have waited for all of that second, so if it is
    /// always the first to find something, that is soon said.
    pub fn process_late_events(&mut self) -> bool {
        self.look(unheard::LIMIT / SECONDS_UNHEARD)
    }

    /// Does the work of both. `weight` is what something counts for that was found in
    /// this way although the controller interrupts.
    fn look(&mut self, weight: u32) -> bool {
        if !self.usable() {
            return false;
        }
        let (any, attention) = self.take_events();
        if any {
            self.tell_position(ERDP_BUSY);
        }
        // It counts as well if the USB task has to look at something anyhow.
        let is_silent = any && self.interrupts() && self.unheard.found_by_looking(weight);
        attention || is_silent
    }

    /// Whether the controller was to interrupt and does not do so any more.
    pub fn has_fallen_silent(&self) -> bool {
        self.usable() && self.interrupts() && self.unheard.is_told()
    }

    /// Tells the controller how far the event ring has been read. With
    /// [`ERDP_BUSY`] in `done` the driver is done with it for now: if there is
    /// something in it by then that was not read, the controller interrupts again.
    fn tell_position(&self, done: u64) {
        let position = self.events.memory.phys() + (self.events.consumer.index() * TRB_BYTES) as u64;
        write64(&self.runtime, RT_ERDP, position | done);
    }

    /// Takes the events out of the ring and acts on them. Returns whether there
    /// were any, and whether the USB task has to look at something.
    fn take_events(&mut self) -> (bool, bool) {
        let (mut any, mut attention) = (false, false);
        for pass in 0..PASSES {
            if pass > 0 {
                // The controller goes on writing meanwhile, and needs the room.
                self.tell_position(0);
            }
            let (handled, wants_attention) = self.take_some_events();
            any |= handled > 0;
            attention |= wants_attention;
            if !self.behind {
                break;
            }
        }
        (any, attention)
    }

    /// The same for the next [`EVENTS_PER_PASS`] of them. Returns how many there
    /// were.
    fn take_some_events(&mut self) -> (usize, bool) {
        let mut attention = false;
        let mut handled = 0;
        while handled < EVENTS_PER_PASS {
            let EventRing { memory, consumer, .. } = &mut self.events;
            let next = consumer.next_event(|index| {
                let mut bytes = [0u8; TRB_BYTES];
                memory.read(index * TRB_BYTES, &mut bytes);
                Trb::from_bytes(&bytes)
            });
            let Some(trb) = next else {
                break;
            };
            handled += 1;
            match Event::decode(&trb) {
                Event::Command { pointer, code, slot } => {
                    self.command_done = Some((pointer, code, slot));
                    COMMAND_DONE.raise();
                }
                // The USB task looks at the ports.
                Event::Port { .. } => {
                    PORT_CHANGED.raise();
                    attention = true;
                }
                Event::Transfer {
                    slot,
                    endpoint,
                    code,
                    residual,
                    pointer,
                } => attention |= self.transfer_event(slot, endpoint, code, residual, pointer),
                Event::Other { .. } => {}
            }
        }
        self.behind = handled == EVENTS_PER_PASS;
        (handled, attention)
    }

    fn transfer_event(&mut self, slot_number: u8, index: u8, code: u8, residual: u32, pointer: u64) -> bool {
        let version = self.capabilities.version;
        let Some(slot) = self.slots.get_mut(slot_number as usize).and_then(Option::as_mut) else {
            return false;
        };
        // An endpoint that was stopped reports the transfer it was stopped in. The
        // driver has given that one up, but may want to know how far it came.
        if matches!(code, completion::STOPPED | completion::STOPPED_LENGTH_INVALID | completion::STOPPED_SHORT_PACKET) {
            if let Some(endpoint) = slot.endpoints.iter_mut().find(|endpoint| endpoint.index == index)
                && let Some(transfer) = &endpoint.transfer
            {
                endpoint.stopped_after = transfer.moved_when_stopped(code, residual, pointer);
            }
            return false;
        }
        let id = DeviceId {
            host: self.index,
            slot: slot_number,
            serial: slot.serial,
        };
        let removed = slot.removed;
        let Some(endpoint) = slot.endpoints.iter_mut().find(|endpoint| endpoint.index == index) else {
            return false;
        };
        if let Some(stream) = endpoint.stream.as_mut() {
            stream.settle(endpoint.kind, code, residual, pointer);
            return false;
        }
        let Some(result) = endpoint.transfer.as_mut().and_then(|transfer| transfer.settle(code, residual, pointer)) else {
            return false;
        };
        endpoint.transfer = None;

        let Some(report) = endpoint.report.as_mut() else {
            endpoint.outcome = Some(result);
            endpoint.over.raise();
            return false;
        };
        match result {
            Ok(bytes) => {
                let Some(on_report) = report.listener.filter(|_| !removed) else {
                    return false;
                };
                let length = bytes.min(report.copy.len());
                let data = &mut report.copy[..length];
                report.memory.read(0, data);
                let attention = on_report(id, index, data);
                // And the next one, please.
                if endpoint.queue_report(version) {
                    self.doorbells.write32(slot_number as usize * 4, index as u32);
                }
                attention
            }
            Err(_) => {
                report.failed = Some(code);
                !removed
            }
        }
    }
}

/// One command at a time: the commands of all controllers wait here.
static COMMANDS: Mutex<()> = Mutex::new("usb-commands", ());
/// Raised when a command is done; only the holder of [`COMMANDS`] waits for one.
static COMMAND_DONE: Signal = Signal::new();
/// Raised when something has changed at a port. Only the task that sets devices
/// up waits for that.
static PORT_CHANGED: Signal = Signal::new();

fn with_host<R>(host: u8, f: impl FnOnce(&mut Host) -> Result<R, UsbError>) -> Result<R, UsbError> {
    super::poll(|hosts| match hosts.get_mut(host as usize) {
        Some(host) if host.usable() => f(host),
        _ => Err(UsbError::Controller),
    })
}

/// Passes the time until it is worth looking again for something that raises
/// `signal`: the calling task sleeps, if the controller interrupts.
fn rest(signal: &Signal, interrupts: bool) {
    if interrupts {
        signal.wait(LOOK_AGAIN_MS);
    } else {
        cpu::pause();
    }
}

/// Passes the time until it is worth looking again at a port of the
/// controller. For the task that sets devices up only.
pub fn rest_until_port_changes(host: u8) {
    if with_host(host, |host| Ok(host.interrupts())) == Ok(true) {
        PORT_CHANGED.wait(LOOK_AGAIN_MS);
    } else {
        time::delay_us(200);
    }
}

/// Has a controller that runs interrupt from here on when something has
/// happened, if that can be done. `device` is where it is on the bus.
pub fn let_interrupt(host: u8, device: &pci::Device) {
    // The message of the first interrupter is the first in the table.
    let kinds = Kinds { msi_x: true, msi: true };
    let irq = irq::attach(WHAT, device, kinds, super::on_interrupt, host as usize);
    let mode = irq.mode();
    if mode == Mode::Polled {
        return;
    }
    let allowed = with_host(host, |host| {
        host.allow_interrupts(irq);
        Ok(())
    });
    // That it can send messages does not mean that they arrive: that is up to
    // the chipset and what the firmware has made of it. So it is given a
    // command that does nothing but end.
    if allowed.is_err() || command(host, Trb::no_op_command()) == Err(UsbError::Controller) {
        // It has broken down, which the USB task will notice and say.
        return;
    }
    let has_arrived = || with_host(host, |host| Ok(host.has_interrupted)) != Ok(false);
    if wait_until(INTERRUPT_TIMEOUT_MS, has_arrived) {
        return;
    }
    if !give_interrupt_back(host) {
        return;
    }
    log_warn!(
        "{WHAT} at {} — an interrupt by {mode} that it was asked for did not arrive; it is looked at {} times a second instead",
        device.location,
        time::TICK_HZ
    );
}

/// Has a controller not interrupt any more. From here on the system tick looks at it.
/// Returns whether that was so until now: a controller that has broken down meanwhile is not looked at.
fn give_interrupt_back(host: u8) -> bool {
    let irq = with_host(host, |host| {
        host.forbid_interrupts();
        Ok(host.irq.take())
    });
    match irq {
        Ok(Some(irq)) => {
            irq::detach(irq);
            true
        }
        _ => false,
    }
}

/// Goes over to looking at a controller at `location` whose interrupts do not arrive any more
/// ([`Host::has_fallen_silent`]): until then a key that was pressed could take a second.
pub fn do_without_interrupts(host: u8, location: pci::Location) {
    if !give_interrupt_back(host) {
        return;
    }
    log_warn!(
        "{WHAT} at {location} — its interrupts do not arrive any more; it is looked at {} times a second from now on",
        time::TICK_HZ
    );
}

/// Gives the controller a command and waits for it to finish. Returns the
/// slot the completion names.
fn command(host: u8, trb: Trb) -> Result<u8, UsbError> {
    command_if(host, trb, |_| Ok(()))
}

/// The same for a command about the slot of a device, which is not given any more
/// once the device is marked as gone.
///
/// The driver of a device gives commands from a task of its own, and the USB task
/// may take the device out of use at the same time. By the time it is the turn of
/// the command, the slot could belong to another device then, and the memory that
/// the command names to somebody else. The slot is only given back after the mark
/// ([`close_device`]), with a command as well, and those come one after the other.
fn device_command(id: DeviceId, trb: Trb) -> Result<(), UsbError> {
    let is_there = |host: &mut Host| if host.slot(id)?.removed { Err(UsbError::Removed) } else { Ok(()) };
    command_if(id.host, trb, is_there).map(drop)
}

/// Gives the controller a command once it is its turn, if `may_go` has nothing
/// against it by then.
fn command_if(host: u8, trb: Trb, may_go: impl FnOnce(&mut Host) -> Result<(), UsbError>) -> Result<u8, UsbError> {
    let _one_at_a_time = COMMANDS.lock();
    let pointer = with_host(host, |host| {
        may_go(host)?;
        Ok(host.start_command(trb))
    })?;
    let deadline = Deadline::after_ms(COMMAND_TIMEOUT_MS);
    loop {
        // The clock is looked at first: if other tasks had the processor until
        // the time was over, there is one more look at what has happened.
        let late = deadline.expired();
        let (done, interrupts) = with_host(host, |host| {
            let done = match host.command_done {
                Some((finished, code, slot)) if finished == pointer => {
                    host.command_done = None;
                    Some((code, slot))
                }
                _ => None,
            };
            Ok((done, host.interrupts()))
        })?;
        match done {
            Some((completion::SUCCESS, slot)) => return Ok(slot),
            Some((code, _)) => return Err(UsbError::Command(code)),
            None => {}
        }
        if late {
            // A controller that sits on a command is of no more use.
            let _ = with_host(host, |host| {
                host.give_up();
                Ok(())
            });
            super::request_attention();
            return Err(UsbError::Controller);
        }
        rest(&COMMAND_DONE, interrupts);
    }
}

/// Waits for the transfer on an endpoint to finish and returns the number
/// of bytes it moved. `over` is the signal of the endpoint.
fn wait_for_transfer(id: DeviceId, index: u8, over: &Signal, limit: &Limit) -> Result<usize, UsbError> {
    loop {
        // The clock first, as for a command.
        let given_up = limit.is_over();
        let (outcome, interrupts) = with_host(id.host, |host| Ok((host.take_outcome(id, index)?, host.interrupts())))?;
        if let Some(bytes) = outcome {
            return Ok(bytes);
        }
        if let Some(why) = given_up {
            return Err(why);
        }
        // What a program waits for can take minutes. The tick looks at a controller
        // that does not interrupt, and that is soon enough then.
        rest(over, interrupts || limit.is_for_a_program());
    }
}

/// Puts an endpoint back into a state in which it takes transfers, after
/// one failed or did not finish: the endpoint is stopped, its halt is
/// ended, and it starts over with an empty ring (xHCI 1.2, section 4.6.8).
///
/// A transfer that fails for good halts the endpoint in the controller,
/// and ending that halt makes the controller start over with the first
/// data toggle. The device has to do the same, or the two disagree about
/// which packet comes next, so it is told that the halt is over as well
/// (which it may or may not have known about). The control endpoint needs
/// none of that: every request on it starts afresh.
pub fn restore_endpoint(id: DeviceId, index: u8) -> Result<(), UsbError> {
    let halted = match try_restore_endpoint(id, index) {
        Ok(halted) => halted,
        Err(error @ (UsbError::Removed | UsbError::Controller)) => return Err(error),
        Err(_) => {
            // The controller may still be working on the old transfer.
            let _ = with_host(id.host, |host| {
                host.slot(id)?.endpoint(index)?.broken = true;
                Ok(())
            });
            return Err(UsbError::Endpoint);
        }
    };
    if index != CONTROL_ENDPOINT {
        forget_failed_transfer(id, index);
        if halted {
            let address = layout::endpoint_address(index);
            control(id, Setup::clear_endpoint_halt(address), &[], &mut [])?;
        }
    }
    Ok(())
}

/// If a slow device is behind a fast hub, that hub carries out what the device is
/// asked, and keeps the outcome until the controller fetches it. After a
/// failure nobody does, and the next transfer would get it. So the hub is told
/// to forget it (xHCI 1.2, section 4.6.8). It does not matter if there was
/// nothing to forget, nor if the hub refuses.
fn forget_failed_transfer(id: DeviceId, index: u8) {
    let request = with_host(id.host, |host| {
        let slot = host.slot(id)?;
        let Some((hub, _)) = slot.translator else {
            return Ok(None);
        };
        if slot.endpoint(index)?.kind.is_periodic() {
            // The hub keeps nothing of those.
            return Ok(None);
        }
        let address = layout::device_address(slot.output_word(layout::SLOT_STATE_OFFSET));
        let endpoint = (index != CONTROL_ENDPOINT).then(|| layout::endpoint_address(index));
        Ok(Some((hub, hub::clear_translator_buffer(address, endpoint))))
    });
    if let Ok(Some((hub, requests))) = request {
        for setup in requests {
            let _ = control(hub, setup, &[], &mut []);
        }
    }
}

/// Has the controller stop working on an endpoint, if it does.
fn stop_endpoint(id: DeviceId, index: u8) -> Result<(), UsbError> {
    match device_command(id, Trb::stop_endpoint(id.slot, index)) {
        // "Context state error": it had stopped already.
        Ok(()) | Err(UsbError::Command(19)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// The controller's side of [`restore_endpoint`]. Returns whether the
/// endpoint had halted.
fn try_restore_endpoint(id: DeviceId, index: u8) -> Result<bool, UsbError> {
    let state = |id: DeviceId| {
        with_host(id.host, |host| {
            let slot = host.slot(id)?;
            // The transfer is given up; what is still reported about it
            // is ignored from here on.
            let endpoint = slot.endpoint(index)?;
            endpoint.transfer = None;
            endpoint.outcome = None;
            Ok(slot.endpoint_state(index))
        })
    };
    // Also if the controller says that it has stopped: a stream that was started a
    // moment ago may be at work without that being written down yet (xHCI 1.2,
    // section 4.8.3).
    if !matches!(state(id)?, endpoint_state::HALTED | endpoint_state::ERROR) {
        stop_endpoint(id, index)?;
    }
    let halted = state(id)? == endpoint_state::HALTED;
    if halted {
        device_command(id, Trb::reset_endpoint(id.slot, index))?;
    }
    let ring = with_host(id.host, |host| {
        let endpoint = host.slot(id)?.endpoint(index)?;
        endpoint.ring.reset();
        if let Some(report) = endpoint.report.as_mut() {
            report.failed = None;
        }
        if let Some(stream) = endpoint.stream.as_mut() {
            stream.has_stopped();
        }
        Ok(endpoint.ring.base())
    })?;
    device_command(id, Trb::set_dequeue_pointer(id.slot, index, ring, true))?;
    Ok(halted)
}

/// Gives a device a buffer for control transfers that holds `length` bytes, if
/// the one it has does not. Only for whoever has the turn
/// ([`Slot::control_turn`]).
fn make_room(id: DeviceId, length: usize) -> Result<(), UsbError> {
    if with_host(id.host, |host| Ok(host.slot(id)?.control_data.len() >= length))? {
        return Ok(());
    }
    // One transfer request may not cross a boundary of 64 KiB, which a buffer
    // at a multiple of its own size does not.
    let size = length.next_power_of_two();
    let mut buffer = DmaBuffer::aligned(size, size).ok_or(UsbError::OutOfMemory)?;
    with_host(id.host, |host| {
        let slot = host.slot(id)?;
        if slot.endpoint(CONTROL_ENDPOINT)?.broken {
            // The controller may still write to the one there is.
            return Err(UsbError::Endpoint);
        }
        core::mem::swap(&mut slot.control_data, &mut buffer);
        Ok(())
    })
}

/// Carries out a control transfer and returns the number of bytes of its
/// data stage. Data for the device is taken from `out`, data from the
/// device is put into `input`.
pub fn control(id: DeviceId, setup: Setup, out: &[u8], input: &mut [u8]) -> Result<usize, UsbError> {
    control_within(id, setup, out, input, &Limit::of_ms(CONTROL_TIMEOUT_MS))
}

/// The same for whoever does not want to wait as long as a device may take for it.
pub fn control_within(id: DeviceId, setup: Setup, out: &[u8], input: &mut [u8], limit: &Limit) -> Result<usize, UsbError> {
    let turn = with_host(id.host, |host| Ok(host.slot(id)?.control_turn.clone()))?;
    let result = {
        let _one_at_a_time = turn.lock();
        control_in_turn(id, setup, out, input, &limit.in_turn())
    };
    after_control(id, result)
}

/// What is left to do after a control transfer once the turn is not taken any
/// more: it is a control transfer as well, though on another device.
fn after_control(id: DeviceId, result: Result<usize, UsbError>) -> Result<usize, UsbError> {
    // A stall is an answer, and nothing is left of it.
    if !matches!(result, Ok(_) | Err(UsbError::Stall | UsbError::Removed | UsbError::Controller)) {
        forget_failed_transfer(id, CONTROL_ENDPOINT);
    }
    result
}

/// Does the work of [`control_within`] for whoever has the turn.
fn control_in_turn(id: DeviceId, setup: Setup, out: &[u8], input: &mut [u8], limit: &Limit) -> Result<usize, UsbError> {
    if setup.length as usize > CONTROL_DATA_BYTES {
        make_room(id, setup.length as usize)?;
    }
    let over = with_host(id.host, |host| host.start_control(id, &setup, out))?;
    match wait_for_transfer(id, CONTROL_ENDPOINT, &over, limit) {
        Ok(bytes) => {
            let bytes = bytes.min(setup.length as usize);
            if setup.is_in() {
                let copied = bytes.min(input.len());
                with_host(id.host, |host| {
                    host.slot(id)?.control_data.read(0, &mut input[..copied]);
                    Ok(())
                })?;
            } else if setup.length > 0 {
                // It may have been the key of a Bluetooth device, which nobody is to find here.
                with_host(id.host, |host| {
                    host.slot(id)?.control_data.clear(0, setup.length as usize);
                    Ok(())
                })?;
            }
            Ok(bytes)
        }
        Err(error @ (UsbError::Removed | UsbError::Controller)) => Err(error),
        Err(error) => {
            // The next request finds the endpoint ready again. A stall of a
            // control endpoint ends by itself with the next request.
            restore_endpoint(id, CONTROL_ENDPOINT)?;
            Err(error)
        }
    }
}

/// Carries out a transfer on a bulk or interrupt endpoint, to or from the memory
/// at the physical address `buffer`, and returns the number of bytes moved. It has
/// no more than [`MAX_TRANSFER_BYTES`](layout::MAX_TRANSFER_BYTES). If it is longer
/// than 64 KiB, the buffer begins at a multiple of the largest packet of the
/// endpoint.
///
/// After a failure the endpoint is ready for the next transfer, see
/// [`restore_endpoint`]. If the result is [`UsbError::Endpoint`], it is
/// not, and the controller may still write to the buffer.
pub fn transfer(id: DeviceId, index: u8, buffer: u64, length: usize, timeout_ms: u64) -> Result<usize, UsbError> {
    let over = with_host(id.host, |host| host.start_transfer(id, index, buffer, length))?;
    match wait_for_transfer(id, index, &over, &Limit::of_ms(timeout_ms)) {
        Ok(bytes) => Ok(bytes.min(length)),
        Err(error) => Err(after_failure(id, index, error)),
    }
}

/// Puts a bulk or interrupt endpoint back into use after a transfer on it has failed
/// with `error`. Returns that error, or what is worse than it.
fn after_failure(id: DeviceId, index: u8, error: UsbError) -> UsbError {
    if matches!(error, UsbError::Removed | UsbError::Controller) {
        return error;
    }
    match restore_endpoint(id, index) {
        Err(fatal @ (UsbError::Endpoint | UsbError::Removed | UsbError::Controller)) => fatal,
        // If the device did not take the end of the halt, the next
        // transfer fails and says so.
        _ => error,
    }
}

/// Has an interrupt endpoint be asked for reports of up to `bytes` bytes, now
/// that the device has said how long they get. Not while somebody listens.
pub fn expect_reports(id: DeviceId, index: u8, bytes: usize) -> Result<(), UsbError> {
    let mut copy = vec![0; bytes.clamp(1, MAX_REPORT_BYTES)];
    with_host(id.host, |host| {
        let endpoint = host.slot(id)?.endpoint(index)?;
        match endpoint.report.as_mut() {
            Some(report) if endpoint.transfer.is_none() => {
                core::mem::swap(&mut report.copy, &mut copy);
                Ok(())
            }
            _ => Err(UsbError::Misuse),
        }
    })
}

/// Starts to pass on the reports of an interrupt endpoint to `on_report`.
pub fn listen(id: DeviceId, index: u8, on_report: OnReport) -> Result<(), UsbError> {
    with_host(id.host, |host| {
        let version = host.capabilities.version;
        let endpoint = host.slot(id)?.endpoint(index)?;
        if endpoint.broken {
            return Err(UsbError::Endpoint);
        }
        let Some(report) = endpoint.report.as_mut() else {
            return Err(UsbError::Misuse);
        };
        report.listener = Some(on_report);
        if endpoint.transfer.is_none() && endpoint.queue_report(version) {
            host.ring_doorbell(id.slot, index);
        }
        Ok(())
    })
}

/// Stops passing on the reports of an interrupt endpoint.
pub fn stop_listening(id: DeviceId, index: u8) {
    let _ = with_host(id.host, |host| {
        if let Some(report) = host.slot(id)?.endpoint(index)?.report.as_mut() {
            report.listener = None;
        }
        Ok(())
    });
}

/// The completion code of the transfer that failed on an interrupt
/// endpoint, if one did since the endpoint was last put into use.
pub fn report_failure(id: DeviceId, index: u8) -> Result<Option<u8>, UsbError> {
    with_host(id.host, |host| {
        let endpoint = host.slot(id)?.endpoint(index)?;
        Ok(endpoint.report.as_ref().and_then(|report| report.failed))
    })
}

/// Gives a device a slot and an address, and sets up its control endpoint. The
/// port it is on must have been reset and be enabled.
pub fn open_device(connection: &Connection) -> Result<DeviceId, UsbError> {
    let &Connection { place, hub, speed, speed_id } = connection;
    let host = place.host;
    let (slot_type, context_bytes, slots_enabled, translator) = with_host(host, |host| {
        let slot_type = host.port_protocol(place.path.root_port()).map_or(0, |protocol| protocol.slot_type);
        let translator = match (hub, speed, place.path.ports()) {
            (Some(hub), Speed::Low | Speed::Full, &[.., port]) => {
                let slot = host.slot(hub)?;
                // The nearest hub on the way that is fast does it.
                if slot.speed == Speed::High { Some((hub, port)) } else { slot.translator }
            }
            _ => None,
        };
        Ok((slot_type, host.capabilities.context_bytes, host.slots_enabled, translator))
    })?;
    let number = command(host, Trb::enable_slot(slot_type))?;
    let disable = || {
        let _ = command(host, Trb::disable_slot(number));
    };
    if number == 0 || number > slots_enabled {
        disable();
        return Err(UsbError::Misuse);
    }

    let memory = (|| {
        Some((
            DmaBuffer::new(layout::DEVICE_CONTEXTS * context_bytes)?,
            DmaBuffer::new(layout::input_context_bytes(context_bytes))?,
            DmaBuffer::new(CONTROL_DATA_BYTES)?,
            Endpoint::control()?,
        ))
    })();
    let Some((output, input, control_data, control_endpoint)) = memory else {
        disable();
        return Err(UsbError::OutOfMemory);
    };
    let mut slot = Slot {
        serial: 0,
        path: place.path,
        speed_id,
        speed,
        translator,
        hub: None,
        control_turn: Arc::new(Mutex::new("usb-control", ())),
        context_bytes,
        output,
        input,
        control_data,
        endpoints: Vec::with_capacity(8),
        coming: Vec::new(),
        highest_endpoint: CONTROL_ENDPOINT,
        removed: false,
        left: Vec::new(),
    };
    // The input context: the slot and the control endpoint are new.
    slot.prepare_input(0, 0b11, CONTROL_ENDPOINT);
    slot.write_input_endpoint(CONTROL_ENDPOINT, &control_endpoint_setup(speed.default_control_packet(), control_endpoint.ring.base()));
    slot.endpoints.push(control_endpoint);
    let input = slot.input.phys();

    let installed = with_host(host, |host| {
        if host.slots[number as usize].is_some() {
            return Err(UsbError::Misuse);
        }
        slot.serial = host.next_serial;
        host.next_serial = host.next_serial.wrapping_add(1);
        let id = DeviceId {
            host: host.index,
            slot: number,
            serial: slot.serial,
        };
        host.device_contexts.write(number as usize * 8, &slot.output.phys().to_le_bytes());
        host.slots[number as usize] = Some(slot);
        Ok(id)
    });
    let id = match installed {
        Ok(id) => id,
        Err(error) => {
            disable();
            return Err(error);
        }
    };
    if let Err(error) = device_command(id, Trb::address_device(number, input)) {
        let _ = close_device(id);
        return Err(error);
    }
    Ok(id)
}

fn control_endpoint_setup(max_packet: u16, ring: u64) -> EndpointSetup {
    EndpointSetup {
        kind: EndpointKind::Control,
        max_packet,
        max_burst: 0,
        extra_bursts: 0,
        interval: 0,
        ring,
        average_length: 8,
        period_bytes: 0,
    }
}

/// Tells the controller the real size of the packets of the control
/// endpoint, once the device has said it. The endpoint must be idle.
pub fn set_control_packet(id: DeviceId, max_packet: u16) -> Result<(), UsbError> {
    let input = with_host(id.host, |host| {
        let slot = host.slot(id)?;
        let highest = slot.highest_endpoint;
        // Only the context of the control endpoint is looked at.
        slot.prepare_input(0, 0b10, highest);
        let ring = slot.endpoint(CONTROL_ENDPOINT)?.ring.base();
        slot.write_input_endpoint(CONTROL_ENDPOINT, &control_endpoint_setup(max_packet, ring));
        Ok(slot.input.phys())
    })?;
    device_command(id, Trb::evaluate_context(id.slot, input))
}

/// Tells the controller that a device is a hub, so that it reaches the devices
/// behind it. The hub must have its configuration.
pub fn set_hub(id: DeviceId, setup: HubSetup) -> Result<(), UsbError> {
    let input = with_host(id.host, |host| {
        let slot = host.slot(id)?;
        slot.hub = Some(setup);
        let highest = slot.highest_endpoint;
        slot.prepare_input(0, 0b1, highest);
        Ok(slot.input.phys())
    })?;
    device_command(id, Trb::configure_endpoint(id.slot, input))
}

/// Adds endpoints to a device. The device has to be given the matching
/// configuration by the caller.
pub fn add_endpoints(id: DeviceId, specs: &[EndpointSpec]) -> Result<(), UsbError> {
    exchange_endpoints(id, None, specs)
}

/// Puts an interface of a device into the setting with this number, in which it
/// has the endpoints in `specs` and none of those it had before. Nothing may be
/// under way on those, and no stream be open.
///
/// The controller is told first: if the bus has no room for the new endpoints, the
/// result is [`UsbError::Bandwidth`], and everything is as it was. If the device
/// refuses, the interface has no endpoints until it is put into a setting again.
pub fn set_interface(id: DeviceId, interface: u8, setting: u8, specs: &[EndpointSpec]) -> Result<(), UsbError> {
    set_interface_within(id, interface, setting, specs, &Limit::of_ms(CONTROL_TIMEOUT_MS))
}

/// The same for whoever does not want to wait as long as a device may take for it.
pub fn set_interface_within(
    id: DeviceId,
    interface: u8,
    setting: u8,
    specs: &[EndpointSpec],
    limit: &Limit,
) -> Result<(), UsbError> {
    if specs.iter().any(|spec| spec.interface != interface) {
        return Err(UsbError::Misuse);
    }
    let turn = with_host(id.host, |host| Ok(host.slot(id)?.control_turn.clone()))?;
    let asked = {
        // Two drivers may each have an interface of the device, and there is one
        // input context for both.
        let _one_at_a_time = turn.lock();
        exchange_endpoints(id, Some(interface), specs)?;
        let asked = control_in_turn(id, Setup::set_interface(interface, setting), &[], &mut [], &limit.in_turn());
        if asked.is_err() {
            let _ = exchange_endpoints(id, Some(interface), &[]);
        }
        asked
    };
    after_control(id, asked).map(drop)
}

/// Tells the controller that an interface of a device has these endpoints, and none of those
/// it had before. The device is not told anything. Nothing may be under way on the old ones.
pub fn change_endpoints(id: DeviceId, interface: u8, specs: &[EndpointSpec]) -> Result<(), UsbError> {
    let turn = with_host(id.host, |host| Ok(host.slot(id)?.control_turn.clone()))?;
    let _one_at_a_time = turn.lock();
    exchange_endpoints(id, Some(interface), specs)
}

/// Tells the controller that a device has these endpoints as well, and does not have
/// those of `interface` any more, if one is given.
fn exchange_endpoints(id: DeviceId, interface: Option<u8>, specs: &[EndpointSpec]) -> Result<(), UsbError> {
    // A device has no more than thirty, each at an address of its own. That is
    // looked at before any memory is taken for them.
    let add = layout::contexts_to_add(specs.iter().map(EndpointSpec::index)).ok_or(UsbError::Misuse)?;
    // Memory next, without the lock.
    let mut endpoints = Vec::with_capacity(specs.len());
    for spec in specs {
        endpoints.push(Endpoint::new(spec).ok_or(UsbError::OutOfMemory)?);
    }
    let goes = |endpoint: &Endpoint| interface.is_some() && endpoint.interface == interface;
    // Nothing may be under way on an endpoint that the controller is to forget, and
    // it must not begin with anything either (xHCI 1.2, section 4.3.6).
    let running = with_host(id.host, |host| {
        let slot = host.slot(id)?;
        let gone: Vec<&Endpoint> = slot.endpoints.iter().filter(|endpoint| goes(endpoint)).collect();
        if gone.iter().any(|endpoint| endpoint.broken) {
            return Err(UsbError::Endpoint);
        }
        if gone.iter().any(|endpoint| endpoint.is_busy()) {
            return Err(UsbError::Misuse);
        }
        let mut gone: Vec<u8> = gone.iter().map(|endpoint| endpoint.index).collect();
        gone.retain(|&index| slot.endpoint_state(index) == endpoint_state::RUNNING);
        Ok(gone)
    })?;
    for index in running {
        stop_endpoint(id, index)?;
    }
    let input = with_host(id.host, |host| {
        let counts_bursts = host.capabilities.counts_bursts;
        let slot = host.slot(id)?;
        if slot.removed {
            return Err(UsbError::Removed);
        }
        let (gone, kept): (Vec<&Endpoint>, Vec<&Endpoint>) = slot.endpoints.iter().partition(|endpoint| goes(endpoint));
        if kept.iter().any(|endpoint| add & 1 << endpoint.index != 0) {
            return Err(UsbError::Misuse);
        }
        if gone.is_empty() && endpoints.is_empty() {
            return Ok(None);
        }
        let drop = gone.iter().fold(0, |contexts, endpoint| contexts | 1 << endpoint.index);
        let highest = kept.into_iter().chain(&endpoints).map(|endpoint| endpoint.index).fold(CONTROL_ENDPOINT, u8::max);
        slot.prepare_input(drop, add, highest);
        for (spec, endpoint) in specs.iter().zip(&endpoints) {
            let setup = EndpointSetup {
                kind: spec.kind,
                max_packet: spec.max_packet,
                max_burst: spec.max_burst,
                extra_bursts: if counts_bursts { 0 } else { spec.extra_bursts },
                interval: spec.interval,
                ring: endpoint.ring.base(),
                // What the specification suggests where nothing is known.
                average_length: match spec.kind {
                    EndpointKind::InterruptIn | EndpointKind::InterruptOut => spec.max_packet,
                    EndpointKind::IsochronousIn | EndpointKind::IsochronousOut => spec.period_bytes,
                    _ => 3072,
                },
                period_bytes: spec.period_bytes,
            };
            slot.write_input_endpoint(endpoint.index, &setup);
        }
        // The controller keeps the old ones if it refuses the new ones, so they
        // stay until it has answered. Both share what becomes of the device.
        slot.coming = endpoints;
        Ok(Some((slot.input.phys(), highest)))
    })?;
    let Some((input, highest)) = input else {
        return Ok(());
    };
    let done = device_command(id, Trb::configure_endpoint(id.slot, input));
    // Dropped after the lock.
    let _old = with_host(id.host, |host| {
        let slot = host.slot(id)?;
        let coming = core::mem::take(&mut slot.coming);
        if done.is_err() {
            return Ok(coming);
        }
        let old = slot.endpoints.extract_if(.., |endpoint| goes(endpoint)).collect();
        slot.endpoints.extend(coming);
        slot.highest_endpoint = highest;
        Ok(old)
    })?;
    match done {
        Ok(_) => Ok(()),
        Err(UsbError::Command(completion::BANDWIDTH | completion::SECONDARY_BANDWIDTH)) => Err(UsbError::Bandwidth),
        Err(error) => Err(error),
    }
}

/// Marks a device as gone: transfers on it end with [`UsbError::Removed`]
/// from now on, the ones that are under way as well. Whoever waits for one is
/// told so.
pub fn mark_removed(id: DeviceId) {
    let _ = with_host(id.host, |host| {
        let slot = host.slot(id)?;
        slot.removed = true;
        slot.wake_waiting();
        Ok(())
    });
}

/// Gives the slot of a device back to the controller and frees its memory.
/// Whoever waits for a transfer is told that the device is gone.
pub fn close_device(id: DeviceId) -> Result<(), UsbError> {
    mark_removed(id);
    let disabled = command(id.host, Trb::disable_slot(id.slot));
    let slot = super::poll(|hosts| {
        let host = hosts.get_mut(id.host as usize)?;
        if host.slots.get(id.slot as usize)?.as_ref()?.serial != id.serial {
            return None;
        }
        if disabled.is_ok() {
            host.device_contexts.clear(id.slot as usize * 8, 8);
        } else {
            host.keeps_slot = true;
        }
        host.slots[id.slot as usize].take()
    });
    if let Some(mut slot) = slot {
        // A slot the controller did not give up may still be written to, and
        // so may the memory of its transfers.
        if disabled.is_err() {
            slot.abandon();
        }
        drop(slot);
    }
    disabled.map(|_| ())
}

/// Takes the memory of a driver that has ended while a transfer to or from it may still be
/// under way, because the device was pulled out in the middle of one or its endpoint did not
/// stop. It is free again as soon as the controller has given up the slot of the device,
/// which ends all its transfers. Does not wait for that.
pub fn leave_memory(id: DeviceId, memory: [DmaBuffer; 2]) {
    let not_taken = super::poll(|hosts| {
        let Some(host) = hosts.get_mut(id.host as usize) else {
            return Some((memory, true));
        };
        let slot = host.slots.get_mut(id.slot as usize).and_then(Option::as_mut);
        match slot.filter(|slot| slot.serial == id.serial) {
            Some(slot) => {
                slot.left.extend(memory);
                None
            }
            // The slot was given up before, if none was kept back: which one that
            // was nobody remembers.
            None => Some((memory, host.keeps_slot)),
        }
    });
    if let Some((mut memory, true)) = not_taken {
        memory.iter_mut().for_each(DmaBuffer::abandon);
    }
}

/// Stops a controller. Its devices cannot be reached afterwards.
pub fn stop(host: u8) -> Result<(), XhciError> {
    let operational = super::poll(|hosts| {
        hosts.get_mut(host as usize).map(|host| {
            host.stopped = true;
            host.forbid_interrupts();
            host.wake_waiting();
            host.operational.clone()
        })
    });
    let Some(operational) = operational else {
        return Ok(());
    };
    operational.write32(OP_USBCMD, operational.read32(OP_USBCMD) & !CMD_RUN);
    if wait_until(HALT_TIMEOUT_MS, || operational.read32(OP_USBSTS) & STS_HALTED != 0) {
        Ok(())
    } else {
        Err(XhciError::DoesNotStop)
    }
}
