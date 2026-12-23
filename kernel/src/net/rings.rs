//! The two rings of descriptors that an adapter and its driver hand frames
//! over with, and the buffers the descriptors name.
//!
//! Each ring has 64 descriptors, each with a buffer of 2048 bytes of its
//! own, so that a frame is always whole in one buffer. What a descriptor
//! looks like is said by its form ([`Descriptors`], tested in kcore); which
//! registers the adapter has for its rings is the driver's affair.

use core::marker::PhantomData;

use duffos_kcore::adapter::{self, DESCRIPTOR_BYTES, Descriptor, Descriptors, MAX_FRAME, MIN_FRAME};
use duffos_net::Counters;

use super::adapter::{Peek, StartError};
use crate::mm::dma::DmaBuffer;

/// Descriptors in each ring.
pub const RING: usize = 64;
/// The length of a ring in bytes.
pub const RING_BYTES: usize = RING * DESCRIPTOR_BYTES;
/// The size of the buffer of one descriptor.
const BUFFER_BYTES: usize = 2048;

/// The rings of one adapter, whose descriptors have the form `D`.
pub struct Rings<D> {
    rx_ring: DmaBuffer,
    rx_buffers: DmaBuffer,
    /// The descriptor the adapter fills next.
    rx_next: usize,
    tx_ring: DmaBuffer,
    tx_buffers: DmaBuffer,
    /// The descriptor the next frame goes into.
    tx_next: usize,
    /// What went through the rings. A driver adds what its adapter had no
    /// room for.
    pub counters: Counters,
    /// The least bytes a frame is sent with; a shorter one is filled up with
    /// zeros. A driver changes it if its adapter needs more than the cable.
    pub shortest: usize,
    form: PhantomData<D>,
}

/// The offset of a descriptor in its ring.
const fn descriptor_at(index: usize) -> usize {
    index * DESCRIPTOR_BYTES
}

/// The offset of a buffer among the buffers of a ring.
const fn buffer_at(index: usize) -> usize {
    index * BUFFER_BYTES
}

fn descriptor(ring: &mut DmaBuffer, index: usize) -> Descriptor {
    let mut descriptor = [0u8; DESCRIPTOR_BYTES];
    ring.read(descriptor_at(index), &mut descriptor);
    descriptor
}

/// Writes a descriptor into its place. The first word goes in last, and in
/// one piece: some adapters look for work in the ring by themselves, and take
/// a descriptor as soon as a bit in that word says that it is theirs.
fn put<D: Descriptors>(ring: &mut DmaBuffer, index: usize, descriptor: Descriptor) {
    let [a, b, c, d, rest @ ..] = adapter::placed::<D>(descriptor, index, RING);
    let at = descriptor_at(index);
    ring.write(at + DESCRIPTOR_BYTES - rest.len(), &rest);
    ring.write_word(at, u32::from_le_bytes([a, b, c, d]));
}

impl<D: Descriptors> Rings<D> {
    /// Two rings in which nothing has happened yet: every receive descriptor
    /// names its buffer, and every transmit descriptor is free.
    pub fn new() -> Result<Self, StartError> {
        let memory = |bytes| DmaBuffer::new(bytes).ok_or(StartError::NoMemory);
        let mut rx_ring = memory(RING_BYTES)?;
        let rx_buffers = memory(RING * BUFFER_BYTES)?;
        let mut tx_ring = memory(RING_BYTES)?;
        let tx_buffers = memory(RING * BUFFER_BYTES)?;
        for index in 0..RING {
            let buffer = rx_buffers.phys() + buffer_at(index) as u64;
            put::<D>(&mut rx_ring, index, D::empty(buffer));
            put::<D>(&mut tx_ring, index, D::idle());
        }
        Ok(Self {
            rx_ring,
            rx_buffers,
            rx_next: 0,
            tx_ring,
            tx_buffers,
            tx_next: 0,
            counters: Counters::default(),
            shortest: MIN_FRAME,
            form: PhantomData,
        })
    }

