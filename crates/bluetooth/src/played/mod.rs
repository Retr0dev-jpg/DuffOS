//! An adapter and the devices around it, played for the tests.
//!
//! What is here was written from the specification and not from the rest of the
//! crate: the numbers of commands and events stand here a second time, and
//! nothing is shared. A mistake would have to be made twice to go unseen. It
//! needs nothing but `alloc`, so that the USB lab of the runner can play the same
//! adapter to the whole system.

pub mod adapter;
pub mod far;

use alloc::string::String;
use alloc::vec::Vec;

use far::Habits;

/// What a device has to pair with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Nothing at all.
    Plain,
    /// A display and two keys, for yes and no.
    Compares,
    /// Keys, on which a number is typed.
    Types,
    /// It is older than Bluetooth 2.1 and always has the same code.
    FixedCode(&'static str),
    /// It is as old, and a code is typed on it.
    TypedCode,
    /// It does not want to be paired now.
    Refuses,
}

/// How a device misbehaves on a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It ends the connection after so many frames that it has heard.
    Leaves { after: usize },
    /// It says nothing more after so many frames, and the connection stays.
    FallsSilent { after: usize },
    /// It changes a byte, a length or the order of what it says, now and then.
    Garbles { seed: u64 },
}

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
    pub way: Way,
    /// The key it has in common with a computer.
    pub key: Option<[u8; 16]>,
    /// It takes a connection when it is called.
    pub answers: bool,
    /// How many bytes of a key it wants to use.
    pub key_bytes: u8,
    pub habits: Habits,
    pub fault: Option<Fault>,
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
            way: Way::Plain,
            key: None,
            answers: true,
            key_bytes: 16,
            habits: Habits {
                piece: 100,
                // The longest frame it takes: 185 bytes; and that it never gives
                // up what it cannot send at once.
                options: [0x01, 0x02, 0xB9, 0x00, 0x02, 0x02, 0xFF, 0xFF].to_vec(),
                opens_itself: true,
                ..Habits::default()
            },
            fault: None,
        }
    }
}

/// Something the adapter says to the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Event(Vec<u8>),
    Data(Vec<u8>),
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
