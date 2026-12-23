//! An adapter and the devices around it, played for the tests.
//!
//! What is here was written from the specification and not from the rest of the
//! crate: the numbers of commands and events stand here a second time, and
//! nothing is shared. A mistake would have to be made twice to go unseen. It
//! needs nothing but `alloc`, so that the USB lab of the runner can play the same
//! adapter to the whole system.

pub mod adapter;

use alloc::string::String;
use alloc::vec::Vec;

/// A device around the adapter.
#[derive(Debug, Clone)]
pub struct Device {
    /// In the order in which it is sent.
    pub address: [u8; 6],
    pub class: u32,
    pub name: Vec<u8>,
    /// In dBm.
    pub strength: i8,
    /// It is switched on and near.
    pub is_there: bool,
    /// It answers those who look for devices.
    pub is_visible: bool,
    /// It says its name at once, and not only when it is asked.
    pub tells_name: bool,
}

impl Device {
    pub fn new(last: u8, class: u32, name: &str) -> Self {
        Self {
            address: [last, 0x00, 0x00, 0x5D, 0x88, 0x34],
            class,
            name: String::from(name).into_bytes(),
            strength: -50,
            is_there: true,
            is_visible: true,
            tells_name: true,
        }
    }
}

/// Something the adapter says to the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Event(Vec<u8>),
}

/// Numbers that look like chance and are the same in every run.
#[derive(Debug, Clone)]
pub struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }

    /// Below `end`, which is not zero.
    pub fn below(&mut self, end: usize) -> usize {
        self.next() as usize % end
    }
}
