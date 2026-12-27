//! An I2C controller and a touchpad that are played, for the tests: nothing that the test
//! machines emulate has either.
//!
//! [`Played`] is a DesignWare controller as its driver sees it, register by register, with the
//! devices on its bus ([`Pad`]). Time does not pass by itself in it: [`Played::go_on`] lets a byte
//! go over the wire. So a test decides how quickly the bus is compared to the processor,
//! and the kernel of a test build has it go on whenever it looks (`drivers/i2c/played.rs`
//! there).
//!
//! It is a strict one. What a driver may not do with a real controller it counts
//! ([`Played::mistakes`]): to give a command where there is no room, to let bytes come when nobody
//! has room for them, to change the address or the speed while it is on, to break off what is over.
//! What can go wrong with a real one can be told to happen ([`Trouble`], and [`Habits`] for the device).
//!
//! Like the driver, this was written from what others say about the controller, so the two of them
//! can be wrong together. Only a real one can show that.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::designware::{DESIGNWARE, command, event, register};

#[cfg(test)]
pub(crate) mod bench;
mod pad;

pub use pad::{Hand, Habits, Pad};

/// Where the private registers of the chipset hold the controller in its reset.
const RESET_WHOLE: usize = 0x204;
const RESET_LET_GO: usize = 0x804;
/// What the counts of the clock are after a reset: high and low, at 100 and at 400 kHz.
const COUNTS: [u32; 4] = [0x0190, 0x01D6, 0x003C, 0x0082];
const VERSION: u32 = 0x3230_302A;

/// Reasons for which a transfer is broken off.
mod reason {
    pub const NO_ADDRESS: u32 = 1 << 0;
    pub const NO_DATA: u32 = 1 << 3;
    pub const LOST: u32 = 1 << 12;
    pub const USER: u32 = 1 << 16;
}

/// What is wrong with a controller or its bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Trouble {
    #[default]
    None,
    /// All registers read as ones.
    Asleep,
    /// It is another kind of controller.
    Another,
    /// It does not switch itself off.
    Stuck,
    /// Somebody holds the clock down: nothing goes over the wire any more.
    Held,
    /// The same after so many bytes of the next transfer.
    HeldAfter(usize),
    /// Somebody else speaks after so many bytes of the next transfer. Once.
    LostAfter(usize),
}

/// What the wire is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wire {
    Free,
    /// The device with this number in the list is spoken to, or listened to.
    Writing(usize),
    Reading(usize),
}

pub struct Played {
    /// How deep the queues of the controller are.
    commands: usize,
    bytes: usize,
    pub trouble: Trouble,
    pub pads: Vec<Pad>,
    /// It takes it for the end of a transfer when no command waits, and does not hold the clock until
    /// there is one.
    ends_when_empty: bool,
    /// It is held in a reset until it is let go through the register at this place.
    in_reset: Option<usize>,
    control: u32,
    target: u16,
    counts: [u32; 4],
    hold: u32,
    mask: u32,
    thresholds: [u32; 2],
    is_on: bool,
    /// It was told to break a transfer off and cannot, because somebody holds the clock down.
    is_breaking_off: bool,
    /// The events that stay until they are forgotten: that a transfer was broken off, and that the
    /// bus is free again.
    stays: u32,
    reasons: u32,
    waiting: VecDeque<u32>,
    came: VecDeque<u8>,
    wire: Wire,
    /// So many bytes have gone over it since it was free.
    gone_over: usize,
    /// What a driver may not do and has done.
    pub mistakes: Vec<&'static str>,
}

impl Played {
    /// A controller with queues of this depth.
    pub fn new(commands: usize, bytes: usize) -> Self {
        Self {
            commands,
            bytes,
            trouble: Trouble::None,
            pads: Vec::new(),
            ends_when_empty: false,
            in_reset: None,
            control: 0x7F,
            target: 0x55,
            counts: COUNTS,
            hold: 1,
            mask: 0x8FF,
            thresholds: [0; 2],
            is_on: false,
            is_breaking_off: false,
            stays: 0,
            reasons: 0,
            waiting: VecDeque::new(),
            came: VecDeque::new(),
            wire: Wire::Free,
            gone_over: 0,
            mistakes: Vec::new(),
        }
    }

    /// One that waits for nobody.
    pub fn that_ends_when_empty(mut self) -> Self {
        self.ends_when_empty = true;
        self
    }

    /// One that is held in the reset of a chipset from 2015 on.
    pub fn in_reset(mut self) -> Self {
        self.in_reset = Some(RESET_WHOLE);
        self
    }

