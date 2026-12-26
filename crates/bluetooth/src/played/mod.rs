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

/// What a small keyboard says of its reports: number 1 has six keys and the
/// lights, number 3 keys for the volume.
pub const KEYS: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08,
    0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x05, 0x08, 0x19, 0x01, 0x29, 0x03, 0x95, 0x03, 0x75, 0x01, 0x91, 0x02, 0x95, 0x01,
    0x75, 0x05, 0x91, 0x01, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x25, 0x65, 0x95, 0x06, 0x75, 0x08, 0x81, 0x00, 0xC0, 0x05, 0x0C, 0x09,
    0x01, 0xA1, 0x01, 0x85, 0x03, 0x09, 0xE9, 0x09, 0xEA, 0x09, 0xE2, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x03, 0x81, 0x02, 0x95,
    0x05, 0x81, 0x01, 0xC0,
];
/// What a mouse says of them: number 2 has five buttons, the way as numbers of
/// 16 bits, and a wheel.
pub const POINTER: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x02, 0x09, 0x01, 0xA1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x05, 0x15, 0x00, 0x25, 0x01,
    0x75, 0x01, 0x95, 0x05, 0x81, 0x02, 0x75, 0x03, 0x95, 0x01, 0x81, 0x01, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x16, 0x01, 0x80, 0x26,
    0xFF, 0x7F, 0x75, 0x10, 0x95, 0x02, 0x81, 0x06, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06, 0xC0, 0xC0,
];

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
    /// It changes a byte, a length or the order of what it says, each of them once in so many
    /// times.
    Garbles { seed: u64, one_in: usize },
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
    /// What it tells everybody over Bluetooth Low Energy, by itself and when it is
    /// asked for more: pieces with a length and a type.
    pub low_energy: Option<[Vec<u8>; 2]>,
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
            low_energy: None,
        }
    }

    /// One that only speaks Bluetooth Low Energy. `looks` is the number of what it
    /// says that it looks like.
    pub fn low_energy(last: u8, looks: u16, name: &str) -> Self {
        let [low, high] = looks.to_le_bytes();
        // Its flags say that everybody may find it and that it knows nothing else;
        // the service is the one of input devices.
        let itself = [0x02, 0x01, 0x06, 0x03, 0x19, low, high, 0x03, 0x03, 0x12, 0x18].to_vec();
        let more = [&[name.len() as u8 + 1, 0x09][..], name.as_bytes()].concat();
        Self {
            is_visible: false,
            answers: false,
            low_energy: Some([itself, more]),
            ..Self::new(last, 0, name)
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
    pub fn roll(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }

    /// Below `end`, which is not zero.
    pub fn below(&mut self, end: usize) -> usize {
        self.roll() as usize % end
    }
}
