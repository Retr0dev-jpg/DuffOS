//! Playing sound.
//!
//! An [`Output`] is one sound that the program plays; it can have several at once, and
//! what other programs play is heard together with them. The program writes, and waits
//! while there is a third of a second still to be heard:
//!
//! ```ignore
//! let mut output = Output::open(44_100, 2)?;
//! while let Some(samples) = decoder.next() {
//!     output.write(samples)?;
//! }
//! output.finish()?;
//! ```
//!
//! It need not be asked beforehand whether anything can be heard. On a computer without
//! a device everything goes on in the same way and takes as long; [`State::is_heard`]
//! says so to whoever wants to tell the user.
//!
//! It is heard as soon as 40 ms are written, or when it was all. A program that writes too
//! late is silent until it has a tenth of a second ready, so one that has other things to
//! do as well gives its sound to a [thread](crate::thread).

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::sound as abi;
use duffos_abi::{Error, FOREVER, SoundRecord, StreamState, call, from_bytes, poll};
use duffos_audio::convert::Layout;
pub use duffos_audio::convert::Sample;
pub use duffos_audio::mix::Gain;
use duffos_audio::resample::Resampler;
pub use duffos_audio::{Frame, RATE, SILENCE, device, level, tone};

use crate::poll::Awaited;
use crate::sys;

/// How long the last third of a second can take to be heard, in milliseconds, before
/// something is wrong.
const FINISH_MS: u64 = 5_000;

/// A sound that this program plays. What was written when this is dropped is still
/// played.
pub struct Output {
    number: u64,
    channels: u8,
    /// Makes 48,000 frames a second out of what the program has; none if it has as many.
    resampler: Option<Resampler>,
    /// Samples that are not a whole frame yet.
    rest: Vec<u8>,
    /// What is on its way to the system; kept, so that not every piece needs new memory.
    frames: Vec<Frame>,
    played: Vec<Frame>,
}

/// How far a sound is. All of it is counted in frames, [`RATE`] of them a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// How many were heard since it was opened. What is shown while a sound plays goes
    /// by this.
    pub heard: u64,
    /// How many are written and not heard yet.
    pub waiting: u64,
    /// How many were missing in the middle of the sound, because the program was late.
    pub missed: u64,
    pub is_paused: bool,
    /// There is a device that plays. If not, the sound goes on without being heard.
    pub is_heard: bool,
}

impl From<StreamState> for State {
    fn from(state: StreamState) -> Self {
        let ahead = u64::from(state.ahead).min(state.played);
        Self {
            heard: state.played - ahead,
            waiting: u64::from(state.queued) + ahead,
            missed: state.missed,
            is_paused: state.flags & abi::PAUSED != 0,
            is_heard: state.flags & abi::NOT_HEARD == 0,
        }
    }
}

impl Output {
    /// For a sound with so many moments a second and so many channels: one, two for left
    /// and right, or up to eight in the order that files have. [`Error::BadArgument`] if
    /// there is no such sound.
    pub fn open(rate: u32, channels: u8) -> Result<Self, Error> {
        Layout::new(Sample::I16, channels).ok_or(Error::BadArgument)?;
        let resampler = match rate {
            RATE => None,
            _ => Some(Resampler::new(rate, RATE).ok_or(Error::BadArgument)?),
        };
        let number = sys::ask_plain(call::SOUND_OPEN, [abi::PLAY, 0, 0, 0, 0, 0])?;
        Ok(Self { number, channels, resampler, rest: Vec::new(), frames: Vec::new(), played: Vec::new() })
    }

    /// Plays samples, those of all channels in turn. Waits until all of them are on their
    /// way. [`Error::Interrupted`] if the user wants the program to stop; part of them is
    /// played then.
    pub fn write(&mut self, samples: &[i16]) -> Result<(), Error> {
        self.write_bytes(Sample::I16, samples.iter().flat_map(|sample| sample.to_le_bytes()))
    }

    /// The same with numbers between -1 and 1, as most decoders have them.
    pub fn write_floats(&mut self, samples: &[f32]) -> Result<(), Error> {
        self.write_bytes(Sample::F32, samples.iter().flat_map(|sample| sample.to_le_bytes()))
    }