    /// Where the receive ring is, for the adapter.
    pub fn receive_address(&self) -> u64 {
        self.rx_ring.phys()
    }

    /// Where the transmit ring is, for the adapter.
    pub fn transmit_address(&self) -> u64 {
        self.tx_ring.phys()
    }

    /// Takes the next frame that came in, if there is one: copies it into
    /// `frame` and returns its length. `give_back` tells the adapter that
    /// the descriptor with this number is empty again, and the adapter's to
    /// fill.
    pub fn receive(&mut self, frame: &mut [u8], mut give_back: impl FnMut(usize)) -> Option<usize> {
        loop {
            let index = self.rx_next;
            let received = adapter::take::<D>(|| descriptor(&mut self.rx_ring, index))?;
            let usable = received.whole && !received.damaged && received.length <= frame.len().min(BUFFER_BYTES);
            if usable {
                self.rx_buffers.read(buffer_at(index), &mut frame[..received.length]);
            }
            let buffer = self.rx_buffers.phys() + buffer_at(index) as u64;
            put::<D>(&mut self.rx_ring, index, D::empty(buffer));
            give_back(index);
            self.rx_next = (index + 1) % RING;
            if usable {
                self.counters.received_frames += 1;
                self.counters.received_bytes += received.length as u64;
                return Some(received.length);
            }
            self.counters.dropped += 1;
        }
    }

    /// Whether there is room for a frame. One descriptor always stays free,
    /// so that the adapter does not take a full ring for an empty one.
    pub fn can_transmit(&mut self) -> bool {
        adapter::has_room::<D>(RING, self.tx_next, |index| descriptor(&mut self.tx_ring, index))
    }

    /// Puts a frame into the transmit ring. Returns the number of the first
    /// descriptor after it, which the adapter has to be told; `None` if there
    /// is no room, or the frame is too long.
    pub fn transmit(&mut self, frame: &[u8]) -> Option<usize> {
        if frame.len() > MAX_FRAME || !self.can_transmit() {
            self.counters.dropped += 1;
            return None;
        }
        let index = self.tx_next;
        let length = frame.len().max(self.shortest);
        self.tx_buffers.write(buffer_at(index), frame);
        if frame.len() < length {
            self.tx_buffers.clear(buffer_at(index) + frame.len(), length - frame.len());
        }
        let buffer = self.tx_buffers.phys() + buffer_at(index) as u64;
        put::<D>(&mut self.tx_ring, index, D::frame(buffer, length));
        self.tx_next = (index + 1) % RING;
        self.counters.sent_frames += 1;
        self.counters.sent_bytes += frame.len() as u64;
        Some(self.tx_next)
    }

    /// Puts a descriptor that the driver has made itself into the place for the
    /// next frame, which is always free. Returns the number of the first one
    /// after it.
    pub fn put_by_hand(&mut self, descriptor: Descriptor) -> usize {
        put::<D>(&mut self.tx_ring, self.tx_next, descriptor);
        self.tx_next = (self.tx_next + 1) % RING;
        self.tx_next
    }

    /// Whether the last frame that was handed to the adapter is not out yet.
    pub fn is_sending(&mut self) -> bool {
        let last = (self.tx_next + RING - 1) % RING;
        !D::is_sent(&descriptor(&mut self.tx_ring, last))
    }

    /// Where the timer can see that a frame waits.
    pub fn peek(&self) -> Peek {
        Peek {
            address: self.rx_ring.phys() + (descriptor_at(self.rx_next) + D::MARK_OFFSET) as u64,
            mask: D::MARK,
            wanted: D::DONE,
        }
    }

    /// The adapter would not stop, and may still write to the rings: their
    /// memory is never handed out again.
    pub fn abandon(&mut self) {
        self.rx_ring.abandon();
        self.rx_buffers.abandon();
        self.tx_ring.abandon();
        self.tx_buffers.abandon();
    }
}
