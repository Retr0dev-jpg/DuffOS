//! xHCI: the structures a USB host controller shares with its driver.
//!
//! The controller and the driver talk through memory: rings of transfer
//! request blocks (TRBs) that one side fills and the other one reads, and
//! contexts that describe a device and its endpoints. This module builds
//! and reads those structures and the registers that are not plain numbers.
//! It follows the xHCI specification, revision 1.2; the section numbers in
//! the comments refer to it.

use core::fmt;

use crate::usb::path::Path;
use crate::usb::{Setup, Speed};

/// Size of a transfer request block.
pub const TRB_BYTES: usize = 16;

/// Types of TRBs (section 6.4.6).
pub mod trb_type {
    pub const NORMAL: u8 = 1;
    pub const SETUP_STAGE: u8 = 2;
    pub const DATA_STAGE: u8 = 3;
    pub const STATUS_STAGE: u8 = 4;
    pub const LINK: u8 = 6;
    pub const ENABLE_SLOT: u8 = 9;
    pub const DISABLE_SLOT: u8 = 10;
    pub const ADDRESS_DEVICE: u8 = 11;
    pub const CONFIGURE_ENDPOINT: u8 = 12;
    pub const EVALUATE_CONTEXT: u8 = 13;
    pub const RESET_ENDPOINT: u8 = 14;
    pub const STOP_ENDPOINT: u8 = 15;
    pub const SET_DEQUEUE_POINTER: u8 = 16;
    pub const NO_OP_COMMAND: u8 = 23;
    pub const TRANSFER_EVENT: u8 = 32;
    pub const COMMAND_COMPLETION_EVENT: u8 = 33;
    pub const PORT_STATUS_CHANGE_EVENT: u8 = 34;
}

/// Completion codes of events (section 6.4.5).
pub mod completion {
    pub const SUCCESS: u8 = 1;
    pub const BABBLE: u8 = 3;
    pub const TRANSACTION_ERROR: u8 = 4;
    pub const STALL: u8 = 6;
    pub const NO_SLOTS: u8 = 9;
    pub const SHORT_PACKET: u8 = 13;
    pub const STOPPED: u8 = 26;
    pub const STOPPED_LENGTH_INVALID: u8 = 27;
    pub const STOPPED_SHORT_PACKET: u8 = 28;

    /// What a completion code means, for the log.
    pub fn name(code: u8) -> &'static str {
        match code {
            0 => "invalid completion code",
            SUCCESS => "success",
            2 => "data buffer error",
            BABBLE => "babble detected",
            TRANSACTION_ERROR => "USB transaction error",
            5 => "TRB error",
            STALL => "stall",
            7 => "resource error",
            8 => "bandwidth error",
            NO_SLOTS => "no device slots available",
            10 => "invalid stream type",
            11 => "slot not enabled",
            12 => "endpoint not enabled",
            SHORT_PACKET => "short packet",
            14 => "ring underrun",
            15 => "ring overrun",
            17 => "parameter error",
            19 => "context state error",
            21 => "event ring full",
            22 => "incompatible device",
            24 => "command ring stopped",
            25 => "command aborted",
            STOPPED | STOPPED_LENGTH_INVALID | STOPPED_SHORT_PACKET => "stopped",
            29 => "max exit latency too large",
            36 => "split transaction error",
            _ => "unknown completion code",
        }
    }
}

/// TRB control word: the bit that says which side owns the TRB.
const CYCLE: u32 = 1 << 0;
/// Link TRB: the cycle bit changes its meaning behind this TRB.
const TOGGLE_CYCLE: u32 = 1 << 1;
/// Transfer TRB: report a transfer that ended early.
const INTERRUPT_ON_SHORT_PACKET: u32 = 1 << 2;
/// Transfer TRB: report the completion of this TRB.
const INTERRUPT_ON_COMPLETION: u32 = 1 << 5;
/// Setup stage TRB: the parameter is the data, not a pointer to it.
const IMMEDIATE_DATA: u32 = 1 << 6;
/// Address device command: do not send the address to the device yet.
/// Reset endpoint command and others use the same bit for other things.
const TYPE_SHIFT: u32 = 10;
/// Data and status stage TRBs: the stage goes from the device to the host.
const DIRECTION_IN: u32 = 1 << 16;
const ENDPOINT_SHIFT: u32 = 16;
const SLOT_SHIFT: u32 = 24;

/// A transfer request block: the unit of every ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Trb {
    pub parameter: u64,
    pub status: u32,
    pub control: u32,
}

impl Trb {
    const fn of_type(kind: u8) -> Self {
        Self {
            parameter: 0,
            status: 0,
            control: (kind as u32) << TYPE_SHIFT,
        }
    }

    /// The TRB as it lies in memory.
    pub fn to_bytes(&self) -> [u8; TRB_BYTES] {
        let mut bytes = [0; TRB_BYTES];
        bytes[0..8].copy_from_slice(&self.parameter.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.status.to_le_bytes());
        bytes[12..16].copy_from_slice(&self.control.to_le_bytes());
        bytes
    }

