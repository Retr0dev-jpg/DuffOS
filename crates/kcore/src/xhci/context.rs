//! Contexts: what the controller knows about a device and its endpoints
//! (section 6.2).

use crate::usb::Speed;
use crate::usb::path::Path;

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

/// Whether the endpoint with this index in a device context sends to the host.
pub fn is_to_host(index: u8) -> bool {
    index & 1 != 0
}

/// The address of an endpoint as its device knows it (the number, and the
/// highest bit for the direction towards the host), from its index in a
/// device context.
pub fn endpoint_address(index: u8) -> u8 {
    (index >> 1) | if is_to_host(index) { 0x80 } else { 0 }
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
    IsochronousOut = 1,
    BulkOut = 2,
    InterruptOut = 3,
    Control = 4,
    IsochronousIn = 5,
    BulkIn = 6,
    InterruptIn = 7,
}

impl EndpointKind {
    /// Whether a packet that gets lost stays lost, because the next one is due.
    pub fn is_isochronous(self) -> bool {
        matches!(self, EndpointKind::IsochronousOut | EndpointKind::IsochronousIn)
    }

    /// Whether the endpoint has its turn in fixed periods, whatever else there is
    /// to do on the bus.
    pub fn is_periodic(self) -> bool {
        self.is_isochronous() || matches!(self, EndpointKind::InterruptOut | EndpointKind::InterruptIn)
    }
}

/// What an endpoint context says about an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndpointSetup {
    pub kind: EndpointKind,
    /// Largest packet in bytes.
    pub max_packet: u16,
    /// Packets beyond the first that go over in one burst.
    pub max_burst: u8,
    /// Bursts beyond the first in a period of an isochronous endpoint of USB 3.
    /// Zero for a controller that counts for itself
    /// ([`super::Capabilities::counts_bursts`]).
    pub extra_bursts: u8,
    /// The polling period as a power of two, in units of 125 microseconds.
    pub interval: u8,
    /// Address of the first TRB of the transfer ring. The ring is new, so
    /// its cycle bit starts at 1.
    pub ring: u64,
    /// The usual length of a transfer, a hint for the controller.
    pub average_length: u16,
    /// The most bytes a periodic endpoint moves in one period. The controller
    /// sets aside room for that many on the bus.
    pub period_bytes: u16,
}