    /// One that is held in that of a chipset before.
    pub fn in_old_reset(mut self) -> Self {
        self.in_reset = Some(RESET_LET_GO);
        self
    }

    /// The firmware has set the clock up: high and low at 400 kHz, and how long the data stays.
    pub fn set_up_by_firmware(mut self, high: u16, low: u16, hold: u16) -> Self {
        (self.counts[2], self.counts[3], self.hold) = (high.into(), low.into(), hold.into());
        self
    }

    pub fn with(mut self, pad: Pad) -> Self {
        self.pads.push(pad);
        self
    }

    /// High and low as they are now at the speed that is chosen, and how long the data stays.
    pub fn clock(&self) -> (u32, u32, u32) {
        let at = if self.control >> 1 & 3 == 1 { 0 } else { 2 };
        (self.counts[at], self.counts[at + 1], self.hold)
    }

    fn mistake(&mut self, what: &'static str) {
        if !self.mistakes.contains(&what) {
            self.mistakes.push(what);
        }
    }

    fn raised(&self) -> u32 {
        let mut raised = self.stays;
        if self.is_on && self.waiting.len() <= self.thresholds[1] as usize {
            raised |= event::WANTS_COMMANDS;
        }
        if self.came.len() > self.thresholds[0] as usize {
            raised |= event::RECEIVED;
        }
        raised
    }

    /// Whether the controller pulls its line.
    pub fn interrupts(&self) -> bool {
        self.in_reset.is_none() && self.trouble != Trouble::Asleep && self.raised() & self.mask != 0
    }

    pub fn read(&mut self, register: usize) -> u32 {
        if self.trouble == Trouble::Asleep {
            return u32::MAX;
        }
        if self.in_reset.is_some() {
            return 0;
        }
        match register {
            register::CONTROL => self.control,
            register::TARGET => self.target.into(),
            register::DATA_COMMAND => self.came.pop_front().unwrap_or_default().into(),
            register::STANDARD_HIGH => self.counts[0],
            register::STANDARD_LOW => self.counts[1],
            register::FAST_HIGH => self.counts[2],
            register::FAST_LOW => self.counts[3],
            register::INTERRUPTS => self.raised() & self.mask,
            register::INTERRUPT_MASK => self.mask,
            register::RAW_INTERRUPTS => self.raised(),
            register::RECEIVE_THRESHOLD => self.thresholds[0],
            register::COMMAND_THRESHOLD => self.thresholds[1],
            register::CLEAR_ALL => {
                self.stays = 0;
                self.reasons = 0;
                1
            }
            register::CLEAR_ABORT => {
                self.stays &= !event::ABORT;
                self.reasons = 0;
                1
            }
            register::ENABLE => u32::from(self.is_on) | u32::from(self.is_breaking_off) << 1,
            register::IS_ENABLED => (self.is_on || self.trouble == Trouble::Stuck).into(),
            register::COMMANDS_WAITING => self.waiting.len() as u32,
            register::BYTES_WAITING => self.came.len() as u32,
            register::HOLD => self.hold,
            register::ABORT_SOURCE => self.reasons,
            register::PARAMETERS => (self.commands as u32 - 1) << 16 | (self.bytes as u32 - 1) << 8,
            register::VERSION => VERSION,
            register::TYPE if self.trouble == Trouble::Another => 0x1234_5678,
            register::TYPE => DESIGNWARE,
            _ => 0,
        }
    }

    pub fn write(&mut self, register: usize, value: u32) {
        if self.trouble == Trouble::Asleep {
            return;
        }
        match (self.in_reset, register) {
            (None | Some(RESET_WHOLE), RESET_WHOLE) if value == 0 => return self.begin_anew(RESET_WHOLE),
            (Some(RESET_WHOLE), RESET_WHOLE) if value & 3 == 3 => return self.in_reset = None,
            (Some(RESET_LET_GO), RESET_LET_GO) if value & 3 == 3 => return self.in_reset = None,
            (Some(_), _) => return,
            (None, _) => {}
        }
        // The controller does not take these while it is on.
        let only_off = [
            register::CONTROL,
            register::TARGET,
            register::STANDARD_HIGH,
            register::STANDARD_LOW,
            register::FAST_HIGH,
            register::FAST_LOW,
            register::HOLD,
        ];
        if self.is_on && only_off.contains(&register) {
            return self.mistake("something was set up while the controller was on");
        }
        match register {
            register::CONTROL => self.control = value,
            register::TARGET => self.target = value as u16 & 0x3FF,
            register::STANDARD_HIGH => self.counts[0] = value,
            register::STANDARD_LOW => self.counts[1] = value,
            register::FAST_HIGH => self.counts[2] = value,
            register::FAST_LOW => self.counts[3] = value,
            register::INTERRUPT_MASK => self.mask = value,
            register::RECEIVE_THRESHOLD => self.thresholds[0] = value,
            register::COMMAND_THRESHOLD => self.thresholds[1] = value,
            register::HOLD => self.hold = value,
            register::DATA_COMMAND => self.command(value),
            register::ENABLE => self.switch(value),
            _ => {}
        }
    }

