//! Somebody who drives the played controller for the tests, as the kernel drives a real one.

use std::cell::RefCell;

use super::{Hand, Pad, Played};
use crate::designware::{Clock, Controller, Fault, Registers, Reset, Speed, Unfit, Wait, Waiter, has_interrupted, let_interrupt};
use crate::i2c_hid::Bus;

/// So long a byte takes on a bus of 400 kHz, in microseconds.
const BYTE_US: u64 = 23;

pub struct Bench {
    pub played: RefCell<Played>,
    pub controller: Option<Controller>,
    /// Which device is spoken to.
    pub address: u16,
    /// So many bytes go over the wire before somebody looks at an interrupt.
    pub is_late_by: usize,
    /// The other tasks take so long in between.
    pub others_ms: u64,
    /// How often somebody was in a hurry.
    pub hurried: usize,
    pub now_us: u64,
    /// The computer is switched off at this time.
    pub ends_ms: u64,
}

impl Registers for RefCell<Played> {
    fn read(&self, register: usize) -> u32 {
        self.borrow_mut().read(register)
    }

    fn write(&self, register: usize, value: u32) {
        self.borrow_mut().write(register, value);
    }
}

impl Bench {
    pub fn new(played: Played) -> Self {
        Self { played: RefCell::new(played), controller: None, address: 0x2C, is_late_by: 0, others_ms: 0, hurried: 0, now_us: 0, ends_ms: u64::MAX }
    }

    /// One with a single device, as every other test wants it.
    pub fn with_pad(pad: Pad) -> Self {
        let mut bench = Self::new(Played::new(64, 64).with(pad));
        bench.start(Reset::None, None).unwrap();
        bench
    }

    pub fn start(&mut self, reset: Reset, said: Option<Clock>) -> Result<Controller, Unfit> {
        let controller = Controller::start(&self.played, reset, Speed::Fast, said)?;
        self.controller = Some(controller);
        Ok(controller)
    }

    pub fn exchange_with(&mut self, address: u16, write: &[u8], read: &mut [u8]) -> Result<(), Fault> {
        let Self { played, controller, is_late_by, others_ms, hurried, now_us, .. } = self;
        let mut turns = Turns { played, is_late_by: *is_late_by, others_ms: *others_ms, hurried, now_us };
        controller.unwrap().exchange(played, &mut turns, address, write, read)
    }

    pub fn pad(&mut self) -> &mut Pad {
        &mut self.played.get_mut().pads[0]
    }

    pub fn now_ms(&self) -> u64 {
        self.now_us / 1_000
    }

    /// The pad looks at the hand, and ten milliseconds pass.
    pub fn look(&mut self, hand: Hand) {
        let scan = (self.now_us / 100) as u16;
        self.pad().look(hand, scan);
        self.now_us += 10_000;
    }

    /// Nobody has done anything that must not be done.
    pub fn assert_clean(&mut self) {
        let played = self.played.get_mut();
        assert!(played.mistakes.is_empty(), "{:?}", played.mistakes);
        assert!(played.pads.iter().all(|pad| pad.confused == 0), "a device was told nonsense");
    }
}

/// What happens between two looks at a transfer.
pub struct Turns<'a> {
    pub played: &'a RefCell<Played>,
    pub is_late_by: usize,
    pub others_ms: u64,
    pub hurried: &'a mut usize,
    pub now_us: &'a mut u64,
}

impl Waiter for Turns<'_> {
    fn now_ms(&self) -> u64 {
        *self.now_us / 1_000
    }

    /// Lets bytes go over the wire until the controller interrupts, or for a while if it does not.
    fn wait(&mut self, wait: Wait) {
        let mut go_on = || {
            *self.now_us += BYTE_US;
            self.played.borrow_mut().go_on()
        };
        let events = match wait {
            Wait::Hurry => {
                *self.hurried += 1;
                go_on();
                return;
            }
            Wait::For(events) => events,
        };
        let_interrupt(self.played, events);
        while !self.played.borrow().interrupts() {
            if !go_on() && !self.played.borrow().interrupts() {
                // Nobody interrupts, so somebody looks after a while.
                *self.now_us += 10_000;
                return;
            }
        }
        for _ in 0..self.is_late_by {
            go_on();
        }
        *self.now_us += self.others_ms * 1_000;
        assert!(has_interrupted(self.played));
        assert!(!self.played.borrow().interrupts(), "it interrupts although nobody lets it");
    }
}

impl Bus for Bench {
    fn exchange(&mut self, write: &[u8], read: &mut [u8]) -> Result<(), Fault> {
        self.exchange_with(self.address, write, read)
    }

    fn rest(&mut self, ms: u64) -> bool {
        self.now_us += ms * 1_000;
        self.now_ms() < self.ends_ms
    }
}