    /// Reads a TRB from memory.
    pub fn from_bytes(bytes: &[u8; TRB_BYTES]) -> Self {
        Self {
            parameter: u64::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]]),
            status: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            control: u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        }
    }

    /// The type of the TRB, one of [`trb_type`].
    pub fn kind(&self) -> u8 {
        ((self.control >> TYPE_SHIFT) & 0x3F) as u8
    }

    /// The cycle bit.
    pub fn cycle(&self) -> bool {
        self.control & CYCLE != 0
    }

    /// The same TRB with the cycle bit set as given.
    pub fn with_cycle(self, cycle: bool) -> Self {
        Self {
            control: (self.control & !CYCLE) | cycle as u32,
            ..self
        }
    }

    /// The last TRB of a ring segment: sends the reader on to `target`,
    /// the start of the ring, and turns the meaning of the cycle bit around.
    pub fn link(target: u64) -> Self {
        Self {
            parameter: target,
            control: Self::of_type(trb_type::LINK).control | TOGGLE_CYCLE,
            ..Self::default()
        }
    }

    // --- Commands (section 6.4.3) -----------------------------------------

    /// Asks for a device slot. `slot_type` comes from the protocol the port
    /// of the device speaks.
    pub fn enable_slot(slot_type: u8) -> Self {
        Self {
            control: Self::of_type(trb_type::ENABLE_SLOT).control | (slot_type as u32 & 0x1F) << 16,
            ..Self::default()
        }
    }

    /// Asks for nothing but the event that says the command is done.
    pub fn no_op_command() -> Self {
        Self::of_type(trb_type::NO_OP_COMMAND)
    }

    fn slot_command(kind: u8, slot: u8, parameter: u64) -> Self {
        Self {
            parameter,
            status: 0,
            control: Self::of_type(kind).control | (slot as u32) << SLOT_SHIFT,
        }
    }

    fn endpoint_command(kind: u8, slot: u8, endpoint: u8, parameter: u64) -> Self {
        let mut trb = Self::slot_command(kind, slot, parameter);
        trb.control |= (endpoint as u32 & 0x1F) << ENDPOINT_SHIFT;
        trb
    }

    /// Gives a device slot back.
    pub fn disable_slot(slot: u8) -> Self {
        Self::slot_command(trb_type::DISABLE_SLOT, slot, 0)
    }

    /// Gives the device of a slot its address and starts its control
    /// endpoint, as the input context at `input_context` describes them.
    pub fn address_device(slot: u8, input_context: u64) -> Self {
        Self::slot_command(trb_type::ADDRESS_DEVICE, slot, input_context)
    }

    /// Adds the endpoints the input context marks.
    pub fn configure_endpoint(slot: u8, input_context: u64) -> Self {
        Self::slot_command(trb_type::CONFIGURE_ENDPOINT, slot, input_context)
    }

    /// Changes what the controller knows about endpoints it already has.
    pub fn evaluate_context(slot: u8, input_context: u64) -> Self {
        Self::slot_command(trb_type::EVALUATE_CONTEXT, slot, input_context)
    }

    /// Ends the halt of an endpoint after a failed transfer.
    pub fn reset_endpoint(slot: u8, endpoint: u8) -> Self {
        Self::endpoint_command(trb_type::RESET_ENDPOINT, slot, endpoint, 0)
    }

    /// Makes an endpoint stop working on its transfer ring.
    pub fn stop_endpoint(slot: u8, endpoint: u8) -> Self {
        Self::endpoint_command(trb_type::STOP_ENDPOINT, slot, endpoint, 0)
    }

    /// Tells a stopped endpoint where on its transfer ring to go on, and
    /// which value of the cycle bit marks a TRB as new there.
    pub fn set_dequeue_pointer(slot: u8, endpoint: u8, pointer: u64, cycle: bool) -> Self {
        Self::endpoint_command(trb_type::SET_DEQUEUE_POINTER, slot, endpoint, (pointer & !0xF) | cycle as u64)
    }

    // --- Transfers (section 6.4.1) ----------------------------------------

    /// A transfer of `length` bytes to or from the buffer at `buffer`, on a
    /// bulk or interrupt endpoint. Its completion is reported, and so is a
    /// transfer that ends early.
    pub fn normal(buffer: u64, length: u32) -> Self {
        Self {
            parameter: buffer,
            status: length & 0x1_FFFF,
            control: Self::of_type(trb_type::NORMAL).control | INTERRUPT_ON_COMPLETION | INTERRUPT_ON_SHORT_PACKET,
        }
    }

    /// The first stage of a control transfer: the request.
    pub fn setup_stage(setup: &Setup) -> Self {
        // What follows: nothing, data to the device, or data from it.
        let transfer_type = match (setup.length, setup.is_in()) {
            (0, _) => 0,
            (_, false) => 2,
            (_, true) => 3,
        };
        Self {
            parameter: setup.to_u64(),
            status: 8,
            control: Self::of_type(trb_type::SETUP_STAGE).control | IMMEDIATE_DATA | transfer_type << 16,
        }
    }

    /// The data stage of a control transfer. It is reported by itself, so
    /// that the driver learns how many bytes went over.
    pub fn data_stage(buffer: u64, length: u16, to_host: bool) -> Self {
        Self {
            parameter: buffer,
            status: length as u32,
            control: Self::of_type(trb_type::DATA_STAGE).control
                | INTERRUPT_ON_COMPLETION
                | if to_host { DIRECTION_IN } else { 0 },
        }
    }

    /// The last stage of a control transfer, for the request `setup`: an
    /// empty packet against the direction of the data.
    pub fn status_stage(setup: &Setup) -> Self {
        let to_host = setup.length == 0 || !setup.is_in();
        Self {
            control: Self::of_type(trb_type::STATUS_STAGE).control
                | INTERRUPT_ON_COMPLETION
                | if to_host { DIRECTION_IN } else { 0 },
            ..Self::default()
        }
    }
}

