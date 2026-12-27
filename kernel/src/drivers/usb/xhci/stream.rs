//! Streams: endpoints on which many packets are under way at a time.
//!
//! Sound and video have a turn on the bus every millisecond, or more often, and
//! what is not there by then is lost. A network adapter gets frames when they
//! come, not when the driver asks for them. For both, the packets are handed to
//! the controller long before their turn, and the driver is told as they are
//! done with.
//!
//! A [`Stream`] belongs to the driver of the device. Its memory belongs to the
//! endpoint, together with the ring: what a controller may still write to is
//! only given back once it has stopped, or has given up the whole device. Which
//! packet is where is kept by [`Packets`], which is tested on the host.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_kcore::xhci::{self as layout, BcdVersion, Bursts, EndpointKind, Packet, Packets, StreamCounters, Trb, completion};

use crate::mm::dma::DmaBuffer;

use super::{DeviceId, Endpoint, UsbError, restore_endpoint, with_host};

/// How many packets a stream may have. There is room for a few more in a ring.
const PACKETS: core::ops::RangeInclusive<u16> = 8..=240;
/// The controller interrupts after this many isochronous packets, or after a
/// quarter of all if that is less.
const PACKETS_PER_INTERRUPT: u16 = 8;

/// What a stream is to be like.
#[derive(Debug, Clone, Copy)]
pub struct StreamSpec {
    /// The endpoint, as [`EndpointSpec::index`](super::EndpointSpec::index) names
    /// it. An isochronous one, or a bulk endpoint that sends to the computer.
    pub endpoint: u8,
    /// How many packets can be under way at a time: 8 to 240. If the controller
    /// cannot interrupt, it is only looked at every ten milliseconds, so packets
    /// for less than twenty are not enough.
    pub packets: u16,
    /// The most bytes in one. For an isochronous endpoint that is what it moves in
    /// one of its periods. For a bulk endpoint it is a transfer that ends as soon
    /// as the device sends less than a full packet of the bus, and has to be a
    /// multiple of that.
    pub packet_bytes: u16,
}

/// Is told how many packets are done with, and gets the number that was given to
/// [`Stream::open`]. None are if there was nothing to send, and when the device or
/// the controller is gone: then the next [`Stream::push`] or [`Stream::pop`] says
/// so.
///
/// It is called while the controllers are locked, with interrupts masked. So it has
/// to be short, and must not ask a controller for anything, which goes for the
/// stream too: it can raise a signal or wake a task.
pub type StreamHandler = fn(context: usize, packets: u16);

/// The counters of a stream, where its owner can read them even if there is no
/// device any more.
#[derive(Default)]
struct Counted {
    moved: AtomicU64,
    missed: AtomicU64,
    empty: AtomicU64,
    failed: AtomicU64,
}

impl Counted {
    fn put(&self, counters: StreamCounters) {
        self.moved.store(counters.moved, Ordering::Relaxed);
        self.missed.store(counters.missed, Ordering::Relaxed);
        self.empty.store(counters.empty, Ordering::Relaxed);
        self.failed.store(counters.failed, Ordering::Relaxed);
    }

    fn get(&self) -> StreamCounters {
        StreamCounters {
            moved: self.moved.load(Ordering::Relaxed),
            missed: self.missed.load(Ordering::Relaxed),
            empty: self.empty.load(Ordering::Relaxed),
            failed: self.failed.load(Ordering::Relaxed),
        }
    }
}

/// What an endpoint has if there is a stream on it.
pub(super) struct Queue {
    packets: Packets<Vec<Packet>>,
    /// The places of the packets, one behind the other. Each lies at a multiple of
    /// its size, so none crosses a boundary of 64 KiB.
    memory: DmaBuffer,
    place_bytes: usize,
    packet_bytes: u16,
    /// Every which isochronous packet has the controller interrupt, and how many
    /// were handed over.
    told_every: u16,
    handed_over: u16,
    /// Whether the controller may work on it.
    running: bool,
    /// Set when a transfer of a bulk endpoint has failed. The endpoint has halted,
    /// and has to be put back into use.
    halted: bool,
    counted: Arc<Counted>,
    /// Whom to tell. `None` once nobody wants to know any more.
    handler: Option<(StreamHandler, usize)>,
}

impl Queue {
    /// Takes an event of the endpoint: the completion code, what is left of the
    /// TRB, and which TRB it was.
    pub(super) fn settle(&mut self, kind: EndpointKind, code: u8, residual: u32, pointer: u64) {
        let before = self.packets.counters();
        let settled = self.packets.settle(code, residual, pointer);
        let after = self.packets.counters();
        self.counted.put(after);
        if settled.failure.is_some() && !kind.is_isochronous() {
            self.halted = true;
        }
        if after != before {
            self.tell(settled.done);
        }
    }

    pub(super) fn tell(&self, packets: u16) {
        if let Some((handler, context)) = self.handler {
            handler(context, packets);
        }
    }

    /// The controller has stopped working on the endpoint, whose ring is empty.
    pub(super) fn has_stopped(&mut self) {
        self.packets.forget_under_way();
        self.running = false;
        self.halted = false;
    }

