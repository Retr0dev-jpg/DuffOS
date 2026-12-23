//! Transfer request blocks: the unit of every ring, and the events that the
//! controller reports with them.

use crate::usb::Setup;

/// Size of a transfer request block.
pub const TRB_BYTES: usize = 16;

/// Types of TRBs (section 6.4.6).
pub mod trb_type {
    pub const NORMAL: u8 = 1;
    pub const SETUP_STAGE: u8 = 2;
    pub const DATA_STAGE: u8 = 3;
    pub const STATUS_STAGE: u8 = 4;
    pub const ISOCHRONOUS: u8 = 5;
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
    pub const BANDWIDTH: u8 = 8;
    pub const NO_SLOTS: u8 = 9;
    pub const SHORT_PACKET: u8 = 13;
    /// An isochronous endpoint had nothing to send when it was its turn.
    pub const RING_UNDERRUN: u8 = 14;
    /// An isochronous endpoint had nowhere to put what it received.
    pub const RING_OVERRUN: u8 = 15;
    /// An isochronous packet of USB 3 was left out, because the device was not
    /// awake in time.
    pub const NO_PING_RESPONSE: u8 = 20;
    /// The controller did not come to an isochronous packet in time.
    pub const MISSED_SERVICE: u8 = 23;
    pub const STOPPED: u8 = 26;
    pub const STOPPED_LENGTH_INVALID: u8 = 27;
    pub const STOPPED_SHORT_PACKET: u8 = 28;
    /// As [`BANDWIDTH`], for a device whose bus the controller does not look
    /// after itself.
    pub const SECONDARY_BANDWIDTH: u8 = 35;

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
            BANDWIDTH => "bandwidth error",
            NO_SLOTS => "no device slots available",
            10 => "invalid stream type",
            11 => "slot not enabled",
            12 => "endpoint not enabled",
            SHORT_PACKET => "short packet",
            RING_UNDERRUN => "ring underrun",
            RING_OVERRUN => "ring overrun",
            17 => "parameter error",
            18 => "bandwidth overrun",
            19 => "context state error",
            NO_PING_RESPONSE => "no ping response",
            21 => "event ring full",
            22 => "incompatible device",
            MISSED_SERVICE => "missed service",
            24 => "command ring stopped",
            25 => "command aborted",
            STOPPED | STOPPED_LENGTH_INVALID | STOPPED_SHORT_PACKET => "stopped",
            29 => "max exit latency too large",
            31 => "isochronous buffer overrun",
            SECONDARY_BANDWIDTH => "secondary bandwidth error",
            36 => "split transaction error",
            _ => "unknown completion code",
        }
    }
}

