//! Sound: what a program plays, and what is there to be heard with.
//!
//! A frame is what is heard at one moment: a signed number of 16 bits for the
//! left side and one for the right, the lower byte first. There are
//! [`sound::RATE`] of them in a second.

use crate::{Plain, SystemInfo};

/// Streams of sound, devices, and what is asked of them.
pub mod sound {
    /// How many frames are played in a second.
    pub const RATE: u32 = 48_000;
    /// How many bytes a frame has.
    pub const FRAME_BYTES: usize = 4;

    /// What a stream is opened for, with [`crate::call::SOUND_OPEN`].
    pub const PLAY: u64 = 1;
    pub const RECORD: u64 = 2;

    /// What [`crate::call::SOUND_CONTROL`] does: stops the stream for a while.
    pub const PAUSE: u64 = 1;
    /// It goes on.
    pub const GO_ON: u64 = 2;
    /// Throws away what waits to be played.
    pub const THROW_AWAY: u64 = 3;
    /// Sets how loud the stream is, 0 to 100. How loud everything is together is
    /// up to the user.
    pub const LEVEL: u64 = 4;
    /// Nothing more comes for now. Waits until all of it was heard, for so many
    /// milliseconds at most.
    pub const FINISH: u64 = 5;

    /// The stream is stopped for a while; a flag of [`crate::StreamState`] and of
    /// [`crate::SoundRecord`].
    pub const PAUSED: u32 = 1 << 0;
    /// There is no device that plays. The stream goes on by the clock as if there
    /// were one, and nothing is heard.
    pub const NOT_HEARD: u32 = 1 << 1;
    /// Of all devices, the sound goes to this one or comes from it; a flag of
    /// [`crate::SoundRecord`].
    pub const IN_USE: u32 = 1 << 2;

    /// How loud everything is together has a number of its own for this device, because it
    /// lies at the ear: `system/sound/volume headphones` in the registry. A flag of
    /// [`crate::SoundRecord`].
    pub const HEADPHONES: u32 = 1 << 3;
    /// It is a socket, and says that nothing is in it; a flag of [`crate::SoundRecord`].
    pub const EMPTY: u32 = 1 << 4;
    /// Nothing is heard from it: the user has turned the sound off, or down to nothing. For
    /// a program that has to be heard and shows something instead. A flag of
    /// [`crate::SoundRecord`], for a device that plays.
    pub const SILENT: u32 = 1 << 5;

    /// What a [`crate::SoundRecord`] is about: something that plays.
    pub const OUTPUT: u32 = 1;
    /// Something that records.
    pub const INPUT: u32 = 2;
    /// A stream that a program has open.
    pub const STREAM: u32 = 3;

    /// How many streams a program can have open.
    pub const MAX_STREAMS: usize = 8;
    /// How many frames of a stream can wait to be played.
    pub const QUEUE_FRAMES: usize = 16_384;
}

/// How far a stream is, as [`crate::call::SOUND_STATE`] writes it. All of it is
/// counted in frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct StreamState {
    /// How many were taken out of the queue to be played since the stream was
    /// opened.
    pub played: u64,
    /// How many were not there when they should have been heard, because the
    /// program was late.
    pub missed: u64,
    /// How many wait in the queue.
    pub queued: u32,
    /// How many of those that were taken are not heard yet.
    pub ahead: u32,
    /// How loud the stream is, 0 to 100.
    pub level: u32,
    /// [`sound::PAUSED`], [`sound::NOT_HEARD`].
    pub flags: u32,
}

// SAFETY: only integers, and the size is the sum of the sizes of the fields.
unsafe impl Plain for StreamState {}

/// A device for sound, or a stream, as [`crate::call::SOUND_LIST`] tells of it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SoundRecord {
    /// [`sound::OUTPUT`], [`sound::INPUT`] or [`sound::STREAM`].
    pub kind: u32,
    /// [`sound::IN_USE`], [`sound::PAUSED`], [`sound::HEADPHONES`], [`sound::EMPTY`],
    /// [`sound::SILENT`].
    pub flags: u32,
    /// The program that has the stream open; zero for a device.
    pub program: u32,
    /// How loud a stream is, 0 to 100; zero for a device.
    pub level: u32,
    /// Length of the name that follows, in bytes.
    pub name_len: u32,
    pub reserved: u32,
    /// What the device or the program is called.
    pub name: [u8; SoundRecord::NAME_BYTES],
}

// SAFETY: as above.
unsafe impl Plain for SoundRecord {}

impl SoundRecord {
    /// The longest name a record holds, in bytes; a longer one is cut.
    pub const NAME_BYTES: usize = 104;

    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self { kind: 0, flags: 0, program: 0, level: 0, name_len: 0, reserved: 0, name: [0; Self::NAME_BYTES] }
    }

    /// The name as text.
    pub fn name(&self) -> &str {
        let len = (self.name_len as usize).min(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }

    /// Puts a name into the record, cut where the field ends.
    pub fn set_name(&mut self, name: &str) {
        self.name_len = SystemInfo::put_text(&mut self.name, name);
    }
}
