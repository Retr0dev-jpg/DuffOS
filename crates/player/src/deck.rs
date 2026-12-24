//! What lies between the files and the system: a second of sound that is read ahead, and
//! the place in the song that is heard.
//!
//! Nothing here waits, so whoever has a deck can hear what the user wants at any time:
//! [`Deck::work`] does a little and says when it wants to be called again. It writes no more
//! than the system has room for, because writing more would wait until that was heard, and
//! for ever while the music is stopped. (After a jump there is the block that is on its way to
//! silence, which counts among nobody's: that is a wait of 10 ms.)
//!
//! One song goes over into the next without a gap. When the first is read to its end
//! ([`Step::Read`]) it goes on being heard for more than a second, which is time enough to open the
//! next one ([`Deck::append`]). So what is read and what is heard can be two songs, and each
//! piece on its way knows which one it is of.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

use duffos_audio::resample::Resampler;
use duffos_audio::stream::QUEUE;
use duffos_audio::{Frame, RATE};
use duffos_media::{MediaError, Source};

/// So many frames are read ahead of what the system has.
const AHEAD: usize = RATE as usize;
/// Room for fewer frames than this is not worth a call.
const LEAST: usize = RATE as usize / 100;
/// How long a deck with nothing to do can be left alone, in milliseconds. The system has
/// three times as much to play.
const REST_MS: u64 = 100;

/// Where the sound goes: the stream that the program has open.
pub trait Sink {
    type Error;

    /// How many frames were heard since it was opened, and how many are written and not
    /// heard yet.
    fn count(&self) -> Result<Count, Self::Error>;
    fn write(&mut self, frames: &[Frame]) -> Result<(), Self::Error>;
    fn throw_away(&mut self) -> Result<(), Self::Error>;
    fn pause(&mut self) -> Result<(), Self::Error>;
    fn go_on(&mut self) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub heard: u64,
    pub waiting: u64,
}

/// What has become of a call of [`Deck::work`]. The songs go by the numbers that whoever
/// plays them has given them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// There is more to do at once.
    On,
    /// There is nothing to do for so many milliseconds; `None` until something else is
    /// wanted.
    Rest(Option<u64>),
    /// This one is read to its end. What is appended now follows without a gap.
    Read(u64),
    /// This one cannot be read any further. What was read of it is still heard.
    Failed(u64, MediaError),
    /// Everything was heard; this was the last one.
    Over(u64),
}

/// What can go wrong: with the file, or with the sound that is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble<E> {
    File(MediaError),
    Sound(E),
}

impl<E> From<E> for Trouble<E> {
    fn from(error: E) -> Self {
        Self::Sound(error)
    }
}

/// A place in a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub song: u64,
    pub ms: u64,
}

/// The song that is read.
struct Reading {
    song: u64,
    source: Box<dyn Source>,
    /// Makes the frames of the system out of those of the file, if they are not as many.
    resampler: Option<Resampler>,
    /// Nothing more comes of it.
    is_over: bool,
    /// It is read from its beginning, and nothing has come of it so far.
    is_empty: bool,
}

/// A piece on its way to the ear.
struct Part {
    /// The number of its first frame, as the system counts them.
    at: u64,
    song: u64,
    /// Where in the song that is, in frames of the system.
    from: u64,
}

pub struct Deck<S: Sink> {
    sink: S,
    reading: Option<Reading>,
    /// What is read and not written yet, and what was just read.
    ready: VecDeque<Frame>,
    read: Vec<Frame>,
    made: Vec<Frame>,
    /// The first of them is the one that is heard. There is none before the first song.
    parts: VecDeque<Part>,
    is_paused: bool,
    /// [`Step::Over`] was said already.
    is_over: bool,
}