/// What the controller reports on its event ring (section 6.4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A transfer TRB was carried out, or failed.
    Transfer {
        slot: u8,
        /// Index of the endpoint in the device context.
        endpoint: u8,
        code: u8,
        /// Bytes of the TRB that were not transferred.
        residual: u32,
        /// Address of the TRB.
        pointer: u64,
    },
    /// A command was carried out, or failed.
    Command {
        /// Address of the command TRB.
        pointer: u64,
        code: u8,
        /// The slot the command was about; for "enable slot", the new slot.
        slot: u8,
    },
    /// Something changed at a port of the controller.
    Port { port: u8 },
    /// An event DuffOS has no use for.
    Other { kind: u8, code: u8 },
}

impl Event {
    /// Reads an event TRB.
    pub fn decode(trb: &Trb) -> Self {
        let code = (trb.status >> 24) as u8;
        let slot = (trb.control >> SLOT_SHIFT) as u8;
        match trb.kind() {
            trb_type::TRANSFER_EVENT => Event::Transfer {
                slot,
                endpoint: ((trb.control >> ENDPOINT_SHIFT) & 0x1F) as u8,
                code,
                residual: trb.status & 0x00FF_FFFF,
                pointer: trb.parameter,
            },
            trb_type::COMMAND_COMPLETION_EVENT => Event::Command {
                pointer: trb.parameter,
                code,
                slot,
            },
            trb_type::PORT_STATUS_CHANGE_EVENT => Event::Port {
                port: (trb.parameter >> 24) as u8,
            },
            kind => Event::Other { kind, code },
        }
    }
}

/// The writing side of a command or transfer ring of one segment, whose
/// last TRB is a link back to the first (section 4.9).
///
/// It only keeps count; the memory of the ring belongs to the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Producer {
    /// Number of TRBs in the segment, the link included.
    size: usize,
    /// Index of the next TRB to write.
    enqueue: usize,
    /// The value of the cycle bit that marks a TRB as new.
    cycle: bool,
}

/// Where the next TRB of a ring goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Index of the TRB in the segment.
    pub index: usize,
    /// The cycle bit to give it.
    pub cycle: bool,
    /// If the ring was wrapped to make room: the cycle bit the link TRB at
    /// the end of the segment has to be given first, so that the controller
    /// follows it.
    pub link_cycle: Option<bool>,
}

impl Producer {
    /// A ring of `size` TRBs (at least two), empty, as the controller
    /// expects it when it is told about the ring with a cycle bit of 1.
    pub const fn new(size: usize) -> Self {
        assert!(size >= 2);
        Self {
            size,
            enqueue: 0,
            cycle: true,
        }
    }

    /// Index of the next TRB that will be written.
    pub fn enqueue_index(&self) -> usize {
        self.enqueue
    }

    /// The cycle bit a new TRB gets at the moment.
    pub fn cycle(&self) -> bool {
        self.cycle
    }

    /// Index of the link TRB.
    pub fn link_index(&self) -> usize {
        self.size - 1
    }

    /// Takes the place of the next TRB.
    pub fn place(&mut self) -> Placement {
        let mut link_cycle = None;
        if self.enqueue == self.link_index() {
            link_cycle = Some(self.cycle);
            self.cycle = !self.cycle;
            self.enqueue = 0;
        }
        let placement = Placement {
            index: self.enqueue,
            cycle: self.cycle,
            link_cycle,
        };
        self.enqueue += 1;
        placement
    }
}

/// The reading side of the event ring, which has one segment and no link:
/// the controller starts over at its beginning and turns the cycle bit
/// around each time (section 4.9.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consumer {
    size: usize,
    dequeue: usize,
    cycle: bool,
}

impl Consumer {
    /// The reader of an empty event ring of `size` TRBs.
    pub const fn new(size: usize) -> Self {
        assert!(size >= 1);
        Self {
            size,
            dequeue: 0,
            cycle: true,
        }
    }

    /// Index of the next event to look at.
    pub fn index(&self) -> usize {
        self.dequeue
    }

    /// The next event, if the controller has written one, and moves on
    /// behind it. `read` copies the TRB at an index out of the ring.
    ///
    /// The controller writes the cycle bit last, but it may be writing while
    /// the TRB is being copied: the copy then has the new bit, and in front
    /// of it the pointer of an old event. What counts is therefore read once
    /// more, after the bit has said that the event is there. (Without that
    /// the end of a transfer was now and then taken for an old one, and a
    /// USB disk "did not respond".)
    pub fn next_event(&mut self, mut read: impl FnMut(usize) -> Trb) -> Option<Trb> {
        let index = self.dequeue;
        if read(index).cycle() != self.cycle {
            return None;
        }
        self.dequeue += 1;
        if self.dequeue == self.size {
            self.dequeue = 0;
            self.cycle = !self.cycle;
        }
        Some(read(index))
    }
}

