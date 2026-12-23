//! FLAC: sound that is packed without losing anything.
//!
//! The file is a few blocks about the sound, and then frames ([`frame`]), each of which
//! says which samples it has and carries a checksum. So a frame that is found anywhere in
//! the file and is whole says where one is, and that is all this reader goes by:
//!
//! * the length is where the last whole frame ends, not what the beginning of the file
//!   says, which is wrong for a file that was cut off and zero for one that nobody
//!   finished;
//! * a jump looks for the place by halves. There may be a table for that in the file, but
//!   it can be wrong, and it does not name every frame;
//! * where a frame is missing, the next one says for how long there is silence.

mod bits;
mod frame;

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use duffos_audio::SILENCE;
use duffos_audio::convert::{Layout, Sample};

use crate::input::{Input, PIECE, WINDOW};
use crate::tags::{Cover, Notes, Pull, Stretch, comments};
use crate::{Frame, Info, MediaError, Source, grow, make_room};
use frame::{Fault, HEAD_BYTES, Head, LEAST_BYTES, MOST_BYTES, MOST_COUNT};

/// So many blocks in front of the sound are looked at.
const MOST_BLOCKS: usize = 1000;
/// How far a frame is looked for in one go, and how many places that look like one are
/// tried. Then whoever asked has to ask again.
const SEARCH_BYTES: u64 = 1024 * 1024;
const TRIES: usize = 16;
/// Frames of silence that are handed out at a time, and frames made of samples.
const BLOCK_FRAMES: usize = 4096;
const MIX_FRAMES: usize = 256;

pub struct Flac {
    input: Input,
    info: Info,
    comments: Option<Stretch>,
    cover: Option<Cover>,
    form: Form,
    layout: Layout,
    /// Where the first frame begins.
    first: u64,
    /// Where the next one is expected, or looked for.
    at: u64,
    /// The sample that is handed out next.
    next: u64,
    /// Up to this one there is only silence, because a frame is missing.
    silent_until: u64,
    /// The samples of a frame, one channel behind the other.
    samples: Vec<i64>,
    /// Some of them as bytes, for the mixer.
    mixed: Vec<u8>,
}

/// What is the same for all frames of a file.
#[derive(Clone, Copy)]
struct Form {
    rate: u32,
    channels: u8,
    bits: u8,
    /// How many samples a frame has, unless each one says with which sample it begins.
    count: u32,
    /// The sample the first frame begins with: not the first one of all if the file was
    /// cut out of a longer one.
    begin: u64,
}

impl Form {
    /// Whether a frame can belong to this file.
    fn fits(&self, head: &Head) -> bool {
        head.channels == self.channels && head.rate.is_none_or(|rate| rate == self.rate) && head.bits.is_none_or(|bits| bits == self.bits)
    }

    /// The sample a frame begins with.
    fn start(&self, head: &Head) -> u64 {
        // The number has 36 bits, so this always fits.
        let start = if head.is_sample { head.number } else { head.number * u64::from(self.count) };
        start.saturating_sub(self.begin)
    }
}

/// A frame that is whole.
struct Found {
    at: u64,
    bytes: usize,
    /// The samples it has, from the first one to the one behind the last.
    start: u64,
    end: u64,
}

/// Where looking for a frame has led to.
enum Search {
    Found(Found),
    /// Nowhere yet: this is where it goes on.
    Later(u64),
    /// There is none any more.
    Nothing,
}

/// What stands at the beginning of the file about all frames.
#[derive(Default)]
struct Stream {
    rate: u32,
    bits: u8,
}