    pub(super) fn abandon(&mut self) {
        self.memory.abandon();
    }

    fn offset_of(&self, place: usize) -> usize {
        place * self.place_bytes
    }

    /// Whether what is handed over now is worth a look of the controller.
    fn is_working(&self) -> bool {
        self.running && !self.halted
    }
}

impl Endpoint {
    fn queue_of_stream(&mut self) -> Result<&mut Queue, UsbError> {
        self.stream.as_deref_mut().ok_or(UsbError::Misuse)
    }

    /// Hands the free place `place` over as the next packet of the stream, for
    /// `length` bytes, to a controller of this version.
    fn hand_over_packet(&mut self, place: usize, length: u16, version: BcdVersion) -> Result<(), UsbError> {
        let (is_isochronous, max_packet, max_burst) = (self.kind.is_isochronous(), self.max_packet, self.max_burst);
        let queue = self.queue_of_stream()?;
        let buffer = queue.memory.phys() + queue.offset_of(place) as u64;
        let length = length as u32;
        let trb = if !is_isochronous {
            Trb::normal(buffer, length)
        } else if version.is_before_1_0() {
            // These know neither the bursts nor that they are to be quiet.
            Trb::isochronous(buffer, length, Bursts::default(), false)
        } else {
            queue.handed_over = (queue.handed_over + 1) % queue.told_every;
            Trb::isochronous(buffer, length, Bursts::of(length, max_packet, max_burst), queue.handed_over != 0)
        };
        let pointer = self.ring.push(trb);
        self.queue_of_stream()?.packets.sent(pointer, length);
        Ok(())
    }

    /// Has the controller fill all places that are free, if the device is the one
    /// who sends. Returns whether the controller has something new to do.
    fn hand_over_free_places(&mut self, version: BcdVersion) -> Result<bool, UsbError> {
        let mut any = false;
        if !layout::is_to_host(self.index) {
            return Ok(any);
        }
        while let queue = self.queue_of_stream()?
            && queue.is_working()
            && let Some(place) = queue.packets.free_place()
        {
            let length = queue.packet_bytes;
            self.hand_over_packet(place, length, version)?;
            any = true;
        }
        Ok(any)
    }
}

/// Lets `work` do something with an endpoint, and tells the controller that there is
/// something new for it there if the second value it returns says so.
fn with_endpoint<R>(
    device: DeviceId,
    index: u8,
    work: impl FnOnce(&mut Endpoint, BcdVersion) -> Result<(R, bool), UsbError>,
) -> Result<R, UsbError> {
    with_host(device.host, |host| {
        let version = host.capabilities.version;
        let endpoint = host.slot(device)?.endpoint(index)?;
        if endpoint.broken {
            return Err(UsbError::Endpoint);
        }
        let (result, has_new) = work(endpoint, version)?;
        if has_new {
            host.ring_doorbell(device.slot, index);
        }
        Ok(result)
    })
}

/// A stream on an endpoint of a device. There is one at a time on an endpoint,
/// which cannot be used for anything else meanwhile. When it is dropped, the
/// controller stops there, and packets that are under way are lost.
///
/// If one of its methods returns an error, the device or the controller is gone, or
/// is not to be worked with any more.
pub struct Stream {
    device: DeviceId,
    endpoint: u8,
    counted: Arc<Counted>,
}

impl Stream {
    /// Prepares a stream on an endpoint of a device. The interface has to be in the
    /// setting that has the endpoint. Nothing moves until [`Stream::start`].
    pub fn open(device: DeviceId, spec: &StreamSpec, handler: StreamHandler, context: usize) -> Result<Self, UsbError> {
        if !PACKETS.contains(&spec.packets) || spec.packet_bytes == 0 {
            return Err(UsbError::Misuse);
        }
        let places = vec![Packet::default(); spec.packets as usize];
        let place_bytes = (spec.packet_bytes as usize).next_power_of_two();
        let counted = Arc::new(Counted::default());
        let queue = Box::new(Queue {
            memory: DmaBuffer::aligned(places.len() * place_bytes, place_bytes).ok_or(UsbError::OutOfMemory)?,
            packets: Packets::new(places, layout::is_to_host(spec.endpoint)),
            place_bytes,
            packet_bytes: spec.packet_bytes,
            told_every: (spec.packets / 4).min(PACKETS_PER_INTERRUPT),
            handed_over: 0,
            running: false,
            halted: false,
            counted: counted.clone(),
            handler: Some((handler, context)),
        });
        with_endpoint(device, spec.endpoint, |endpoint, _| {
            let fits = match endpoint.kind {
                EndpointKind::IsochronousOut | EndpointKind::IsochronousIn => spec.packet_bytes <= endpoint.period_bytes,
                EndpointKind::BulkIn => spec.packet_bytes.is_multiple_of(endpoint.max_packet.max(1)),
                _ => false,
            };
            if !fits || endpoint.is_busy() {
                return Err(UsbError::Misuse);
            }
            endpoint.stream = Some(queue);
            Ok(((), false))
        })?;
        Ok(Self {
            device,
            endpoint: spec.endpoint,
            counted,
        })
    }

