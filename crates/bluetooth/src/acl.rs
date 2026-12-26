//! Data on a connection: how it is cut up for the adapter and put together
//! again.
//!
//! On a connection the two ends exchange frames, each for one of the channels
//! between them (see [`crate::l2cap`]). An adapter takes and hands over only so
//! many bytes at once, so a frame can come in several packets. The first one is
//! marked and has the length of the frame in it.

use alloc::vec::Vec;

use zeroize::Zeroize;

use crate::bytes::Reader;

/// The most bytes in a frame that is taken, without its header. It is what both
/// ends reckon with if none of them says anything else, and more than any
/// keyboard, mouse or answer to a question needs.
pub(crate) const MAX_FRAME_BYTES: usize = 672;
/// The length, and the number of the channel.
const FRAME_HEADER_BYTES: usize = 4;

/// The handle of a connection has 12 bits. The four above say what a packet is.
const HANDLE: u16 = 0x0FFF;
/// The packet goes on with a frame.
const CONTINUES: u16 = 1;
/// It begins one, as the adapter says it and as it is told: a frame that the
/// adapter may give up if it cannot get rid of it in time, which it never does
/// unless it is told what that time is.
const BEGINS: u16 = 2;

/// A packet that the adapter has handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Packet<'a> {
    pub(crate) handle: u16,
    begins: bool,
    bytes: &'a [u8],
}

/// Reads a packet. `None` if it is none, or if it is meant for several devices:
/// this computer never belongs to such a group.
pub(crate) fn read(packet: &[u8]) -> Option<Packet<'_>> {
    let mut reader = Reader::new(packet);
    let first = reader.number()?;
    let length = reader.number()?;
    let bytes = reader.take(length.into())?;
    let (mark, group) = (first >> 12 & 3, first >> 14);
    (group == 0).then_some(Packet {
        handle: first & HANDLE,
        begins: mark != CONTINUES,
        bytes,
    })
}

/// Cuts a frame into packets of at most `size` bytes, without their headers.
pub(crate) fn packets(handle: u16, channel: u16, content: &[u8], size: usize) -> impl Iterator<Item = Vec<u8>> {
    // Nothing that is sent here is longer than a device has said it takes, which
    // is a number of 16 bits.
    let frame = [&(content.len() as u16).to_le_bytes()[..], &channel.to_le_bytes(), content].concat();
    let pieces: Vec<Vec<u8>> = frame
        .chunks(size.max(1))
        .enumerate()
        .map(|(index, piece)| {
            let mark = if index == 0 { BEGINS } else { CONTINUES };
            let first = handle & HANDLE | mark << 12;
            [&first.to_le_bytes()[..], &(piece.len() as u16).to_le_bytes(), piece].concat()
        })
        .collect();
    pieces.into_iter()
}

/// Puts the frames of one connection together.
#[derive(Debug, Default)]
pub(crate) struct Frames(Vec<u8>);

impl Frames {
    /// Takes the next packet. Gives the frame that it completes: the number of
    /// the channel, and what is in it.
    ///
    /// A frame that is longer than [`MAX_FRAME_BYTES`], or longer than it said,
    /// is passed over, and so is a packet that goes on with nothing.
    pub(crate) fn add(&mut self, packet: &Packet) -> Option<(u16, Vec<u8>)> {
        if packet.begins {
            self.0.clear();
        } else if self.0.is_empty() {
            return None;
        }
        self.0.extend_from_slice(packet.bytes);
        let mut reader = Reader::new(&self.0);
        let length = usize::from(reader.number()?);
        let channel = reader.number()?;
        let there = self.0.len() - FRAME_HEADER_BYTES;
        if length > MAX_FRAME_BYTES || there > length {
            self.0.clear();
            return None;
        }
        if there < length {
            return None;
        }
        let content = self.0.split_off(FRAME_HEADER_BYTES);
        // It may be what somebody has typed.
        self.0.zeroize();
        Some((channel, content))
    }
}