    /// Plays samples in the form a file has them. Whoever changes the form in the middle
    /// does so between two whole frames.
    pub fn write_bytes(&mut self, sample: Sample, bytes: impl IntoIterator<Item = u8>) -> Result<(), Error> {
        let layout = Layout::new(sample, self.channels).ok_or(Error::BadArgument)?;
        self.rest.extend(bytes);
        self.frames.clear();
        let used = layout.read(&self.rest, &mut self.frames);
        self.rest.drain(..used);
        let frames = core::mem::take(&mut self.frames);
        let result = self.write_frames(&frames);
        self.frames = frames;
        result
    }

    /// Plays frames, whatever the number of channels is.
    pub fn write_frames(&mut self, frames: &[Frame]) -> Result<(), Error> {
        let Some(resampler) = &mut self.resampler else {
            return send(self.number, frames);
        };
        self.played.clear();
        resampler.push(frames, &mut self.played);
        send(self.number, &self.played)
    }

    /// Stops for a while. What is written meanwhile waits.
    pub fn pause(&self) -> Result<(), Error> {
        self.control(abi::PAUSE, 0)
    }

    pub fn go_on(&self) -> Result<(), Error> {
        self.control(abi::GO_ON, 0)
    }

    /// Throws away what was written and is not heard yet, to play from somewhere else.
    pub fn throw_away(&mut self) -> Result<(), Error> {
        self.rest.clear();
        if let Some(resampler) = &mut self.resampler {
            resampler.start();
        }
        self.control(abi::THROW_AWAY, 0)
    }

    /// How loud it is, 0 to 100, below what the user has set for everything.
    pub fn set_level(&self, percent: u8) -> Result<(), Error> {
        self.control(abi::LEVEL, percent.into())
    }

    /// That was all: waits until it was heard. Something else can be written afterwards.
    pub fn finish(&mut self) -> Result<(), Error> {
        self.rest.clear();
        if let Some(resampler) = &mut self.resampler {
            self.played.clear();
            resampler.finish(&mut self.played);
            send(self.number, &self.played)?;
        }
        self.control(abi::FINISH, FINISH_MS)
    }

    pub fn state(&self) -> Result<State, Error> {
        let mut state = [0; size_of::<StreamState>()];
        let (at, len) = sys::span_mut(&mut state);
        // SAFETY: the kernel writes at most `len` bytes to the buffer, which is this
        // function's.
        unsafe { sys::ask(call::SOUND_STATE, [self.number, at, len, 0, 0, 0]) }?;
        Ok(from_bytes::<StreamState>(&state).unwrap_or_default().into())
    }

    fn control(&self, what: u64, value: u64) -> Result<(), Error> {
        sys::ask_plain(call::SOUND_CONTROL, [self.number, what, value, 0, 0, 0]).map(|_| ())
    }
}

/// Hands frames to the system, and waits until it has taken all of them.
fn send(number: u64, mut frames: &[Frame]) -> Result<(), Error> {
    while !frames.is_empty() {
        let bytes = size_of_val(frames) as u64;
        // SAFETY: the kernel only reads this memory. A frame is two numbers of 16 bits,
        // and this processor has the lower byte of each first, as the call wants it.
        let taken = unsafe { sys::ask(call::SOUND_WRITE, [number, frames.as_ptr() as u64, bytes, FOREVER, 0, 0]) }?;
        frames = &frames[taken as usize / abi::FRAME_BYTES..];
    }
    Ok(())
}

/// It can be written to when there is room for a good part of what it holds.
impl Awaited for Output {
    fn place(&self) -> (u32, u32) {
        (poll::SOUND, self.number as u32)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // It can only fail if there is no such stream any more.
        let _ = sys::ask_plain(call::SOUND_CLOSE, [self.number, 0, 0, 0, 0, 0]);
    }
}

/// What a [`Source`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something that plays: loudspeakers, headphones.
    Plays,
    /// Something that records.
    Records,
    /// A sound that a program plays.
    Program(u32),
}

