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
use crate::describe::{Bulk, Form};

/// The bits of the second byte.
const PICTURE: u8 = 0x01;
const END: u8 = 0x02;
const MISTAKE: u8 = 0x40;

/// How a photograph begins, and how it ends.
const PHOTOGRAPH: [u8; 2] = [0xFF, 0xD8];
pub(crate) const PHOTOGRAPH_ENDS: [u8; 2] = [0xFF, 0xD9];

/// Puts the pictures of a camera together.
pub struct Assembler {
    /// The most bytes of a picture, and whether it has to have exactly as many.
    most: usize,
    is_exact: bool,
    /// Whether there was a photograph with the mark at its end. There are cameras that leave it out; from any
    /// other one a photograph without it has lost its last packets.
    has_ends: bool,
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
            has_ends: false,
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
            && if self.is_exact { self.bytes.len() == self.most } else { self.is_photograph() };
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

    /// Whether what has come is a photograph from its beginning to its end.
    fn is_photograph(&mut self) -> bool {
        let ends = has_end(&self.bytes);
        self.has_ends |= ends;
        self.bytes.starts_with(&PHOTOGRAPH) && ends == self.has_ends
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

/// Whether a photograph has the mark at its end. There may be something behind it with which the camera fills
/// up its packets.
pub(crate) fn has_end(photograph: &[u8]) -> bool {
    photograph.windows(2).rev().any(|two| two == PHOTOGRAPH_ENDS)
}

/// Where the packets of a camera with a bulk endpoint end. They are longer than those of the bus, of
/// which each is made up, and longer than what is read at once. One that is not full ends with a packet of the
/// bus that is not full either, so most of them end without anybody having to know how long they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pieces {
    bulk: Bulk,
    /// The most bytes of a packet of the camera.
    most: usize,
    /// How much has come of the one that has begun.
    come: usize,
}

impl Pieces {
    /// `most` is what the camera says that its packets have at the most.
    pub fn new(bulk: Bulk, most: usize) -> Self {
        Self { bulk, most: most.max(1), come: 0 }
    }

    /// The address of the endpoint.
    pub fn endpoint(&self) -> u8 {
        self.bulk.endpoint
    }

    /// The most bytes of a packet of the bus.
    fn packet_bytes(&self) -> usize {
        usize::from(self.bulk.packet_bytes).max(1)
    }

    /// How many bytes to read next, if there is room for so many. It is always a multiple of the packets of
    /// the bus, because the device may send a whole one; so there has to be room for one.
    pub fn to_read(&self, room: usize) -> usize {
        let most = room - room % self.packet_bytes();
        // At the end of one the camera has nothing more to say, and what comes next is another one.
        (self.most - self.come).min(most).next_multiple_of(self.packet_bytes())
    }

    /// `asked` bytes were to be read, and `count` have come. `was_in_time` says whether the time for it was
    /// not over by then: if it was, what comes next still belongs to this one. Returns whether a packet of
    /// the camera ends here.
    pub fn have_come(&mut self, asked: usize, count: usize, was_in_time: bool) -> bool {
        self.come = self.come.saturating_add(count);
        let is_short = count < asked && (was_in_time || !count.is_multiple_of(self.packet_bytes()));
        let is_over = is_short || self.come >= self.most;
        if is_over {
            self.come = 0;
        }
        is_over
    }
}

/// Takes a packet apart: the bits, and the bytes of the picture. `None` if it cannot be one.
fn split(packet: &[u8]) -> Option<(u8, &[u8])> {
    let &[length @ 2..=u8::MAX, about, ..] = packet else {
        return None;
    };
    Some((about, packet.get(usize::from(length)..)?))
}