/// TRB control word: the bit that says which side owns the TRB.
pub(super) const CYCLE: u32 = 1 << 0;
/// Link TRB: the cycle bit changes its meaning behind this TRB.
const TOGGLE_CYCLE: u32 = 1 << 1;
/// Transfer TRB: report a transfer that ended early.
const INTERRUPT_ON_SHORT_PACKET: u32 = 1 << 2;
/// Transfer and link TRBs: the transfer goes on in the next TRB.
const CHAIN: u32 = 1 << 4;
/// Transfer TRB: report the completion of this TRB.
const INTERRUPT_ON_COMPLETION: u32 = 1 << 5;
/// Setup stage TRB: the parameter is the data, not a pointer to it.
const IMMEDIATE_DATA: u32 = 1 << 6;
/// Isochronous TRB: put the event into the ring, and do not interrupt for it.
const NO_INTERRUPT: u32 = 1 << 9;
/// Isochronous TRB: as soon as possible, and not in a certain frame.
const AS_SOON_AS_POSSIBLE: u32 = 1 << 31;
/// Address device command: do not send the address to the device yet.
/// Reset endpoint command and others use the same bit for other things.
pub(super) const TYPE_SHIFT: u32 = 10;
/// Transfer TRB: how much of the transfer is left behind this TRB, 31 for
/// everything above that.
const SIZE_LEFT_SHIFT: u32 = 17;
const MOST_SIZE_LEFT: u32 = 31;
/// Isochronous TRB: how many bursts its packets take, less one, and how many
/// packets the last of them has, less one.
const BURSTS_SHIFT: u32 = 7;
const LAST_BURST_SHIFT: u32 = 16;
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

    /// The same link TRB in the middle of a transfer (`true`), or between two.
    pub fn with_chain(self, chained: bool) -> Self {
        Self {
            control: (self.control & !CHAIN) | if chained { CHAIN } else { 0 },
            ..self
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

    /// The same transfer TRB as one that is not the last of its transfer: only
    /// the last one reports that it is done. If the transfer ends early, the TRB
    /// it ends in says so all the same. `left` is what comes behind this TRB
    /// ([`super::Chain`] knows how that is counted).
    pub fn with_more_to_come(self, left: u32) -> Self {
        Self {
            status: self.status | left.min(MOST_SIZE_LEFT) << SIZE_LEFT_SHIFT,
            control: (self.control & !INTERRUPT_ON_COMPLETION) | CHAIN,
            ..self
        }
    }

    /// Whether the transfer goes on in the next TRB.
    pub fn is_chained(&self) -> bool {
        self.control & CHAIN != 0
    }

    /// What an isochronous endpoint moves in one of its periods: `length` bytes
    /// to or from the buffer at `buffer`, as soon as it is its turn. With `quiet`
    /// the controller does not interrupt when that is done, and only writes the
    /// event.
    pub fn isochronous(buffer: u64, length: u32, bursts: Bursts, quiet: bool) -> Self {
        Self {
            parameter: buffer,
            status: length & 0x1_FFFF,
            control: Self::of_type(trb_type::ISOCHRONOUS).control
                | INTERRUPT_ON_COMPLETION
                | INTERRUPT_ON_SHORT_PACKET
                | (bursts.count as u32 & 0x3) << BURSTS_SHIFT
                | (bursts.last as u32 & 0xF) << LAST_BURST_SHIFT
                | if quiet { NO_INTERRUPT } else { 0 }
                | AS_SOON_AS_POSSIBLE,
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

/// How the packets of one period of an isochronous endpoint are divided into
/// bursts (section 4.11.2.3). Both numbers are one less than what they count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bursts {
    pub count: u8,
    /// The packets of the last burst.
    pub last: u8,
}

impl Bursts {
    /// The bursts of `length` bytes on an endpoint with packets of `max_packet`
    /// bytes and up to `max_burst` packets beyond the first in a burst. No bytes
    /// are a packet as well, an empty one.
    pub fn of(length: u32, max_packet: u16, max_burst: u8) -> Self {
        let packets = length.div_ceil(max_packet.max(1) as u32).max(1);
        let burst = max_burst as u32 + 1;
        Self {
            count: (packets.div_ceil(burst) - 1) as u8,
            last: ((packets - 1) % burst) as u8,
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
        assert_eq!(link.with_chain(true).control, 6 << 10 | 1 << 4 | 1 << 1);
        assert_eq!(link.with_chain(true).with_chain(false), link);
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
        // One with others behind it: it is not reported unless the transfer
        // ends in it, and says how much is left.
        let trb = trb.with_more_to_come(3);
        assert_eq!((trb.status, trb.control), (3 << 17 | 65536, 1 << 10 | 1 << 4 | 1 << 2));
        assert!(trb.is_chained() && !Trb::normal(0, 0).is_chained());
        assert_eq!(Trb::normal(0, 0).with_more_to_come(2000).status, 31 << 17);
    }

    #[test]
    fn isochronous_trbs() {
        // A millisecond of sound at full speed.
        let one = Bursts::of(192, 192, 0);
        assert_eq!(one, Bursts { count: 0, last: 0 });
        let trb = Trb::isochronous(0x9_0000, 192, one, false);
        assert_eq!((trb.parameter, trb.status), (0x9_0000, 192));
        assert_eq!(trb.control, 1 << 31 | 5 << 10 | 1 << 5 | 1 << 2);
        assert_eq!(Trb::isochronous(0, 192, one, true).control, trb.control | 1 << 9);

        // Nothing at all is an empty packet.
        assert_eq!(Bursts::of(0, 192, 0), one);
        // Up to three packets in a period at high speed.
        assert_eq!(Bursts::of(1024, 1024, 2), Bursts { count: 0, last: 0 });
        assert_eq!(Bursts::of(1025, 1024, 2), Bursts { count: 0, last: 1 });
        assert_eq!(Bursts::of(3072, 1024, 2), Bursts { count: 0, last: 2 });
        // Up to three bursts of sixteen at the speed of USB 3.
        assert_eq!(Bursts::of(16 * 1024, 1024, 15), Bursts { count: 0, last: 15 });
        assert_eq!(Bursts::of(16 * 1024 + 1, 1024, 15), Bursts { count: 1, last: 0 });
        assert_eq!(Bursts::of(48 * 1024, 1024, 15), Bursts { count: 2, last: 15 });
        let most = Trb::isochronous(0, 48 * 1024, Bursts::of(48 * 1024, 1024, 15), false);
        assert_eq!(most.control, trb.control | 2 << 7 | 15 << 16);
        // A device that gives no size for its packets.
        assert_eq!(Bursts::of(5, 0, 0), Bursts { count: 4, last: 0 });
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
}