/// Builds an endpoint context.
pub fn endpoint_context(setup: &EndpointSetup) -> [u32; CONTEXT_WORDS] {
    let mut words = [0; CONTEXT_WORDS];
    words[0] = (setup.extra_bursts as u32 & 0x3) << 8 | (setup.interval as u32) << 16;
    // Three attempts before a transfer counts as failed. An isochronous packet
    // has only one: the period is over then.
    let attempts = if setup.kind.is_isochronous() { 0 } else { 3 };
    words[1] =
        attempts << 1 | (setup.kind as u32) << 3 | (setup.max_burst as u32) << 8 | (setup.max_packet as u32) << 16;
    words[2] = (setup.ring as u32 & !0xF) | 1;
    words[3] = (setup.ring >> 32) as u32;
    let payload = if setup.kind.is_periodic() { setup.period_bytes } else { 0 };
    words[4] = setup.average_length as u32 | (payload as u32) << 16;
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

/// The same for an isochronous endpoint, whose descriptor holds an exponent plus
/// one at every speed: of milliseconds at full speed, of units of 125
/// microseconds above that.
pub fn isochronous_interval(speed: Speed, interval: u8) -> u8 {
    let exponent = interval.clamp(1, 16) - 1;
    match speed {
        Speed::Low | Speed::Full => exponent + 3,
        Speed::High | Speed::Super => exponent,
    }
}

/// The polling period, in microseconds, that an exponent of
/// [`interrupt_interval`] stands for.
pub fn interval_microseconds(interval: u8) -> u32 {
    125 << interval.min(16)
}

#[cfg(test)]
mod tests {
    use super::super::speed_id;
    use super::*;

    #[test]
    fn contexts() {
        assert_eq!(endpoint_index(0, true), CONTROL_ENDPOINT);
        assert_eq!(endpoint_index(1, true), 3);
        assert_eq!(endpoint_index(2, false), 4);
        assert_eq!(endpoint_index(15, true), 31);
        assert_eq!(endpoint_address(3), 0x81);
        assert_eq!(endpoint_address(4), 0x02);
        assert_eq!(endpoint_address(31), 0x8F);
        assert!(is_to_host(3) && !is_to_host(4));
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
            extra_bursts: 0,
            interval: 0,
            ring: 0x1_2345_6000,
            average_length: 8,
            period_bytes: 0,
        });
        assert_eq!(control, [0, 3 << 1 | 4 << 3 | 64 << 16, 0x2345_6001, 1, 8, 0, 0, 0]);
        let interrupt = EndpointSetup {
            kind: EndpointKind::InterruptIn,
            max_packet: 8,
            max_burst: 0,
            extra_bursts: 0,
            interval: 6,
            ring: 0x7000,
            average_length: 8,
            period_bytes: 8,
        };
        assert_eq!(endpoint_context(&interrupt), [6 << 16, 3 << 1 | 7 << 3 | 8 << 16, 0x7001, 0, 8 | 8 << 16, 0, 0, 0]);
        let out = EndpointSetup { kind: EndpointKind::InterruptOut, ..interrupt };
        assert_eq!(endpoint_context(&out)[1], 3 << 1 | 3 << 3 | 8 << 16);
        let bulk = endpoint_context(&EndpointSetup {
            kind: EndpointKind::BulkIn,
            max_packet: 1024,
            max_burst: 15,
            extra_bursts: 0,
            interval: 0,
            ring: 0x9000,
            average_length: 3072,
            // Which means nothing here.
            period_bytes: 100,
        });
        assert_eq!(bulk[1], 3 << 1 | 6 << 3 | 15 << 8 | 1024 << 16);
        assert_eq!(bulk[4], 3072);
        assert_eq!(endpoint_state(0x0001_0002), endpoint_state::HALTED);

        // The sound of a headset at full speed: no second attempt.
        let sound = EndpointSetup {
            kind: EndpointKind::IsochronousOut,
            max_packet: 192,
            max_burst: 0,
            extra_bursts: 0,
            interval: 3,
            ring: 0xA000,
            average_length: 192,
            period_bytes: 192,
        };
        assert_eq!(endpoint_context(&sound), [3 << 16, 1 << 3 | 192 << 16, 0xA001, 0, 192 | 192 << 16, 0, 0, 0]);
        // A camera of USB 3 with three bursts of sixteen packets in a period.
        let camera = EndpointSetup {
            kind: EndpointKind::IsochronousIn,
            max_packet: 1024,
            max_burst: 15,
            extra_bursts: 2,
            interval: 0,
            ring: 0xB000,
            average_length: 48 * 1024,
            period_bytes: 48 * 1024,
        };
        let words = endpoint_context(&camera);
        assert_eq!(words[..2], [2 << 8, 5 << 3 | 15 << 8 | 1024 << 16]);
        assert_eq!(words[4], 0xC000_C000);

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
        // Isochronous: an exponent at every speed.
        assert_eq!(isochronous_interval(Speed::Full, 1), 3);
        assert_eq!(isochronous_interval(Speed::Full, 4), 6);
        assert_eq!(isochronous_interval(Speed::High, 1), 0);
        assert_eq!(isochronous_interval(Speed::High, 4), 3);
        assert_eq!(isochronous_interval(Speed::Super, 200), 15);
        assert_eq!(isochronous_interval(Speed::Full, 0), 3);
        assert_eq!(interval_microseconds(3), 1000);
        assert_eq!(interval_microseconds(10), 128_000);
    }
}
