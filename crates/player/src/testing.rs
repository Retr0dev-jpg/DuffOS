//! The other side of what is tested: files that are made up, and an ear. The ear plays with
//! the queue of the system itself, which is taken from as the mixer does it, so that what
//! is heard can be compared frame by frame.

use std::cell::RefCell;
use std::convert::Infallible;
use std::rc::Rc;

use duffos_audio::stream::Stream;
use duffos_audio::{Frame, SILENCE};
use duffos_media::{Info, MediaError, Source, Tags};

use crate::deck::{Count, Sink};

/// How much the mixer takes at a time.
pub const BLOCK: usize = 480;

/// The system: its queue, and everything that was heard.
struct System {
    stream: Stream,
    heard: Vec<Frame>,
}

#[derive(Clone)]
pub struct Ear(Rc<RefCell<System>>);

impl Ear {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(System { stream: Stream::new().unwrap(), heard: Vec::new() })))
    }

    /// Lets so many blocks go by.
    pub fn listen(&self, blocks: usize) {
        let mut system = self.0.borrow_mut();
        for _ in 0..blocks {
            let mut block = [SILENCE; BLOCK];
            let time = system.heard.len() as u64;
            let there = system.stream.take(&mut block, time).frames;
            system.heard.extend(&block[..there]);
        }
    }

    pub fn heard(&self) -> Vec<Frame> {
        self.0.borrow().heard.clone()
    }
}

impl Sink for Ear {
    type Error = Infallible;

    fn count(&self) -> Result<Count, Infallible> {
        let system = self.0.borrow();
        Ok(Count { heard: system.stream.played(), waiting: system.stream.queued() as u64 })
    }

    fn write(&mut self, mut frames: &[Frame]) -> Result<(), Infallible> {
        // Whoever writes more than there is room for waits. After something was thrown away
        // that takes until the mixer has seen it, and not longer.
        for _ in 0..2 {
            let written = self.0.borrow_mut().stream.write(frames);
            frames = &frames[written..];
            if frames.is_empty() {
                return Ok(());
            }
            self.listen(1);
        }
        panic!("more was written than there is room for");
    }

    fn throw_away(&mut self) -> Result<(), Infallible> {
        self.0.borrow_mut().stream.throw_away();
        Ok(())
    }

    fn pause(&mut self) -> Result<(), Infallible> {
        self.0.borrow_mut().stream.pause();
        Ok(())
    }

    fn go_on(&mut self) -> Result<(), Infallible> {
        self.0.borrow_mut().stream.go_on();
        Ok(())
    }
}

/// A song whose frames say which one they are, and of which song.
#[derive(Clone)]
pub struct Song {
    pub info: Info,
    mark: i16,
    at: u64,
    len: u64,
    /// Where it cannot be read any further.
    breaks_at: Option<u64>,
}

pub fn song(mark: i16, rate: u32, len: u64) -> Song {
    let info = Info { rate, channels: 2, bits: 16, frames: Some(len), format: "WAV", tags: Tags::default() };
    Song { info, mark, at: 0, len, breaks_at: None }
}

pub fn frame(mark: i16, at: u64) -> Frame {
    [mark, (at % 20_000) as i16 + 1]
}

impl Song {
    /// The same, but at this frame it cannot be read any further.
    pub fn broken(self, at: u64) -> Self {
        Self { breaks_at: Some(at), ..self }
    }
}

impl Source for Song {
    fn info(&self) -> &Info {
        &self.info
    }

    fn read(&mut self, frames: &mut Vec<Frame>) -> Result<bool, MediaError> {
        if self.breaks_at.is_some_and(|at| self.at >= at) {
            return Err(MediaError::Stopped);
        }
        let until = (self.at + 1_152).min(self.breaks_at.unwrap_or(self.len)).min(self.len);
        frames.extend((self.at..until).map(|at| frame(self.mark, at)));
        let is_more = until > self.at;
        self.at = until;
        Ok(is_more)
    }

    fn seek(&mut self, frame: u64) -> Result<u64, MediaError> {
        self.at = frame.min(self.len);
        Ok(self.at)
    }

    fn cover(&mut self, _limit: usize) -> Result<Option<Vec<u8>>, MediaError> {
        Ok(None)
    }
}
