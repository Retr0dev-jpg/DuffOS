//! What the engine needs of a device that plays, and what stands in for one where
//! there is none.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_audio::Frame;
use duffos_audio::lap::frames_in;
use duffos_audio::mix::Gain;
use duffos_audio::mixer::STEP;

use super::software_level;
use crate::time;

/// Something that can be heard with.
#[derive(Clone)]
pub struct Device {
    /// In English, and made as `duffos_audio::device` does it. No two that there are at the
    /// same time have the same.
    pub name: String,
    /// The sound goes there.
    pub is_in_use: bool,
    /// The sound goes there as long as the user has not chosen another one.
    pub is_first_choice: bool,
    /// Its volume is the one for headphones.
    pub is_headphones: bool,
    /// It is a socket, and says that nothing is in it.
    pub is_empty: bool,
}

/// Why a device does not play.
pub struct Fault {
    pub words: String,
    /// There is no use in beginning again.
    pub is_final: bool,
    /// The way to it had no room for its sound. What plays elsewhere may be what takes it.
    pub has_no_room: bool,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

/// A device that plays 48,000 frames a second out of a buffer.
///
/// The engine is always a few steps ahead of what is played. A device that finds
/// nothing, because the engine is late, plays silence: it clears what it has played
/// before it comes around again.
pub trait Output: Send {
    /// What the sound comes out of: "Speaker of Intel HD Audio".
    fn name(&self) -> String;

    /// All that the sound could come out of. Whether there is another one with the same name
    /// somewhere else is not known here.
    fn devices(&self) -> Vec<Device>;

    /// Has the sound come out of the device that has this place among [`devices`](Self::devices),
    /// for as long as it can, or out of the one that is the first choice. Returns whether it
    /// comes out of something else now; the level has to be said again then.
    fn prefer(&mut self, device: Option<usize>) -> bool;

    /// Begins to play. What it plays is silence as long as nothing is [`put`](Self::put).
    ///
    /// `false` if it is not ready for that yet. Nobody waits for a device here: the driver sees to
    /// it, has the engine [look again](super::look_again) when it is, and is asked once more then.
    /// Until it plays, or [`end`](Self::end) is called, it goes on getting ready.
    fn begin(&mut self) -> Result<bool, Fault>;

    /// How many frames it has played since it began.
    fn played(&mut self) -> Result<u64, Fault>;

    /// Takes the frames of a step that begins `at` so many frames after the beginning.
    fn put(&mut self, at: u64, frames: &[Frame; STEP]);

    /// Is silent from here on. Nothing happens if it is already.
    fn end(&mut self);

    /// How loud it should be, 0 to 100, or not at all. Returns what the mixer has to do
    /// for that: nothing, if the device can. If the device takes its time, that is what the mixer
    /// has to do until [`look_after`](Self::look_after) says that it is something else.
    fn set_level(&mut self, percent: u8, is_muted: bool) -> Gain;

    /// Looks whether somebody has plugged something in or pulled it out, and has the sound
    /// follow. Returns whether [`devices`](Self::devices) says something else now, or whether
    /// there is an answer that was waited for; the level has to be said again then.
    fn look_after(&mut self) -> Result<bool, Fault>;

    /// Whether somebody has pulled it out. The driver says so with
    /// [`remove_gone`](super::remove_gone), and nothing is wrong then.
    fn is_gone(&self) -> bool {
        false
    }

    /// How long nobody has to look after it while nothing plays, in milliseconds.
    fn rest_ms(&self) -> u64;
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
    fn name(&self) -> String {
        String::from("no device")
    }

    fn devices(&self) -> Vec<Device> {
        Vec::new()
    }

    fn prefer(&mut self, _device: Option<usize>) -> bool {
        false
    }

    fn begin(&mut self) -> Result<bool, Fault> {
        self.began = time::stamp();
        Ok(true)
    }

    fn played(&mut self) -> Result<u64, Fault> {
        Ok(frames_in(time::stamp().saturating_sub(self.began), time::tsc_hz()))
    }

    fn put(&mut self, _at: u64, _frames: &[Frame; STEP]) {}

    fn end(&mut self) {}

    fn set_level(&mut self, percent: u8, is_muted: bool) -> Gain {
        software_level(percent, is_muted)
    }

    fn look_after(&mut self) -> Result<bool, Fault> {
        Ok(false)
    }

    fn rest_ms(&self) -> u64 {
        60_000
    }
}