// --- Contexts (section 6.2) -------------------------------------------------

/// Number of 32-bit words of a context that carry a meaning. A controller
/// with 64-byte contexts has eight more, which are reserved.
pub const CONTEXT_WORDS: usize = 8;
/// Number of contexts in a device context: the slot and 31 endpoints.
pub const DEVICE_CONTEXTS: usize = 32;
/// Index of the control endpoint in a device context.
pub const CONTROL_ENDPOINT: u8 = 1;

/// The index of an endpoint in a device context, from its number and
/// direction.
pub fn endpoint_index(number: u8, to_host: bool) -> u8 {
    (number & 0x0F) * 2 + to_host as u8
}

/// The address of an endpoint as its device knows it (the number, and the
/// highest bit for the direction towards the host), from its index in a
/// device context.
pub fn endpoint_address(index: u8) -> u8 {
    (index >> 1) | if index & 1 != 0 { 0x80 } else { 0 }
}

/// Offset of the slot context in an input context whose contexts are
/// `context_bytes` long: it follows the input control context.
pub fn input_slot_offset(context_bytes: usize) -> usize {
    context_bytes
}

/// Offset of the context of an endpoint in an input context.
pub fn input_endpoint_offset(context_bytes: usize, endpoint: u8) -> usize {
    context_bytes * (endpoint as usize + 1)
}

/// Offset of the context of an endpoint in a device context.
pub fn device_endpoint_offset(context_bytes: usize, endpoint: u8) -> usize {
    context_bytes * endpoint as usize
}

/// Size of an input context: the input control context and a device context.
pub fn input_context_bytes(context_bytes: usize) -> usize {
    context_bytes * (DEVICE_CONTEXTS + 1)
}

/// A context as it lies in memory.
pub fn context_bytes(words: &[u32; CONTEXT_WORDS]) -> [u8; CONTEXT_WORDS * 4] {
    let mut bytes = [0; CONTEXT_WORDS * 4];
    for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *chunk = word.to_le_bytes();
    }
    bytes
}

/// The input control context: which contexts of the input context the
/// controller is to drop and which to take over. Bit 0 stands for the slot
/// context, bit N for the endpoint with index N.
pub fn input_control(drop: u32, add: u32) -> [u32; CONTEXT_WORDS] {
    let mut words = [0; CONTEXT_WORDS];
    words[0] = drop;
    words[1] = add;
    words
}

/// The contexts to take over when endpoints with these indices are added to a
/// device, for [`input_control`]. `None` if two of them have the same index, or
/// if one is that of the control endpoint, which every device has from the
/// beginning. A device can say so of its endpoints, and the controller would
/// take one for the other.
pub fn contexts_to_add(endpoints: impl IntoIterator<Item = u8>) -> Option<u32> {
    // The slot context belongs to every change of the endpoints.
    let mut contexts = 1u32;
    for index in endpoints {
        let bit = 1u32.checked_shl(index as u32)?;
        if index <= CONTROL_ENDPOINT || contexts & bit != 0 {
            return None;
        }
        contexts |= bit;
    }
    Some(contexts)
}

/// What the controller has to know of a hub to reach the devices behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HubSetup {
    pub ports: u8,
    /// The time a high-speed hub needs between two transactions with slower
    /// devices, 0 to 3; zero for any other hub.
    pub think_time: u8,
}

/// Who talks to a low- or full-speed device behind a high-speed hub: on the
/// way to that hub everything goes at high speed, and the hub does the rest.
/// There can be slower hubs in between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Translator {
    /// The slot of the high-speed hub.
    pub slot: u8,
    /// The port of that hub the device is behind.
    pub port: u8,
}

/// What a slot context says about a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotSetup {
    /// The speed, as the port register numbers it.
    pub speed_id: u8,
    /// The highest endpoint index in use.
    pub entries: u8,
    /// Where the device is connected.
    pub path: Path,
    pub translator: Option<Translator>,
    /// `None` for a device that is no hub, and as long as nothing is known
    /// about its ports.
    pub hub: Option<HubSetup>,
}

/// Builds a slot context.
pub fn slot_context(setup: &SlotSetup) -> [u32; CONTEXT_WORDS] {
    let mut words = [0; CONTEXT_WORDS];
    words[0] = setup.path.route_string() | (setup.speed_id as u32 & 0xF) << 20 | (setup.entries as u32 & 0x1F) << 27;
    words[1] = (setup.path.root_port() as u32) << 16;
    if let Some(hub) = setup.hub {
        words[0] |= 1 << 26;
        words[1] |= (hub.ports as u32) << 24;
        words[2] |= (hub.think_time as u32 & 0x3) << 16;
    }
    if let Some(translator) = setup.translator {
        words[2] |= translator.slot as u32 | (translator.port as u32) << 8;
    }
    words
}

