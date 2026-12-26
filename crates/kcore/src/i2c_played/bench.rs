//! Somebody who drives the played controller for the tests, as the kernel drives a real one.

use std::cell::RefCell;

use super::{Hand, Pad, Played};
use crate::designware::{Clock, Controller, Fault, Progress, Registers, Reset, Speed, Unfit, has_interrupted, let_interrupt, stop};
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
        Self { played: RefCell::new(played), controller: None, address: 0x2C, is_late_by: 0, now_us: 0, ends_ms: u64::MAX }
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

    /// Lets bytes go over the wire until the controller interrupts. Returns whether it does.
    fn wait(&mut self) -> bool {
        let played = self.played.get_mut();
        while !played.interrupts() {
            if !played.go_on() {
                return false;
            }
            self.now_us += BYTE_US;
        }
        for _ in 0..self.is_late_by {
            played.go_on();
        }
        assert!(has_interrupted(&self.played));
        assert!(!self.played.get_mut().interrupts(), "it interrupts although nobody lets it");
        true
    }

    pub fn exchange_with(&mut self, address: u16, write: &[u8], read: &mut [u8]) -> Result<(), Fault> {
        let mut transfer = self.controller.unwrap().begin(&self.played, address, write, read)?;
        let result = loop {
            match transfer.go_on(&self.played) {
                Ok(Progress::Done) => break Ok(()),
                Ok(Progress::Waits(events)) => {
                    let_interrupt(&self.played, events);
                    if !self.wait() {
                        break Err(transfer.too_late(&self.played));
                    }
                }
                Err(fault) => break Err(fault),
            }
        };
        stop(&self.played, result.is_ok());
        result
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

impl Bus for Bench {
    fn exchange(&mut self, write: &[u8], read: &mut [u8]) -> Result<(), Fault> {
        self.exchange_with(self.address, write, read)
    }

    fn rest(&mut self, ms: u64) -> bool {
        self.now_us += ms * 1_000;
        self.now_ms() < self.ends_ms
    }
}
