//! The stream that plays: the controller goes around in a buffer of 80 ms, piece after
//! piece, and says where it is. Whoever writes is ahead of it.
//!
//! What has been played is cleared at each look. So when nothing is written any more,
//! the controller comes around to silence, not to the same 80 ms again.

use duffos_audio::hda::{self, reg, stream};
use duffos_audio::lap::{Laps, frames_in};
use duffos_audio::mixer::STEP;
use duffos_audio::Frame;

use super::controller::{Controller, HdaError};
use crate::arch::cpu;
use crate::mm::dma::DmaBuffer;
use crate::mm::mmio::MmioRegion;
use crate::sync::SpinLock;
use crate::time::{self, Deadline};

/// The number the stream has on the wire. A converter that was told it plays the stream.
pub const NUMBER: u8 = 1;
const FRAME_BYTES: usize = size_of::<Frame>();
/// The pieces of the buffer, each a step of the mixer.
const PIECES: usize = 8;
const PIECE_BYTES: usize = STEP * FRAME_BYTES;
const FRAMES: usize = PIECES * STEP;
const BUFFER_BYTES: usize = PIECES * PIECE_BYTES;
/// The list of the pieces lies behind them.
const LIST_AT: usize = BUFFER_BYTES;
const ENTRY_BYTES: usize = 16;

/// How long the stream may take to go into its reset and to come out of it.
const RESET_MS: u64 = 10;

/// The registers of the stream that plays, for the one moment in which nobody can be
/// asked for them any more ([`hush`]).
static PLAYING: SpinLock<Option<MmioRegion>> = SpinLock::new("sound-playing", None);

pub struct Playing {
    /// Those of this stream.
    registers: MmioRegion,
    has_fixed_direction: bool,
    /// The buffer, and the list of its pieces.
    memory: DmaBuffer,
    laps: Laps,
    /// When it began, by the time-stamp counter.
    began: u64,
    is_running: bool,
}

impl Playing {
    /// Finds the first stream of a controller that can play.
    pub fn new(controller: &Controller) -> Result<Self, HdaError> {
        let number = controller.has.output().ok_or(HdaError::NoOutput)?;
        let registers = controller
            .registers
            .subregion(hda::Controller::registers_of(number), reg::STREAM_BYTES)
            .ok_or(HdaError::NoOutput)?;
        let mut memory = DmaBuffer::new(LIST_AT + PIECES * ENTRY_BYTES).ok_or(HdaError::NoMemory)?;
        for piece in 0..PIECES {
            let address = memory.phys() + (piece * PIECE_BYTES) as u64;
            // Nobody has to be woken for a piece: whoever mixes goes by the clock.
            for (place, word) in hda::piece(address, PIECE_BYTES as u32, false).into_iter().enumerate() {
                memory.write_word(LIST_AT + piece * ENTRY_BYTES + place * size_of::<u32>(), word);
            }
        }
        Ok(Self {
            registers,
            has_fixed_direction: controller.has.outputs > 0,
            memory,
            laps: Laps::new(FRAMES as u32),
            began: 0,
            is_running: false,
        })
    }

    /// Waits until bits of the control register are, or are not, set.
    fn wait_for(&self, bits: u32, is_set: bool) -> Result<(), HdaError> {
        let deadline = Deadline::after_ms(RESET_MS);
        loop {
            match self.registers.read32(stream::CTL) {
                u32::MAX => return Err(HdaError::Gone),
                control if (control & bits != 0) == is_set => return Ok(()),
                _ if deadline.expired() => return Err(HdaError::StreamStuck),
                _ => cpu::pause(),
            }
        }
    }

