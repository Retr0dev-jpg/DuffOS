//! Agreeing with a camera on a picture.
//!
//! The computer proposes a form, a size and an interval ("probe"), and the camera answers with the
//! same block of numbers, filled in with what it makes of that: how many bytes a picture has
//! at the most, and how many it puts into a packet. If the computer sends that back
//! ("commit"), it is settled. The camera begins when its interface is put into a setting with
//! packets that are large enough, or, over a bulk endpoint, as soon as it is read.

use duffos_kcore::usb::Setup;

use crate::MOST_PIXELS;
use crate::describe::{Camera, Form, Mode, Setting};

/// The requests of the class, and what they are about, in the upper half of the value.
const SET_CUR: u8 = 0x01;
const GET_CUR: u8 = 0x81;
const PROBE: u16 = 0x0100;
const COMMIT: u16 = 0x0200;

/// The length of the block in the versions of the class, the newest first: each of them put
/// something behind what there was.
const LENGTHS: [(u16, usize); 3] = [(0x0150, 48), (0x0110, 34), (0, 26)];
const MOST_LENGTH: usize = 48;
/// Where the numbers are in the block.
const HINT: usize = 0;
const FORMAT: usize = 2;
const FRAME: usize = 3;
const INTERVAL: usize = 4;
const PICTURE_BYTES: usize = 18;
const PACKET_BYTES: usize = 22;
/// In the hint: the interval is what counts, and the camera may change the rest to keep it.
const KEEP_INTERVAL: u16 = 1;

/// A photograph is no longer than this: as many bytes as the largest picture would have with two for
/// each pixel. A camera that says how long its photographs are often says too little.
const MOST_PHOTOGRAPH: usize = MOST_PIXELS as usize * 2;
const LEAST_PHOTOGRAPH: usize = 64 * 1024;

/// Carries the requests to a camera.
pub trait Wire {
    /// Asks for something and returns how many bytes have come. `None` if it does not answer.
    fn ask(&mut self, setup: Setup, answer: &mut [u8]) -> Option<usize>;
    /// Tells it something, and returns whether it has taken it.
    fn tell(&mut self, setup: Setup, data: &[u8]) -> bool;
}

/// How the pictures come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// In packets at a steady pace, in this setting.
    Packets(Setting),
    /// Over the bulk endpoint with this address, in pieces of at most so many bytes.
    Bulk { endpoint: u8, piece_bytes: usize },
}

/// What was agreed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agreed {
    /// What the camera sends. Usually what it was asked for.
    pub mode: Mode,
    /// The time from one picture to the next, in 100 nanoseconds.
    pub interval: u32,
    /// The most bytes that a picture has. One in a form that is not packed has exactly as many.
    pub picture_bytes: usize,
    pub way: Way,
}

/// Why nothing was agreed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The camera did not take a request, or did not answer one.
    NoAnswer,
    /// It has no endpoint that the pictures could come from.
    NoWay,
}

fn put(block: &mut [u8], at: usize, number: &[u8]) {
    block[at..at + number.len()].copy_from_slice(number);
}

fn long(block: &[u8], at: usize) -> u32 {
    block[at..].first_chunk().map_or(0, |&number| u32::from_le_bytes(number))
}

/// Proposes the block and reads what the camera makes of it into the same place.
fn probe(wire: &mut dyn Wire, interface: u8, block: &mut [u8]) -> bool {
    let length = block.len() as u16;
    let mut answer = [0; MOST_LENGTH];
    let answer = &mut answer[..block.len()];
    if !wire.tell(Setup::class_interface(false, SET_CUR, PROBE, interface, length), block)
        || wire.ask(Setup::class_interface(true, GET_CUR, PROBE, interface, length), answer).is_none_or(|count| count < LENGTHS[2].1)
    {
        return false;
    }
    block.copy_from_slice(answer);
    true
}

/// Agrees with a camera on this mode. After that its interface has to be put into the setting that
/// [`Agreed::way`] names, if it names one.
pub fn agree(camera: &Camera, mode: &Mode, wire: &mut dyn Wire) -> Result<Agreed, Refusal> {
    if camera.settings.is_empty() && camera.bulk.is_none() {
        return Err(Refusal::NoWay);
    }
    let mut block = [0; MOST_LENGTH];
    // As long as its version says. There are cameras that say one and mean the one before.
    let fits = |&(version, _): &(u16, usize)| camera.version >= version;
    let lengths = LENGTHS.iter().filter(|length| fits(length)).chain(LENGTHS.iter().filter(|length| !fits(length)));
    let length = lengths
        .map(|&(_, length)| length)
        .find(|&length| {
            block = [0; MOST_LENGTH];
            put(&mut block, HINT, &KEEP_INTERVAL.to_le_bytes());
            put(&mut block, FORMAT, &[mode.format, mode.frame]);
            put(&mut block, INTERVAL, &mode.interval().to_le_bytes());
            probe(wire, camera.interface, &mut block[..length])
        })
        .ok_or(Refusal::NoAnswer)?;
    let block = &block[..length];
    if !wire.tell(Setup::class_interface(false, SET_CUR, COMMIT, camera.interface, length as u16), block) {
        return Err(Refusal::NoAnswer);
    }

    // It may have settled for something else. If that is nothing it has, it is not believed: what
    // comes shows whether it does as it was told.
    let known = |known: &&Mode| (known.format, known.frame) == (block[FORMAT], block[FRAME]);
    let mode = camera.modes.iter().find(known).unwrap_or(mode).clone();
    let interval = match long(block, INTERVAL) {
        0 => mode.interval(),
        interval => interval,
    };
    let picture_bytes = mode.form.bytes(mode.size).unwrap_or_else(|| {
        let said = long(block, PICTURE_BYTES).max(mode.most_bytes) as usize;
        let raw = Form::Yuy2.bytes(mode.size).unwrap_or(0);
        said.max(raw).clamp(LEAST_PHOTOGRAPH, MOST_PHOTOGRAPH)
    });
    let packet_bytes = long(block, PACKET_BYTES);
    let way = match camera.bulk {
        Some(endpoint) => Way::Bulk {
            endpoint,
            // One that does not say how long its pieces are sends a picture in one.
            piece_bytes: if packet_bytes == 0 { usize::MAX } else { packet_bytes as usize },
        },
        // The smallest packets that are large enough: what is kept of the bus for this camera nobody
        // else has. If none are, the camera has miscounted, and the largest have to do.
        None => {
            let enough = camera.settings.iter().find(|setting| u32::from(setting.packet_bytes) >= packet_bytes);
            Way::Packets(*enough.or(camera.settings.last()).ok_or(Refusal::NoWay)?)
        }
    };
    Ok(Agreed { mode, interval, picture_bytes, way })
}