/// Offset of the fourth word of a slot context, which the controller fills in.
pub const SLOT_STATE_OFFSET: usize = 12;

/// The address the controller has given a device, from the fourth word of its
/// slot context.
pub fn device_address(word3: u32) -> u8 {
    word3 as u8
}

/// The state of a slot, from the fourth word of its context: 0 disabled,
/// 1 default, 2 addressed, 3 configured.
pub fn slot_state(word3: u32) -> u8 {
    (word3 >> 27) as u8
}

/// The states of an endpoint, as the first word of its context gives them.
pub mod endpoint_state {
    pub const DISABLED: u8 = 0;
    pub const RUNNING: u8 = 1;
    /// A transfer failed; the endpoint waits for a reset.
    pub const HALTED: u8 = 2;
    pub const STOPPED: u8 = 3;
    pub const ERROR: u8 = 4;
}

/// The state of an endpoint, from the first word of its context.
pub fn endpoint_state(word0: u32) -> u8 {
    (word0 & 0x7) as u8
}

/// The kinds of endpoints, as an endpoint context numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointKind {
    BulkOut = 2,
    Control = 4,
    BulkIn = 6,
    InterruptIn = 7,
}

/// What an endpoint context says about an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndpointSetup {
    pub kind: EndpointKind,
    /// Largest packet in bytes.
    pub max_packet: u16,
    /// Packets beyond the first that go over in one burst.
    pub max_burst: u8,
    /// The polling period as a power of two, in units of 125 microseconds.
    pub interval: u8,
    /// Address of the first TRB of the transfer ring. The ring is new, so
    /// its cycle bit starts at 1.
    pub ring: u64,
    /// The usual length of a transfer, a hint for the controller.
    pub average_length: u16,
}

/// Builds an endpoint context.
pub fn endpoint_context(setup: &EndpointSetup) -> [u32; CONTEXT_WORDS] {
    let mut words = [0; CONTEXT_WORDS];
    words[0] = (setup.interval as u32) << 16;
    // Three attempts before a transfer counts as failed.
    words[1] = 3 << 1 | (setup.kind as u32) << 3 | (setup.max_burst as u32) << 8 | (setup.max_packet as u32) << 16;
    words[2] = (setup.ring as u32 & !0xF) | 1;
    words[3] = (setup.ring >> 32) as u32;
    // For an interrupt endpoint: the most data it moves per period.
    let payload = match setup.kind {
        EndpointKind::InterruptIn => setup.max_packet as u32 * (setup.max_burst as u32 + 1),
        _ => 0,
    };
    words[4] = setup.average_length as u32 | (payload & 0xFFFF) << 16;
    words
}

/// The polling period of an interrupt endpoint as the endpoint context
/// wants it: the exponent N of a period of 2^N times 125 microseconds
/// (section 6.2.3.6). `interval` is the value of the endpoint descriptor,
/// whose unit depends on the speed.
pub fn interrupt_interval(speed: Speed, interval: u8) -> u8 {
    match speed {
        // The descriptor holds the exponent plus one.
        Speed::High | Speed::Super => interval.clamp(1, 16) - 1,
        // The descriptor holds milliseconds; the period is rounded down to
        // a power of two.
        Speed::Low | Speed::Full => {
            let microframes = interval.max(1) as u32 * 8;
            (microframes.ilog2() as u8).clamp(3, 10)
        }
    }
}

/// The polling period, in microseconds, that an exponent of
/// [`interrupt_interval`] stands for.
pub fn interval_microseconds(interval: u8) -> u32 {
    125 << interval.min(16)
}

// --- Registers --------------------------------------------------------------

/// A version number in binary coded decimal, as controllers report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BcdVersion(pub u16);

impl fmt::Display for BcdVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:x}.{:x}", self.0 >> 8, (self.0 >> 4) & 0xF)?;
        match self.0 & 0xF {
            0 => Ok(()),
            patch => write!(f, ".{patch:x}"),
        }
    }
}

/// Number of 32-bit capability registers [`Capabilities::parse`] reads.
pub const CAPABILITY_WORDS: usize = 7;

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
    /// Offset of the first extended capability; zero if there is none.
    pub extended_offset: usize,
    /// Offset of the doorbell registers.
    pub doorbell_offset: usize,
    /// Offset of the runtime registers.
    pub runtime_offset: usize,
}