impl Flac {
    /// Opens the file whose signature is at `start`.
    pub fn open(mut input: Input, start: u64, mut notes: Notes) -> Result<Self, MediaError> {
        let mut stream = Stream::default();
        let mut comments = None;
        let mut at = start + 4;
        for _ in 0..MOST_BLOCKS {
            let &[kind, a, b, c] = input.look(at, 4)? else {
                break;
            };
            let length = u32::from_be_bytes([0, a, b, c]);
            // Wrong lengths are left to whoever looks for the first frame.
            if at + 4 + u64::from(length) > input.size() {
                break;
            }
            at += 4;
            let mut inside = Stretch::new(at, length.into());
            match kind & 0x7F {
                0 => {
                    // The sizes of blocks and frames stand in front of the rate, which has
                    // 20 bits; then follow the channels, and the bits of a sample.
                    if let [_, _, _, _, _, _, _, _, _, _, a, b, c, d] = input.look(at, 14)? {
                        let numbers = u32::from_be_bytes([*a, *b, *c, *d]);
                        stream = Stream { rate: numbers >> 12, bits: (numbers >> 4 & 31) as u8 + 1 };
                    }
                }
                4 => {
                    comments = Some(inside.clone());
                    comments::read(&mut inside.of(&mut input), &mut notes)?;
                }
                6 => {
                    if let Some(kind) = comments::picture_head(&mut inside.of(&mut input))? {
                        notes.add_cover(kind, Cover::Stretch(inside));
                    }
                }
                _ => {}
            }
            at += u64::from(length);
            if kind & 0x80 != 0 {
                break;
            }
        }

        // The first whole frame. What it says about itself is what all others are held
        // against, and only what it leaves out is taken from the beginning of the file.
        let mut samples = Vec::new();
        let mut error = MediaError::Empty;
        let (begin, end) = (at, at.saturating_add(SEARCH_BYTES));
        for _ in 0..TRIES {
            let Some((place, head)) = next_head(&mut input, None, at, end)? else {
                break;
            };
            at = place + 1;
            let mut form = Form { rate: head.rate.unwrap_or(stream.rate), channels: head.channels, bits: head.bits.unwrap_or(stream.bits), count: head.count, begin: 0 };
            if form.rate == 0 || form.bits < 4 {
                error = MediaError::NO_FORM;
                continue;
            }
            let Some(found) = read_frame(&mut input, &form, place, &head, &mut samples)? else {
                continue;
            };
            // If it is not the first one, the file was cut out of a longer one, and the sound
            // begins here. But if what lies in front of it may have been those that are
            // missing, they were damaged, and are silent as any other.
            let missing = (place - begin) / LEAST_BYTES * if head.is_sample { MOST_COUNT } else { head.count.into() };
            form.begin = if missing < found.start { found.start } else { 0 };

            let cover = notes.cover().cloned();
            let info = Info { rate: form.rate, channels: form.channels, bits: form.bits, frames: None, format: "FLAC", tags: notes.tags };
            // FLAC has no more than eight.
            let layout = Layout::new(Sample::I32, form.channels).ok_or(MediaError::NO_FORM)?;
            let mut flac =
                Self { input, info, comments, cover, form, layout, first: place, at: place, next: 0, silent_until: 0, samples, mixed: Vec::new() };
            flac.info.frames = flac.find_end()?;
            return Ok(flac);
        }
        Err(error)
    }

    /// Finds the last whole frame, and with it the end of the sound. `None` if there is
    /// too much behind it that is none.
    fn find_end(&mut self) -> Result<Option<u64>, MediaError> {
        let size = self.input.size();
        let mut tries = TRIES;
        let mut end = size;
        while end > self.first && size - end < SEARCH_BYTES {
            // From the front to the back of a piece, but the last ones count.
            let from = end.saturating_sub(PIECE as u64).max(self.first);
            let mut heads = VecDeque::with_capacity(TRIES);
            let mut at = from;
            while let Some((place, head)) = next_head(&mut self.input, Some(&self.form), at, end)? {
                heads.truncate(TRIES - 1);
                heads.push_front((place, head));
                at = place + 1;
            }
            for (at, head) in heads {
                if let Some(found) = read_frame(&mut self.input, &self.form, at, &head, &mut self.samples)? {
                    return Ok(Some(found.end));
                }
                tries -= 1;
                if tries == 0 {
                    return Ok(None);
                }
            }
            end = from;
        }
        Ok(None)
    }

    /// Reads the next whole frame from `at` on.
    fn search(&mut self, from: u64) -> Result<Search, MediaError> {
        let end = from.saturating_add(SEARCH_BYTES);
        let mut at = from;
        for _ in 0..TRIES {
            let Some((place, head)) = next_head(&mut self.input, Some(&self.form), at, end)? else {
                return Ok(if end >= self.input.size() { Search::Nothing } else { Search::Later(end) });
            };
            if let Some(found) = read_frame(&mut self.input, &self.form, place, &head, &mut self.samples)? {
                return Ok(Search::Found(found));
            }
            at = place + 1;
        }
        Ok(Search::Later(at))
    }

    /// Hands out samples of the frame that was just read, from `from` to `to`.
    fn hand_out(&mut self, count: usize, from: usize, to: usize, frames: &mut Vec<Frame>) -> Result<(), MediaError> {
        make_room(frames, to - from)?;
        self.mixed.clear();
        make_room(&mut self.mixed, MIX_FRAMES * self.layout.frame_bytes())?;
        let shift = 32 - u32::from(self.form.bits);
        for from in (from..to).step_by(MIX_FRAMES) {
            self.mixed.clear();
            for at in from..to.min(from + MIX_FRAMES) {
                for channel in self.samples.chunks_exact(count) {
                    // Two channels that were written as one and a difference may be more than
                    // there are numbers for, if somebody has made them up.
                    let sample = (channel[at] << shift).clamp(i32::MIN.into(), i32::MAX.into()) as i32;
                    self.mixed.extend_from_slice(&sample.to_le_bytes());
                }
            }
            self.layout.read(&self.mixed, frames);
        }
        Ok(())
    }
}

