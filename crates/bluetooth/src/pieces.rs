//! Packets that arrive in pieces.

use alloc::vec::Vec;

use zeroize::{Zeroize, Zeroizing};

/// What is there of a packet is thrown away if nothing more of it has come in
/// this time, in milliseconds. An adapter sends the pieces of a packet one
/// right after the other.
const PATIENCE_MS: u64 = 1000;
/// Room for the longest packet, and for what comes behind it.
const ROOM: usize = 2048;

/// Where the length of a packet stands. The header ends with it, and it does not
/// count the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Header {
    /// An event: its number, and a length of one byte.
    Event,
    /// Data: the number of the connection, and a length of two bytes.
    Data,
}

impl Header {
    /// How long the packet is that begins with `bytes`; `None` if that is not to
    /// be seen yet.
    fn length(self, bytes: &[u8]) -> Option<usize> {
        match self {
            Self::Event => bytes.get(1).map(|&length| 2 + usize::from(length)),
            Self::Data => bytes.get(2..4).map(|length| 4 + usize::from(u16::from_le_bytes([length[0], length[1]]))),
        }
    }
}

/// Puts packets together. USB carries them in portions of 16 or 64 bytes, and
/// not every adapter ends a packet where a transfer ends, so only the length in
/// a packet says where it ends.
///
/// What is typed on a keyboard passes here, and the key of a device when it is made. So what
/// was handed on is written over.
#[derive(Debug)]
pub(crate) struct Pieces {
    header: Header,
    bytes: Vec<u8>,
    /// How many of them were taken out already.
    taken: usize,
    /// When the last piece came.
    at: u64,
}

impl Pieces {
    pub(crate) fn new(header: Header) -> Self {
        Self {
            header,
            bytes: Vec::with_capacity(ROOM),
            taken: 0,
            at: 0,
        }
    }

    pub(crate) fn add(&mut self, piece: &[u8], now: u64) {
        if now.saturating_sub(self.at) > PATIENCE_MS {
            self.clear();
        }
        self.at = now;
        self.bytes.drain(..self.taken);
        self.taken = 0;
        self.bytes.extend_from_slice(piece);
    }

    /// The next packet that is there whole.
    pub(crate) fn next(&mut self) -> Option<Zeroizing<Vec<u8>>> {
        let rest = &self.bytes[self.taken..];
        let packet = Zeroizing::new(rest.get(..self.header.length(rest)?)?.to_vec());
        self.taken += packet.len();
        if self.taken == self.bytes.len() {
            self.clear();
        }
        Some(packet)
    }

    pub(crate) fn clear(&mut self) {
        // All of its room, also where nothing is any more.
        self.bytes.zeroize();
        self.taken = 0;
    }
}