impl<S: Sink> Deck<S> {
    pub fn new(sink: S) -> Self {
        Self {
            sink,
            reading: None,
            ready: VecDeque::new(),
            read: Vec::new(),
            made: Vec::new(),
            parts: VecDeque::new(),
            is_paused: false,
            is_over: true,
        }
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }

    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.sink
    }

    /// Plays a song from this place on, instead of everything there is.
    pub fn play(&mut self, song: u64, mut source: Box<dyn Source>, from_ms: u64) -> Result<(), Trouble<S::Error>> {
        self.stop()?;
        let rate = source.info().rate;
        let from = if from_ms > 0 { source.seek(frames(from_ms, rate)).map_err(Trouble::File)? } else { 0 };
        self.put(song, source, of_the_system(from, rate))?;
        Ok(())
    }

    /// Plays a song from its beginning behind the one that is read to its end.
    pub fn append(&mut self, song: u64, source: Box<dyn Source>) -> Result<(), S::Error> {
        self.put(song, source, 0)
    }

    /// The song that is read from now on. Its source stands at the frame `from`, as the
    /// system counts them.
    fn put(&mut self, song: u64, source: Box<dyn Source>, from: u64) -> Result<(), S::Error> {
        let count = self.sink.count()?;
        self.parts.push_back(Part { at: count.heard + count.waiting + self.ready.len() as u64, song, from });
        let rate = source.info().rate;
        // `duffos_media::open` lets no rate through that cannot be made into another.
        let resampler = if rate == RATE { None } else { Resampler::new(rate, RATE) };
        self.reading = Some(Reading { song, source, resampler, is_over: false, is_empty: from == 0 });
        self.is_over = false;
        Ok(())
    }

    /// Throws away everything that is on its way, and the song with it.
    pub fn stop(&mut self) -> Result<(), S::Error> {
        self.reading = None;
        self.ready.clear();
        self.parts.clear();
        self.is_over = true;
        self.sink.throw_away()
    }

    /// Goes to another place in the song that is heard. Returns `false`, and does nothing, if
    /// that is read to its end and the next one is being read already: then it has to be
    /// opened again.
    pub fn seek(&mut self, ms: u64) -> Result<bool, Trouble<S::Error>> {
        let place = self.place()?;
        let is_heard = |reading: &&mut Reading| place.is_some_and(|place| place.song == reading.song);
        let Some(reading) = self.reading.as_mut().filter(is_heard) else {
            return Ok(false);
        };
        let rate = reading.source.info().rate;
        let to = reading.source.seek(frames(ms, rate)).map_err(Trouble::File)?;
        if let Some(resampler) = &mut reading.resampler {
            resampler.start();
        }
        (reading.is_over, reading.is_empty, self.is_over) = (false, false, false);
        let song = reading.song;
        self.ready.clear();
        self.sink.throw_away()?;
        let count = self.sink.count()?;
        self.parts.clear();
        self.parts.push_back(Part { at: count.heard + count.waiting, song, from: of_the_system(to, rate) });
        Ok(true)
    }

    pub fn pause(&mut self) -> Result<(), S::Error> {
        self.is_paused = true;
        self.sink.pause()
    }

    pub fn go_on(&mut self) -> Result<(), S::Error> {
        self.is_paused = false;
        self.sink.go_on()
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    /// Whether the last song is read to its end, and what is appended now follows without a
    /// gap or after it.
    pub fn is_read(&self) -> bool {
        self.reading.as_ref().is_some_and(|reading| reading.is_over)
    }

    /// What is heard now.
    pub fn place(&mut self) -> Result<Option<Place>, S::Error> {
        let heard = self.sink.count()?.heard;
        while self.parts.get(1).is_some_and(|next| next.at <= heard) {
            self.parts.pop_front();
        }
        // What was thrown away fades out before the first frame of what came for it.
        let frame = |part: &Part| part.from.saturating_add(heard.saturating_sub(part.at));
        let place = |part: &Part| Place { song: part.song, ms: milliseconds(frame(part)) };
        Ok(self.parts.front().map(place))
    }

    /// Reads a little if there is not enough ahead, and writes what the system has room for.
    pub fn work(&mut self) -> Result<Step, S::Error> {
        if self.is_over {
            return Ok(Step::Rest(None));
        }
        let count = self.sink.count()?;
        let room = QUEUE.saturating_sub(count.waiting as usize);
        if !self.ready.is_empty() && (room >= LEAST || room >= self.ready.len()) {
            self.write(room)?;
            return Ok(Step::On);
        }
        if let Some(reading) = self.reading.as_mut().filter(|reading| !reading.is_over)
            && self.ready.len() < AHEAD
        {
            let song = reading.song;
            return Ok(match self.read() {
                Ok(true) => Step::On,
                Ok(false) => Step::Read(song),
                Err(error) => Step::Failed(song, error),
            });
        }
        let is_all_heard = self.ready.is_empty() && count.waiting == 0;
        if is_all_heard && let Some(last) = self.parts.back() {
            self.is_over = true;
            return Ok(Step::Over(last.song));
        }
        Ok(Step::Rest((!self.is_paused).then_some(REST_MS)))
    }

    /// Writes as many as there is room for.
    fn write(&mut self, room: usize) -> Result<(), S::Error> {
        let mut left = room.min(self.ready.len());
        while left > 0 {
            let piece = self.ready.as_slices().0;
            let count = piece.len().min(left);
            self.sink.write(&piece[..count])?;
            self.ready.drain(..count);
            left -= count;
        }
        Ok(())
    }

    /// Reads the next piece of the song. Returns whether there is more.
    fn read(&mut self) -> Result<bool, MediaError> {
        let Some(reading) = &mut self.reading else {
            return Ok(false);
        };
        self.read.clear();
        let result = reading.source.read(&mut self.read);
        reading.is_over = result != Ok(true);
        reading.is_empty &= self.read.is_empty();
        // If it were a song like any other, playing it again and again would never rest.
        if reading.is_empty && result == Ok(false) {
            return Err(MediaError::Empty);
        }
        let made = match &mut reading.resampler {
            None => &mut self.read,
            Some(resampler) => {
                self.made.clear();
                resampler.push(&self.read, &mut self.made);
                if reading.is_over {
                    resampler.finish(&mut self.made);
                }
                &mut self.made
            }
        };
        if self.ready.try_reserve(made.len()).is_err() {
            reading.is_over = true;
            return Err(MediaError::NoMemory);
        }
        self.ready.extend(made.iter());
        result
    }
}

/// So many milliseconds in frames.
fn frames(ms: u64, rate: u32) -> u64 {
    times(ms, rate, 1000)
}

/// So many frames of a file in frames of the system.
fn of_the_system(frames: u64, rate: u32) -> u64 {
    times(frames, RATE, rate)
}

/// `value * by / over`. How long a file is, is what it says, and that can be any number.
fn times(value: u64, by: u32, over: u32) -> u64 {
    u64::try_from(u128::from(value) * u128::from(by) / u128::from(over.max(1))).unwrap_or(u64::MAX)
}

/// So many frames of the system in milliseconds.
fn milliseconds(frames: u64) -> u64 {
    frames / u64::from(RATE / 1000)
}

#[cfg(test)]
mod tests;