/// Looks for something that has the shape of a frame, one of this file if its form is known,
/// and begins between two places.
fn next_head(input: &mut Input, form: Option<&Form>, from: u64, end: u64) -> Result<Option<(u64, Head)>, MediaError> {
    let mut at = from;
    while at < end {
        let bytes = input.look(at, WINDOW)?;
        let is_last = bytes.len() < WINDOW;
        // A head must not be cut off by the end of what is looked at.
        let places = if is_last { bytes.len() } else { WINDOW - HEAD_BYTES };
        let places = places.min(usize::try_from(end - at).unwrap_or(usize::MAX));
        let starts = bytes[..places].iter().enumerate().filter(|&(_, &byte)| byte == 0xFF);
        let mut heads = starts.filter_map(|(place, _)| Some((at + place as u64, Head::read(&bytes[place..])?)));
        if let Some(found) = heads.find(|(_, head)| form.is_none_or(|form| form.fits(head))) {
            return Ok(Some(found));
        }
        if is_last {
            break;
        }
        at += places as u64;
    }
    Ok(None)
}

/// Reads the frame at `at` into `samples`, if it is whole.
fn read_frame(input: &mut Input, form: &Form, at: u64, head: &Head, samples: &mut Vec<i64>) -> Result<Option<Found>, MediaError> {
    let mut wanted = WINDOW;
    loop {
        let bytes = input.look(at, wanted)?;
        match frame::read(bytes, head, form.bits, samples) {
            Ok(length) => {
                let start = form.start(head);
                return Ok(Some(Found { at, bytes: length, start, end: start + u64::from(head.count) }));
            }
            Err(Fault::NoMemory) => return Err(MediaError::NoMemory),
            // Only a frame that needs more is given more, so a file of ordinary ones never
            // has more than a piece in memory.
            Err(Fault::Ends) if bytes.len() == wanted && wanted < MOST_BYTES => wanted = (2 * wanted).min(MOST_BYTES),
            Err(Fault::Ends | Fault::Damaged) => return Ok(None),
        }
    }
}

impl Source for Flac {
    fn info(&self) -> &Info {
        &self.info
    }

    fn read(&mut self, frames: &mut Vec<Frame>) -> Result<bool, MediaError> {
        // A file may be made so that its frames do not fit together. What was said to be the
        // length is what comes out.
        let end = self.info.frames.unwrap_or(u64::MAX);
        if self.next >= end {
            return Ok(false);
        }
        if self.next < self.silent_until {
            let count = (self.silent_until - self.next).min(BLOCK_FRAMES as u64);
            grow(frames, count as usize, SILENCE)?;
            self.next += count;
            return Ok(true);
        }
        let found = match self.search(self.at)? {
            Search::Found(found) => found,
            Search::Later(at) => {
                self.at = at;
                return Ok(true);
            }
            Search::Nothing => {
                self.at = self.input.size();
                let Some(end) = self.info.frames else {
                    return Ok(false);
                };
                self.silent_until = end;
                return Ok(true);
            }
        };
        if found.start > self.next {
            // It is read once more behind the silence.
            self.at = found.at;
            self.silent_until = found.start.min(end);
            return Ok(true);
        }
        let count = (found.end - found.start) as usize;
        // What was heard already, or lies in front of the place that was asked for.
        let from = (self.next - found.start).min(count as u64) as usize;
        let to = (end - found.start).min(count as u64) as usize;
        self.hand_out(count, from, to, frames)?;
        self.at = found.at + found.bytes as u64;
        self.next += (to - from) as u64;
        Ok(true)
    }

    fn seek(&mut self, frame: u64) -> Result<u64, MediaError> {
        let target = frame.min(self.info.frames.unwrap_or(u64::MAX));
        // A frame that begins at the target or in front of it, and a place behind which
        // there is none.
        let (mut before, mut behind) = (self.first, self.input.size());
        while behind - before > PIECE as u64 {
            let middle = before + (behind - before) / 2;
            match self.search(middle)? {
                Search::Found(found) if found.at < behind && found.start <= target => before = found.at,
                _ => behind = middle,
            }
        }
        (self.at, self.next, self.silent_until) = (before, target, 0);
        Ok(target)
    }

    fn cover(&mut self, limit: usize) -> Result<Option<Vec<u8>>, MediaError> {
        match (&self.cover, &self.comments) {
            (Some(Cover::Stretch(stretch)), _) => stretch.clone().of(&mut self.input).pull_whole(limit),
            (Some(Cover::Comment(number)), Some(comments)) => comments::cover(&mut comments.clone().of(&mut self.input), *number, limit),
            _ => Ok(None),
        }
    }
}
