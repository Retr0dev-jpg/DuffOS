//! Programmable interval timer (8254), used only as a calibration reference.
//!
//! The PIT has a known input frequency. Channel 2 (historically the PC
//! speaker) can be gated and polled without any interrupt, which makes it the
//! standard yardstick for measuring the local APIC timer and the TSC.

use super::port::{inb, outb};

/// Input clock of the PIT in Hz.
pub const FREQUENCY_HZ: u64 = 1_193_182;

const CHANNEL2_DATA: u16 = 0x42;
const COMMAND: u16 = 0x43;
/// Keyboard controller port B: speaker gate, speaker data and channel 2 output.
const SPEAKER_CONTROL: u16 = 0x61;

const SPEAKER_GATE: u8 = 1 << 0;
const SPEAKER_DATA: u8 = 1 << 1;
const SPEAKER_OUTPUT: u8 = 1 << 5;

/// Channel 2, access low byte then high byte, mode 0 (one-shot), binary.
const COMMAND_CHANNEL2_ONE_SHOT: u8 = 0b1011_0000;

/// Reads port B and throws away what it says. The board answers when it gets
/// to it, by a clock that is not the processor's: the random numbers are made
/// from the moments at which it does.
pub fn read_port_b() {
    // SAFETY: reading port B has no side effects.
    unsafe { inb(SPEAKER_CONTROL) };
}

/// A one-shot countdown on PIT channel 2.
pub struct OneShot {
    count: u16,
}

impl OneShot {
    /// Prepares a countdown of `count` PIT clock periods. Nothing is counted
    /// until [`OneShot::start`].
    pub fn prepare(count: u16) -> Self {
        // SAFETY: standard PIT and speaker ports. The gate is raised first and
        // the speaker output disabled, so the countdown starts exactly when
        // the high byte of the count is written and stays silent.
        unsafe {
            let control = inb(SPEAKER_CONTROL);
            outb(SPEAKER_CONTROL, (control & !SPEAKER_DATA) | SPEAKER_GATE);
            outb(COMMAND, COMMAND_CHANNEL2_ONE_SHOT);
            outb(CHANNEL2_DATA, count as u8);
        }
        Self { count }
    }

    /// Starts the countdown.
    pub fn start(&self) {
        // SAFETY: completes the count written in `prepare`.
        unsafe { outb(CHANNEL2_DATA, (self.count >> 8) as u8) };
    }

    /// Returns whether the countdown has reached zero.
    pub fn expired(&self) -> bool {
        // SAFETY: reading port B has no side effects.
        unsafe { inb(SPEAKER_CONTROL) & SPEAKER_OUTPUT != 0 }
    }

    /// Duration of the countdown in PIT clock periods.
    pub fn count(&self) -> u64 {
        self.count as u64
    }
}

impl Drop for OneShot {
    fn drop(&mut self) {
        // SAFETY: closes the gate again, which stops channel 2.
        unsafe {
            let control = inb(SPEAKER_CONTROL);
            outb(SPEAKER_CONTROL, control & !(SPEAKER_GATE | SPEAKER_DATA));
        }
    }
}
