//! Pictures out of packets.
//!
//! A packet begins with how long what it says about itself is, two bytes at least. The second is
//! made of bits. One changes from picture to picture, so that the packets of two are never mixed
//! up; one stands in the last packet of a picture; one says that the camera has made a mistake.
//! Behind that come the bytes of the picture.
//!
//! Packets get lost, and nothing sends them again. No packet says where in the picture its
//! bytes belong, so a picture that one of them is missing in is not shown: the rest of it would have
//! moved. It is counted. Not every camera sets the bit for the last packet, and some change
//! the other one at the wrong time, so a picture ends with either of them, whichever comes first.

use alloc::vec::Vec;

use crate::agree::Agreed;
use crate::describe::Form;

/// The bits of the second byte.
const PICTURE: u8 = 0x01;
const END: u8 = 0x02;
const MISTAKE: u8 = 0x40;

/// How a photograph begins.
const PHOTOGRAPH: [u8; 2] = [0xFF, 0xD8];

/// Puts the pictures of a camera together.
pub struct Assembler {
    /// The most bytes of a picture, and whether it has to have exactly as many.
    most: usize,
    is_exact: bool,
    /// The picture in the making, and the last one that was whole.
    bytes: Vec<u8>,
    whole: Vec<u8>,
    /// Whether anything of the one in the making has come.
    has_begun: bool,
    /// The bit of the picture in the making.
    bit: Option<bool>,
    /// Something of it is missing, or wrong.
    is_spoiled: bool,
    /// Whether what comes next goes on with a packet that has begun.
    is_inside: bool,
    /// Whether the last packet that has begun ends its picture.
    ends: bool,
    /// How many were whole, and how many were not.
    good: u64,
    bad: u64,
}

impl Assembler {
    pub fn new(agreed: &Agreed) -> Self {
        Self {
            most: agreed.picture_bytes,
            is_exact: agreed.mode.form != Form::Mjpeg,
            bytes: Vec::new(),
            whole: Vec::new(),
            has_begun: false,
            bit: None,
            is_spoiled: false,
            is_inside: false,
            ends: false,
            good: 0,
            bad: 0,
        }
    }

    /// Takes a packet. Returns whether there is a new picture.
    pub fn packet(&mut self, packet: &[u8]) -> bool {
        self.piece(packet, true)
    }

    /// Takes a piece of a packet, for those of a bulk endpoint, which can be longer than what is
    /// read at once. `is_last` says whether the packet ends with it. Returns whether there is a new
    /// picture.
    pub fn piece(&mut self, piece: &[u8], is_last: bool) -> bool {
        let mut is_new = false;
        if core::mem::replace(&mut self.is_inside, !is_last) {
            self.add(piece);
        } else if let Some((about, data)) = split(piece) {
            let bit = about & PICTURE != 0;
            if self.bit.is_some_and(|before| before != bit) && self.has_begun {
                is_new = self.finish();
            }
            if self.bit != Some(bit) {
                (self.bit, self.is_spoiled) = (Some(bit), false);
            }
            self.is_spoiled |= about & MISTAKE != 0;
            self.ends = about & END != 0;
            self.add(data);
        } else {
            // A camera that has nothing to send sends nothing at all, and that is as it should be.
            self.is_spoiled |= !piece.is_empty();
            self.ends = false;
        }
        if is_last && core::mem::take(&mut self.ends) && self.has_begun {
            is_new |= self.finish();
        }
        is_new
    }

    /// A packet was lost on the way.
    pub fn lost(&mut self) {
        self.is_spoiled = true;
        self.is_inside = false;
        self.ends = false;
    }

    fn add(&mut self, data: &[u8]) {
        self.has_begun |= !data.is_empty();
        if data.len() > self.most - self.bytes.len() || self.bytes.try_reserve(data.len()).is_err() {
            self.is_spoiled = true;
        }
        // Of a spoiled one nothing is needed any more but that it has begun.
        if !self.is_spoiled {
            self.bytes.extend_from_slice(data);
        }
    }

    /// The picture in the making is over. Returns whether it is a whole one.
    fn finish(&mut self) -> bool {
        let is_whole = !core::mem::take(&mut self.is_spoiled)
            && if self.is_exact { self.bytes.len() == self.most } else { self.bytes.starts_with(&PHOTOGRAPH) };
        if is_whole {
            core::mem::swap(&mut self.bytes, &mut self.whole);
            self.good += 1;
        } else {
            self.bad += 1;
        }
        self.bytes.clear();
        self.has_begun = false;
        is_whole
    }

    /// The last picture that was whole. Empty if there was none yet.
    pub fn picture(&self) -> &[u8] {
        &self.whole
    }

    /// How many pictures were whole, and how many were not. The first can be one that had begun
    /// before anybody listened.
    pub fn counts(&self) -> (u64, u64) {
        (self.good, self.bad)
    }
}

/// Takes a packet apart: the bits, and the bytes of the picture. `None` if it cannot be one.
fn split(packet: &[u8]) -> Option<(u8, &[u8])> {
    let &[length @ 2..=u8::MAX, about, ..] = packet else {
        return None;
    };
    Some((about, packet.get(usize::from(length)..)?))
}