    /// The controller is put into its reset, where it forgets everything.
    fn begin_anew(&mut self, at: usize) {
        let fresh = Self::new(self.commands, self.bytes);
        let (pads, mistakes) = (core::mem::take(&mut self.pads), core::mem::take(&mut self.mistakes));
        *self = Self { in_reset: Some(at), ends_when_empty: self.ends_when_empty, trouble: self.trouble, pads, mistakes, ..fresh };
    }

    fn command(&mut self, command: u32) {
        if !self.is_on {
            self.mistake("a command was given while the controller was off");
        } else if self.stays & event::ABORT != 0 {
            // It forgets commands until somebody has seen that the transfer was broken off.
        } else if self.waiting.len() == self.commands {
            self.mistake("a command was given where there was no room");
        } else {
            self.waiting.push_back(command);
        }
    }

    fn switch(&mut self, value: u32) {
        let (on, is_to_break_off) = (value & 1 != 0, value & 2 != 0);
        if on && is_to_break_off && self.is_on {
            // Whether a real one then forgets that it was told is not known.
            if self.stays & event::STOP != 0 {
                self.mistake("a transfer was to be broken off that was over");
            }
            self.is_breaking_off = self.trouble == Trouble::Held;
            if !self.is_breaking_off {
                self.break_off(reason::USER);
            }
        }
        if !on {
            // In the middle of a transfer the device is left with the wire in its hand.
            if self.wire != Wire::Free && self.trouble != Trouble::Held {
                self.mistake("the controller was switched off in the middle of a transfer");
            }
            self.wire = Wire::Free;
            self.gone_over = 0;
            self.is_breaking_off = false;
            self.waiting.clear();
            self.came.clear();
            self.stays = 0;
            self.reasons = 0;
        }
        self.is_on = on;
    }

    fn break_off(&mut self, reason: u32) {
        self.waiting.clear();
        self.reasons |= reason;
        self.stays |= event::ABORT;
        self.end();
    }

    /// The bus is let go.
    fn end(&mut self) {
        if let Wire::Writing(at) | Wire::Reading(at) = self.wire {
            self.pads[at].end();
        }
        self.wire = Wire::Free;
        self.gone_over = 0;
        self.stays |= event::STOP;
    }

    /// Lets one byte go over the wire, if there is a command for one. Returns whether there was.
    pub fn go_on(&mut self) -> bool {
        match self.trouble {
            Trouble::Held | Trouble::Asleep => return false,
            Trouble::HeldAfter(bytes) if self.gone_over == bytes && !self.waiting.is_empty() => {
                self.trouble = Trouble::Held;
                return false;
            }
            Trouble::LostAfter(bytes) if self.gone_over == bytes && !self.waiting.is_empty() => {
                self.trouble = Trouble::None;
                self.break_off(reason::LOST);
                return true;
            }
            _ => {}
        }
        let Some(command) = self.waiting.pop_front() else {
            if self.ends_when_empty && self.wire != Wire::Free {
                self.end();
            }
            return false;
        };
        let is_read = command & command::READ != 0;
        let is_same = match self.wire {
            Wire::Free => false,
            Wire::Writing(_) => !is_read && command & command::RESTART == 0,
            Wire::Reading(_) => is_read && command & command::RESTART == 0,
        };
        if !is_same {
            let is_new = self.wire == Wire::Free;
            let Some(at) = self.pads.iter_mut().position(|pad| pad.is_called(self.target, is_read, is_new)) else {
                self.break_off(reason::NO_ADDRESS);
                return true;
            };
            self.wire = if is_read { Wire::Reading(at) } else { Wire::Writing(at) };
        }
        self.gone_over += 1;
        match self.wire {
            Wire::Reading(at) => {
                let byte = self.pads[at].read();
                if self.came.len() == self.bytes {
                    self.mistake("a byte came for which there was no room");
                } else {
                    self.came.push_back(byte);
                }
            }
            Wire::Writing(at) => {
                if !self.pads[at].write(command as u8) {
                    self.break_off(reason::NO_DATA);
                    return true;
                }
            }
            Wire::Free => {}
        }
        if command & command::STOP != 0 {
            self.end();
        }
        true
    }
}
