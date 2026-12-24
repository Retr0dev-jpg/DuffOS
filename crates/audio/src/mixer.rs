//! The mixer: 10 ms of all streams become 10 ms for the device.
//!
//! It works in steps. For each it asks every stream for a block, adds the blocks
//! up and makes the frames of the sum, as loud as the user wants everything to be.
//! How loud that is changes over a step, never at once: a jump would click.

use crate::mix::{self, Gain, Sum};
use crate::stream::Stream;
use crate::{Frame, RATE, SILENCE};

/// How many frames are mixed at once: 10 ms.
pub const STEP: usize = RATE as usize / 100;

pub struct Mixer {
    sum: [Sum; STEP],
    /// What came from one stream, and at last what goes to the device.
    frames: [Frame; STEP],
    /// The factor the last step ended with.
    now: Gain,
}

impl Mixer {
    pub const fn new() -> Self {
        Self { sum: [[0; 2]; STEP], frames: [SILENCE; STEP], now: Gain::SILENT }
    }

    /// Takes the next block of a stream, for the step that begins at `time`.
    pub fn add(&mut self, stream: &mut Stream, time: u64) {
        let block = stream.take(&mut self.frames, time);
        mix::add(&mut self.sum, &self.frames[..block.frames], block.from, block.to);
    }

    /// The step is done: what all streams together are, as loud as `level`.
    pub fn finish(&mut self, level: Gain) -> &[Frame; STEP] {
        mix::finish(&self.sum, &mut self.frames, self.now, level);
        self.now = level;
        self.sum.fill([0; 2]);
        &self.frames
    }
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// Two that play, one that is stopped, one that has nothing: the sum of the two is
    /// heard, step by step, and nothing of a step is left for the next.
    #[test]
    fn several_streams() {
        let mut streams: Vec<Stream> = (0..4).map(|_| Stream::new().unwrap()).collect();
        for (stream, value) in streams.iter_mut().zip([1000, 300, 5000]) {
            stream.write(&[[value, -value]; 2 * STEP]);
            stream.end();
        }
        streams[2].pause();
        let mut mixer = Mixer::new();
        let mut steps = Vec::new();
        for step in 0..4 {
            for stream in &mut streams {
                mixer.add(stream, step * STEP as u64);
            }
            steps.push(*mixer.finish(Gain::FULL));
        }
        // It begins silent and is as loud as it should be at the end of the first step.
        assert!(steps[0][0][0] < 10 && steps[0].is_sorted());
        assert_eq!(steps[0][STEP - 1], [1300, -1300]);
        assert_eq!(steps[1], [[1300, -1300]; STEP]);
        assert_eq!(steps[2], [SILENCE; STEP]);
        assert_eq!(steps[3], [SILENCE; STEP]);
    }

    #[test]
    fn made_silent() {
        let mut stream = Stream::new().unwrap();
        stream.write(&[[8000, 8000]; 4 * STEP]);
        let mut mixer = Mixer::new();
        let mut step = |level| {
            mixer.add(&mut stream, 0);
            *mixer.finish(level)
        };
        step(Gain::FULL);
        let fading = step(Gain::SILENT);
        assert!(fading.is_sorted_by(|a, b| a >= b) && fading[0][0] > 7900 && fading[STEP - 1] == SILENCE);
        assert_eq!(step(Gain::SILENT), [SILENCE; STEP]);
    }
}