impl Capabilities {
    /// Reads the capability registers: the first [`CAPABILITY_WORDS`]
    /// 32-bit words of the register block.
    pub fn parse(words: &[u32; CAPABILITY_WORDS]) -> Self {
        let [first, structural1, structural2, _, capability1, doorbell, runtime] = *words;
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
    use crate::usb::descriptor;

    #[test]
    fn trb_memory_layout() {
        let trb = Trb {
            parameter: 0x1122_3344_5566_7788,
            status: 0x99AA_BBCC,
            control: 0xDDEE_FF01,
        };
        let bytes = trb.to_bytes();
        assert_eq!(bytes, [0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0xCC, 0xBB, 0xAA, 0x99, 0x01, 0xFF, 0xEE, 0xDD]);
        assert_eq!(Trb::from_bytes(&bytes), trb);
        assert!(trb.cycle());
        assert!(!trb.with_cycle(false).cycle());
        assert_eq!(trb.with_cycle(false).control, 0xDDEE_FF00);
    }

    #[test]
    fn command_trbs() {
        let trb = Trb::enable_slot(0);
        assert_eq!((trb.parameter, trb.status, trb.control), (0, 0, 9 << 10));
        assert_eq!(Trb::enable_slot(3).control, 9 << 10 | 3 << 16);
        let trb = Trb::address_device(5, 0x1234_5000);
        assert_eq!((trb.parameter, trb.control), (0x1234_5000, 11 << 10 | 5 << 24));
        assert_eq!(Trb::configure_endpoint(2, 0x8000).control, 12 << 10 | 2 << 24);
        assert_eq!(Trb::evaluate_context(2, 0x8000).control, 13 << 10 | 2 << 24);
        assert_eq!(Trb::disable_slot(7).control, 10 << 10 | 7 << 24);
        assert_eq!(Trb::reset_endpoint(1, 3).control, 14 << 10 | 3 << 16 | 1 << 24);
        assert_eq!(Trb::stop_endpoint(1, 4).control, 15 << 10 | 4 << 16 | 1 << 24);
        let trb = Trb::set_dequeue_pointer(1, 3, 0x7_0000_1230, true);
        assert_eq!((trb.parameter, trb.control), (0x7_0000_1231, 16 << 10 | 3 << 16 | 1 << 24));
        assert_eq!(Trb::set_dequeue_pointer(1, 3, 0x1230, false).parameter, 0x1230);
        let nothing = Trb::no_op_command();
        assert_eq!((nothing.parameter, nothing.status, nothing.control), (0, 0, 23 << 10));
        let link = Trb::link(0xABC000);
        assert_eq!((link.parameter, link.kind(), link.control & 2), (0xABC000, trb_type::LINK, 2));
    }

    #[test]
    fn control_transfer_trbs() {
        // Data from the device.
        let setup = Setup::get_descriptor(descriptor::DEVICE, 0, 0, 18);
        let trb = Trb::setup_stage(&setup);
        assert_eq!(trb.parameter.to_le_bytes(), [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00]);
        assert_eq!(trb.status, 8);
        assert_eq!(trb.control, 2 << 10 | 1 << 6 | 3 << 16);
        let data = Trb::data_stage(0x5000, 18, true);
        assert_eq!((data.parameter, data.status), (0x5000, 18));
        assert_eq!(data.control, 3 << 10 | 1 << 5 | 1 << 16);
        // The status stage goes the other way.
        assert_eq!(Trb::status_stage(&setup).control, 4 << 10 | 1 << 5);

        // No data: the status comes from the device.
        let setup = Setup::set_configuration(1);
        assert_eq!(Trb::setup_stage(&setup).control, 2 << 10 | 1 << 6);
        assert_eq!(Trb::status_stage(&setup).control, 4 << 10 | 1 << 5 | 1 << 16);

        // Data to the device.
        let setup = Setup::class_interface(false, 0x09, 0x0200, 0, 1);
        assert_eq!(Trb::setup_stage(&setup).control, 2 << 10 | 1 << 6 | 2 << 16);
        assert_eq!(Trb::data_stage(0x5000, 1, false).control, 3 << 10 | 1 << 5);
        assert_eq!(Trb::status_stage(&setup).control, 4 << 10 | 1 << 5 | 1 << 16);
    }

    #[test]
    fn normal_trb() {
        let trb = Trb::normal(0x9_0000, 65536);
        assert_eq!((trb.parameter, trb.status), (0x9_0000, 65536));
        assert_eq!(trb.control, 1 << 10 | 1 << 5 | 1 << 2);
    }

    #[test]
    fn events() {
        let transfer = Trb {
            parameter: 0x4000_1010,
            status: 13 << 24 | 500,
            control: 32 << 10 | 3 << 16 | 2 << 24 | 1,
        };
        assert_eq!(
            Event::decode(&transfer),
            Event::Transfer {
                slot: 2,
                endpoint: 3,
                code: completion::SHORT_PACKET,
                residual: 500,
                pointer: 0x4000_1010
            }
        );
        let command = Trb {
            parameter: 0x4000_2000,
            status: 1 << 24,
            control: 33 << 10 | 4 << 24,
        };
        assert_eq!(Event::decode(&command), Event::Command { pointer: 0x4000_2000, code: 1, slot: 4 });
        let port = Trb {
            parameter: 6 << 24,
            status: 1 << 24,
            control: 34 << 10,
        };
        assert_eq!(Event::decode(&port), Event::Port { port: 6 });
        let other = Trb {
            parameter: 0,
            status: 21 << 24,
            control: 37 << 10,
        };
        assert_eq!(Event::decode(&other), Event::Other { kind: 37, code: 21 });
        assert_eq!(completion::name(6), "stall");
        assert_eq!(completion::name(4), "USB transaction error");
        assert_eq!(completion::name(200), "unknown completion code");
    }

    #[test]
    fn producer_wraps_through_the_link() {
        let mut ring = Producer::new(4);
        assert_eq!(ring.link_index(), 3);
        for index in 0..3 {
            assert_eq!(ring.place(), Placement { index, cycle: true, link_cycle: None });
        }
        // The fourth TRB does not fit: the link is handed over with the old
        // cycle bit, and the ring starts again with the new one.
        assert_eq!(ring.enqueue_index(), 3);
        assert_eq!(ring.place(), Placement { index: 0, cycle: false, link_cycle: Some(true) });
        assert_eq!(ring.place(), Placement { index: 1, cycle: false, link_cycle: None });
        assert_eq!(ring.place(), Placement { index: 2, cycle: false, link_cycle: None });
        assert_eq!(ring.place(), Placement { index: 0, cycle: true, link_cycle: Some(false) });
        assert!(ring.cycle());
        assert_eq!(ring.enqueue_index(), 1);
    }

    #[test]
    fn consumer_follows_the_cycle_bit() {
        // The memory of the ring, and what the controller writes into it.
        let mut memory = [Trb::default(); 3];
        let event = |number: u64, cycle| Trb {
            parameter: number,
            ..Trb::default().with_cycle(cycle)
        };
        let mut ring = Consumer::new(3);
        // Nothing written yet: the memory is zero.
        assert_eq!(ring.next_event(|index| memory[index]), None);
        assert_eq!(ring.index(), 0);
        for index in 0..3 {
            memory[index] = event(index as u64, true);
            assert_eq!(ring.next_event(|index| memory[index]), Some(event(index as u64, true)));
        }
        // Back at the start, where the old events still have the old bit.
        assert_eq!(ring.index(), 0);
        assert_eq!(ring.next_event(|index| memory[index]), None);
        memory[0] = event(3, false);
        assert_eq!(ring.next_event(|index| memory[index]), Some(event(3, false)));
        assert_eq!(ring.index(), 1);
    }

    #[test]
    fn an_event_that_is_written_while_it_is_copied_comes_out_whole() {
        let written = Trb {
            parameter: 0x2000,
            status: (completion::SUCCESS as u32) << 24,
            control: (trb_type::TRANSFER_EVENT as u32) << TYPE_SHIFT | CYCLE,
        };
        // The first copy began before the controller wrote and ended after
        // it: the pointer is still the old one, the cycle bit is new.
        let torn = Trb { parameter: 0x1000, ..written };
        let mut copies = [torn, written].into_iter();
        let event = Consumer::new(1).next_event(|_| copies.next().unwrap());
        assert_eq!(event, Some(written));
    }

    #[test]
    fn contexts() {
        assert_eq!(endpoint_index(0, true), CONTROL_ENDPOINT);
        assert_eq!(endpoint_index(1, true), 3);
        assert_eq!(endpoint_index(2, false), 4);
        assert_eq!(endpoint_index(15, true), 31);
        assert_eq!(endpoint_address(3), 0x81);
        assert_eq!(endpoint_address(4), 0x02);
        assert_eq!(endpoint_address(31), 0x8F);
        for size in [32, 64] {
            assert_eq!(input_slot_offset(size), size);
            assert_eq!(input_endpoint_offset(size, 1), 2 * size);
            assert_eq!(input_endpoint_offset(size, 31), 32 * size);
            assert_eq!(device_endpoint_offset(size, 1), size);
            assert_eq!(input_context_bytes(size), 33 * size);
        }
        assert_eq!(input_control(0, 0b1011), [0, 0b1011, 0, 0, 0, 0, 0, 0]);

        assert_eq!(slot_state(2 << 27 | 9), 2);
        assert_eq!(device_address(2 << 27 | 9), 9);

        let control = endpoint_context(&EndpointSetup {
            kind: EndpointKind::Control,
            max_packet: 64,
            max_burst: 0,
            interval: 0,
            ring: 0x1_2345_6000,
            average_length: 8,
        });
        assert_eq!(control, [0, 3 << 1 | 4 << 3 | 64 << 16, 0x2345_6001, 1, 8, 0, 0, 0]);
        let interrupt = endpoint_context(&EndpointSetup {
            kind: EndpointKind::InterruptIn,
            max_packet: 8,
            max_burst: 0,
            interval: 6,
            ring: 0x7000,
            average_length: 8,
        });
        assert_eq!(interrupt, [6 << 16, 3 << 1 | 7 << 3 | 8 << 16, 0x7001, 0, 8 | 8 << 16, 0, 0, 0]);
        let bulk = endpoint_context(&EndpointSetup {
            kind: EndpointKind::BulkIn,
            max_packet: 1024,
            max_burst: 15,
            interval: 0,
            ring: 0x9000,
            average_length: 3072,
        });
        assert_eq!(bulk[1], 3 << 1 | 6 << 3 | 15 << 8 | 1024 << 16);
        assert_eq!(bulk[4], 3072);
        assert_eq!(endpoint_state(0x0001_0002), endpoint_state::HALTED);

        let bytes = context_bytes(&[0x0403_0201, 0, 0, 0, 0, 0, 0, 0x0D0C_0B0A]);
        assert_eq!(bytes[..4], [1, 2, 3, 4]);
        assert_eq!(bytes[28..], [0x0A, 0x0B, 0x0C, 0x0D]);
    }

    #[test]
    fn what_the_controller_is_told_about_a_device() {
        // A high-speed device on port 5 with endpoints up to index 3.
        let device = SlotSetup {
            speed_id: speed_id(Speed::High),
            entries: 3,
            path: Path::root(5),
            translator: None,
            hub: None,
        };
        assert_eq!(slot_context(&device), [3 << 20 | 3 << 27, 5 << 16, 0, 0, 0, 0, 0, 0]);
        // A hub is that and more.
        let hub = SlotSetup {
            hub: Some(HubSetup { ports: 7, think_time: 2 }),
            ..device
        };
        assert_eq!(slot_context(&hub)[..3], [3 << 20 | 1 << 26 | 3 << 27, 7 << 24 | 5 << 16, 2 << 16]);
        // A low-speed device on port 1 of a hub on port 2 of that hub.
        let slow = SlotSetup {
            speed_id: speed_id(Speed::Low),
            path: Path::root(5).child(2).and_then(|path| path.child(1)).unwrap(),
            translator: Some(Translator { slot: 9, port: 2 }),
            ..device
        };
        assert_eq!(slot_context(&slow)[..3], [0x12 | 2 << 20 | 3 << 27, 5 << 16, 2 << 8 | 9]);
    }

    #[test]
    fn every_endpoint_that_is_added_has_an_index_of_its_own() {
        assert_eq!(contexts_to_add([]), Some(1));
        assert_eq!(contexts_to_add([3]), Some(0b1001));
        // Both directions of one number are two endpoints.
        assert_eq!(contexts_to_add([endpoint_index(2, true), endpoint_index(2, false)]), Some(0b11_0001));
        assert_eq!(contexts_to_add(2..=31), Some(!0b10));
        assert_eq!(contexts_to_add([3, 4, 3]), None);
        assert_eq!(contexts_to_add([31, 31]), None);
        // The slot, the control endpoint, and one that cannot be.
        assert_eq!(contexts_to_add([0]), None);
        assert_eq!(contexts_to_add([3, CONTROL_ENDPOINT]), None);
        assert_eq!(contexts_to_add([32]), None);
    }

    #[test]
    fn interrupt_intervals() {
        // High speed: 2^(n-1) microframes.
        assert_eq!(interrupt_interval(Speed::High, 7), 6);
        assert_eq!(interval_microseconds(6), 8000);
        assert_eq!(interrupt_interval(Speed::High, 1), 0);
        assert_eq!(interrupt_interval(Speed::High, 0), 0);
        assert_eq!(interrupt_interval(Speed::Super, 16), 15);
        assert_eq!(interrupt_interval(Speed::Super, 200), 15);
        // Full and low speed: milliseconds, rounded down to a power of two.
        assert_eq!(interrupt_interval(Speed::Full, 10), 6);
        assert_eq!(interrupt_interval(Speed::Full, 8), 6);
        assert_eq!(interrupt_interval(Speed::Low, 1), 3);
        assert_eq!(interrupt_interval(Speed::Low, 0), 3);
        assert_eq!(interrupt_interval(Speed::Full, 255), 10);
        assert_eq!(interval_microseconds(3), 1000);
        assert_eq!(interval_microseconds(10), 128_000);
    }

    #[test]
    fn capability_registers() {
        // A controller with 64 slots, 8 ports, 64-byte contexts, 64-bit
        // addresses, 37 scratchpad pages and extended capabilities at 0x20.
        let structural2 = (37 >> 5) << 21 | (37 & 0x1F) << 27 | 0x4 << 4;
        let words = [0x0100_0040, 8 << 24 | 1 << 8 | 64, structural2, 0, 0x0008_0005, 0x2000, 0x1000];
        let capabilities = Capabilities::parse(&words);
        assert_eq!(capabilities.operational_offset, 0x40);
        assert_eq!(capabilities.version.0, 0x0100);
        assert_eq!((capabilities.max_slots, capabilities.max_ports), (64, 8));
        assert_eq!(capabilities.scratchpad_buffers, 37);
        assert!(capabilities.wide_addresses);
        assert_eq!(capabilities.context_bytes, 64);
        assert_eq!(capabilities.extended_offset, 0x20);
        assert_eq!((capabilities.doorbell_offset, capabilities.runtime_offset), (0x2000, 0x1000));

        let plain = Capabilities::parse(&[0x0110_0020, 4 << 24 | 16, 0, 0, 0, 0x803, 0x61F]);
        assert_eq!(plain.context_bytes, 32);
        assert!(!plain.wide_addresses);
        assert_eq!(plain.scratchpad_buffers, 0);
        assert_eq!(plain.extended_offset, 0);
        assert_eq!((plain.doorbell_offset, plain.runtime_offset), (0x800, 0x600));
    }

    #[test]
    fn versions() {
        assert_eq!(format!("{}", BcdVersion(0x0100)), "1.0");
        assert_eq!(format!("{}", BcdVersion(0x0110)), "1.1");
        assert_eq!(format!("{}", BcdVersion(0x0096)), "0.9.6");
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