    fn with_endpoint<R>(&self, work: impl FnOnce(&mut Endpoint, BcdVersion) -> Result<(R, bool), UsbError>) -> Result<R, UsbError> {
        with_endpoint(self.device, self.endpoint, work)
    }

    /// Lets the packets move: those that were put into it, or all that the device
    /// sends from now on. If a transfer of a bulk endpoint has failed, this is also
    /// what makes it go on; what has arrived before can still be read.
    pub fn start(&mut self) -> Result<(), UsbError> {
        if self.with_endpoint(|endpoint, _| Ok((endpoint.queue_of_stream()?.halted, false)))? {
            restore_endpoint(self.device, self.endpoint)?;
        }
        self.with_endpoint(|endpoint, version| {
            endpoint.queue_of_stream()?.running = true;
            endpoint.hand_over_free_places(version)?;
            Ok(((), true))
        })
    }

    /// Lets nothing move any more, until [`Stream::start`]. What was to be sent and
    /// has not been is forgotten; what has arrived can still be read.
    pub fn stop(&mut self) -> Result<(), UsbError> {
        restore_endpoint(self.device, self.endpoint)
    }

    /// Puts one packet at the end of those that are to be sent. If all places are
    /// taken it does nothing and returns `false`.
    pub fn push(&mut self, bytes: &[u8]) -> Result<bool, UsbError> {
        let length = u16::try_from(bytes.len()).map_err(|_| UsbError::Misuse)?;
        Ok(self.push_all(bytes, &[length])? == 1)
    }

    /// Puts packets at the end of those that are to be sent, as many as there are places
    /// for, and returns how many. They lie in `bytes` one behind the other, and `lengths`
    /// says how long each of them is. A fast stream has eight in a millisecond, and the
    /// controller is asked for once for all of them.
    pub fn push_all(&mut self, mut bytes: &[u8], lengths: &[u16]) -> Result<usize, UsbError> {
        self.with_endpoint(|endpoint, version| {
            if endpoint.kind != EndpointKind::IsochronousOut {
                return Err(UsbError::Misuse);
            }
            let is_working = endpoint.queue_of_stream()?.is_working();
            let mut pushed = 0;
            for &length in lengths {
                let queue = endpoint.queue_of_stream()?;
                let Some((packet, rest)) = bytes.split_at_checked(length.into()).filter(|_| length <= queue.packet_bytes)
                else {
                    return Err(UsbError::Misuse);
                };
                let Some(place) = queue.packets.free_place() else {
                    break;
                };
                queue.memory.write(queue.offset_of(place), packet);
                endpoint.hand_over_packet(place, length, version)?;
                bytes = rest;
                pushed += 1;
            }
            Ok((pushed, is_working && pushed > 0))
        })
    }

    /// Copies the next packet that has arrived into `buffer`, as far as there is
    /// room, and gives its place back. `None` if there is none yet. The value is its
    /// length, or why it has not got through: then an isochronous stream goes on by
    /// itself, and any other with the next [`Stream::start`]. Where something had come
    /// for which all places were taken there is such an error as well, in front of the
    /// packet that came next.
    pub fn pop(&mut self, buffer: &mut [u8]) -> Result<Option<Result<usize, UsbError>>, UsbError> {
        self.with_endpoint(|endpoint, version| {
            let queue = endpoint.queue_of_stream()?;
            if queue.packets.take_gap() {
                return Ok((Some(Err(UsbError::Transfer(completion::RING_OVERRUN))), false));
            }
            let Some((place, result)) = queue.packets.take() else {
                return Ok((None, false));
            };
            let result = result.map_err(UsbError::of_transfer).map(|length| {
                let length = length.min(buffer.len());
                queue.memory.read(queue.offset_of(place), &mut buffer[..length]);
                length
            });
            let has_new = endpoint.hand_over_free_places(version)?;
            Ok((Some(result), has_new))
        })
    }

    /// How many packets wait: to be sent, or to be read.
    pub fn queued(&self) -> Result<u16, UsbError> {
        self.with_endpoint(|endpoint, _| Ok((endpoint.queue_of_stream()?.packets.waiting(), false)))
    }

    /// What has become of the packets since the stream was opened. They are there
    /// after the device is gone as well.
    pub fn counters(&self) -> StreamCounters {
        self.counted.get()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // Whoever is told may be gone in a moment. That goes for a device that was
        // pulled out too, about which the driver is told nothing else any more.
        crate::drivers::usb::poll(|hosts| {
            let slot = hosts.get_mut(self.device.host as usize)?.slots.get_mut(self.device.slot as usize)?.as_mut()?;
            let endpoint = slot.endpoints.iter_mut().find(|endpoint| endpoint.index == self.endpoint)?;
            if slot.serial == self.device.serial {
                endpoint.stream.as_mut()?.handler = None;
            }
            Some(())
        });
        let _ = self.stop();
        // If that did not work, the controller may still write to the memory, which
        // shares what becomes of the device then.
        let _queue = self.with_endpoint(|endpoint, _| Ok((endpoint.stream.take(), false)));
    }
}