/// A device for sound, or a sound that a program plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub kind: Kind,
    /// What the device or the program is called. That of a device is in English, as the
    /// registry has it; [`device::shown`] says it in the language in use.
    pub name: String,
    /// The sound goes to this device, of all that there are.
    pub is_in_use: bool,
    /// This device has a volume of its own, the one for headphones.
    pub is_headphones: bool,
    /// This device is a socket, and says that nothing is in it.
    pub is_empty: bool,
    /// Nothing is heard from this device: the user has turned the sound off, or down to
    /// nothing.
    pub is_silent: bool,
    pub is_paused: bool,
    /// How loud a sound is, 0 to 100, below what the user has set for everything.
    pub level: u8,
}

/// The devices for sound, and then what is played: by every program, if a program of the
/// system asks, and else by this one.
pub fn list() -> Result<Vec<Source>, Error> {
    const RECORD: usize = size_of::<SoundRecord>();
    let mut buffer = alloc::vec![0u8; 8 * RECORD];
    loop {
        let (at, len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `len` bytes to the buffer, which is this
        // function's.
        let needed = unsafe { sys::ask(call::SOUND_LIST, [at, len, 0, 0, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            let records = buffer[..needed].as_chunks::<RECORD>().0;
            return Ok(records.iter().filter_map(|record| from_bytes(record)).filter_map(source).collect());
        }
        buffer.resize(needed, 0);
    }
}

/// `None` for what a later system has and this program does not know.
fn source(record: SoundRecord) -> Option<Source> {
    Some(Source {
        kind: match record.kind {
            abi::OUTPUT => Kind::Plays,
            abi::INPUT => Kind::Records,
            abi::STREAM => Kind::Program(record.program),
            _ => return None,
        },
        name: record.name().into(),
        is_in_use: record.flags & abi::IN_USE != 0,
        is_headphones: record.flags & abi::HEADPHONES != 0,
        is_empty: record.flags & abi::EMPTY != 0,
        is_silent: record.flags & abi::SILENT != 0,
        is_paused: record.flags & abi::PAUSED != 0,
        level: record.level.min(100) as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_far_a_sound_is() {
        let state = StreamState {
            played: 10_000,
            missed: 7,
            queued: 500,
            ahead: 1_440,
            level: 50,
            flags: abi::NOT_HEARD,
        };
        let expected = State { heard: 8_560, waiting: 1_940, missed: 7, is_paused: false, is_heard: false };
        assert_eq!(State::from(state), expected);
        // More ahead than was played cannot be.
        let state = StreamState { played: 100, ahead: 1_440, flags: abi::PAUSED, ..StreamState::default() };
        let expected = State { heard: 0, waiting: 100, missed: 0, is_paused: true, is_heard: true };
        assert_eq!(State::from(state), expected);
    }

    #[test]
    fn what_is_in_the_list() {
        let mut record = SoundRecord::empty();
        record.set_name("Speaker of Intel HD Audio");
        assert_eq!(source(record), None);
        record.kind = abi::OUTPUT;
        record.flags = abi::IN_USE;
        let speaker = source(record).unwrap();
        assert_eq!((speaker.kind, speaker.name.as_str(), speaker.is_in_use), (Kind::Plays, "Speaker of Intel HD Audio", true));
        assert_eq!((speaker.is_headphones, speaker.is_empty, speaker.is_silent), (false, false, false));
        record.flags = abi::IN_USE | abi::SILENT;
        assert!(source(record).is_some_and(|speaker| speaker.is_in_use && speaker.is_silent));
        record.flags = abi::HEADPHONES | abi::EMPTY;
        let headphones = source(record).unwrap();
        assert_eq!((headphones.is_in_use, headphones.is_headphones, headphones.is_empty), (false, true, true));
        record.kind = abi::STREAM;
        record.flags = abi::PAUSED;
        record.program = 12;
        record.level = 300;
        let sound = source(record).unwrap();
        assert_eq!((sound.kind, sound.is_in_use, sound.is_paused, sound.level), (Kind::Program(12), false, true, 100));
    }
}