    /// Begins at the beginning of the buffer, with silence.
    pub fn begin(&mut self) -> Result<(), HdaError> {
        self.end();
        self.memory.clear(0, BUFFER_BYTES);
        let registers = &self.registers;
        registers.write32(stream::CTL, stream::CTL_RESET);
        self.wait_for(stream::CTL_RESET, true)?;
        registers.write32(stream::CTL, 0);
        self.wait_for(stream::CTL_RESET, false)?;

        let direction = if self.has_fixed_direction { 0 } else { stream::CTL_PLAYS };
        let control = stream::number(NUMBER) | direction;
        registers.write32(stream::CTL, control);
        registers.write32(stream::CBL, BUFFER_BYTES as u32);
        registers.write::<u16>(stream::LVI, PIECES as u16 - 1);
        registers.write::<u16>(stream::FMT, hda::SYSTEM_FORMAT);
        let list = self.memory.phys() + LIST_AT as u64;
        registers.write32(stream::BDPL, list as u32);
        registers.write32(stream::BDPU, (list >> 32) as u32);
        // What it says it has kept: a controller that takes nothing would play anything.
        if registers.read32(stream::CBL) != BUFFER_BYTES as u32 || registers.read::<u16>(stream::FMT) != hda::SYSTEM_FORMAT {
            return Err(if registers.read32(stream::CTL) == u32::MAX { HdaError::Gone } else { HdaError::StreamStuck });
        }
        self.laps = Laps::new(FRAMES as u32);
        self.is_running = true;
        *PLAYING.lock() = Some(registers.clone());
        self.began = time::stamp();
        registers.write32(stream::CTL, control | stream::CTL_RUN);
        Ok(())
    }

    /// How many frames were played since it began. They are cleared.
    pub fn played(&mut self) -> Result<u64, HdaError> {
        let place = match self.registers.read32(stream::LPIB) {
            // Where a lap ends the next begins, and some controllers say it that way.
            end if end == BUFFER_BYTES as u32 => 0,
            place => place,
        };
        let time = frames_in(time::stamp().saturating_sub(self.began), time::tsc_hz());
        let before = self.laps.played();
        let played = self.laps.look(place / FRAME_BYTES as u32, time).map_err(|fault| {
            let is_gone = self.registers.read32(stream::CTL) == u32::MAX;
            if is_gone { HdaError::Gone } else { HdaError::Place(fault) }
        })?;
        // At most the whole buffer; more were played if nobody looked for longer.
        let frames = (played - before).min(FRAMES as u64);
        self.in_buffer(played - frames, frames as usize, |memory, at, _, bytes| memory.clear(at, bytes));
        Ok(played)
    }

    /// Puts frames where the stream comes `at` so many frames after its beginning.
    pub fn put(&mut self, at: u64, frames: &[Frame; STEP]) {
        let mut bytes = [0; PIECE_BYTES];
        for (bytes, [left, right]) in bytes.as_chunks_mut::<FRAME_BYTES>().0.iter_mut().zip(frames) {
            let ([a, b], [c, d]) = (left.to_le_bytes(), right.to_le_bytes());
            *bytes = [a, b, c, d];
        }
        self.in_buffer(at, STEP, |memory, at, done, len| memory.write(at, &bytes[done..done + len]));
    }

    /// Does something with the bytes of `frames` frames, `at` so many after the beginning:
    /// with one part of the buffer, or with two if they go around its end. It is told
    /// where the part is, how many bytes were done before, and how many it has.
    fn in_buffer(&mut self, at: u64, frames: usize, mut what: impl FnMut(&mut DmaBuffer, usize, usize, usize)) {
        let (at, bytes) = ((at % FRAMES as u64) as usize * FRAME_BYTES, frames * FRAME_BYTES);
        let first = bytes.min(BUFFER_BYTES - at);
        what(&mut self.memory, at, 0, first);
        if bytes > first {
            what(&mut self.memory, 0, first, bytes - first);
        }
    }

    /// Stops at once.
    pub fn end(&mut self) {
        if self.is_running {
            self.is_running = false;
            let control = self.registers.read32(stream::CTL);
            if control != u32::MAX {
                self.registers.write32(stream::CTL, control & 0xFF_FFFF & !stream::CTL_RUN);
                // It stops with the frame it is at. If it does not, the reset at the next
                // beginning says so.
                let _ = self.wait_for(stream::CTL_RUN, false);
            }
            *PLAYING.lock() = None;
        }
    }

    /// How many bytes the controller takes out of memory before they are due.
    pub fn taken_early(&self) -> u16 {
        self.registers.read(stream::FIFOS)
    }

    /// The controller may still read the memory of the stream, which is never used for
    /// anything else then.
    pub fn abandon(&mut self) {
        self.memory.abandon();
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.end();
    }
}

/// Stops what plays when the system has failed and nobody else runs any more: the
/// controller would go around in the last 80 ms for as long as the computer is on.
pub fn hush() {
    if let Some(registers) = PLAYING.take_after_panic().and_then(|mut playing| playing.take()) {
        registers.write32(stream::CTL, 0);
    }
}
