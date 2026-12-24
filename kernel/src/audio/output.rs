//! What the engine needs of a device that plays, and what stands in for one where
//! there is none.

use duffos_audio::Frame;
use duffos_audio::lap::frames_in;
use duffos_audio::mixer::STEP;

use crate::time;

/// A device that plays 48,000 frames a second out of a buffer.
///
/// The engine is always a few steps ahead of what is played. A device that finds
/// nothing, because the engine is late, plays silence: it clears what it has played
/// before it comes around again.
pub trait Output: Send {
    /// Begins to play. What it plays is silence as long as nothing is [`put`](Self::put).
    fn begin(&mut self);

    /// How many frames it has played since it began.
    fn played(&mut self) -> u64;

    /// Takes the frames of a step that begins `at` so many frames after the beginning.
    fn put(&mut self, at: u64, frames: &[Frame; STEP]);

    /// Is silent from here on.
    fn end(&mut self);
}

/// No device. The clock says what would have been played, so that everything goes on
/// as if there were one.
pub struct Nowhere {
    /// What the time-stamp counter said when it began.
    began: u64,
}

impl Nowhere {
    pub const fn new() -> Self {
        Self { began: 0 }
    }
}

impl Output for Nowhere {
    fn begin(&mut self) {
        self.began = time::stamp();
    }

    fn played(&mut self) -> u64 {
        frames_in(time::stamp().saturating_sub(self.began), time::tsc_hz())
    }

    fn put(&mut self, _at: u64, _frames: &[Frame; STEP]) {}

    fn end(&mut self) {}
}
