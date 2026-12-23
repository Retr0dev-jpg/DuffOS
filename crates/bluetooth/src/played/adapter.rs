//! The adapter.

use alloc::vec;
use alloc::vec::Vec;

use super::{Device, Said};

/// How an adapter answers a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manner {
    AsItShould,
    /// With this error.
    Refuses(u8),
    Silent,
}

/// What kind of adapter it is.
#[derive(Debug, Clone)]
pub struct Make {
    pub address: [u8; 6],
    pub version: u8,
    pub maker: u16,
    pub features: u64,
    /// How it answers which command, where that is not as it should.
    pub manners: Vec<(u16, Manner)>,
    /// And all that are not in this list, if there is one.
    pub knows_only: Option<(Vec<u16>, Manner)>,
    /// It says after its first answer that it has no room for a command, and
    /// never that it has room again.
    pub forgets_room: bool,
    /// It stops answering after so many commands.
    pub dies_after: Option<usize>,
}

/// What a stick with a CSR8510 says that it can do.
const FEATURES: u64 = 0x875B_FFDB_FE8F_FFFF;
/// The same without telling strength, extended inquiry and simple pairing.
const OLD_FEATURES: u64 = FEATURES & !(1 << 30 | 1 << 48 | 1 << 51);

impl Make {
    /// Bluetooth 4.0, as a stick with a CSR8510 has it.
    pub fn modern() -> Self {
        Self {
            address: [0x13, 0x71, 0xDA, 0x7D, 0x1A, 0x00],
            version: 6,
            maker: 10,
            features: FEATURES,
            manners: Vec::new(),
            knows_only: None,
            forgets_room: false,
            dies_after: None,
        }
    }

    /// Bluetooth 2.0.
    pub fn old() -> Self {
        Self {
            version: 3,
            features: OLD_FEATURES,
            ..Self::modern()
        }
    }

    pub fn with(mut self, opcode: u16, manner: Manner) -> Self {
        self.manners.push((opcode, manner));
        self
    }

    fn manner(&self, opcode: u16) -> Manner {
        let own = self.manners.iter().find(|&&(which, _)| which == opcode).map(|&(_, manner)| manner);
        match (&self.knows_only, own) {
            (_, Some(manner)) => manner,
            (Some((known, manner)), None) if !known.contains(&opcode) => *manner,
            _ => Manner::AsItShould,
        }
    }
}

/// An adapter with devices around it.
#[derive(Debug)]
pub struct Adapter {
    pub make: Make,
    pub devices: Vec<Device>,
    now: u64,
    /// What it will say, and when.
    due: Vec<(u64, Said)>,
    /// The numbers of the commands it was given.
    pub heard: Vec<u16>,
    /// It is looking for devices until then.
    inquiry_until: u64,
    /// What it was told to do.
    pub event_mask: u64,
    pub inquiry_mode: u8,
    pub simple_pairing: bool,
    pub name: Vec<u8>,
    pub class: u32,
}

impl Adapter {
    pub fn new(make: Make, devices: Vec<Device>) -> Self {
        Self {
            make,
            devices,
            now: 0,
            due: Vec::new(),
            heard: Vec::new(),
            inquiry_until: 0,
            event_mask: 0x1FFF_FFFF_FFFF,
            inquiry_mode: 0,
            simple_pairing: false,
            name: Vec::new(),
            class: 0,
        }
    }

    pub fn set_time(&mut self, now: u64) {
        self.now = now;
    }

    /// The next thing it says by now.
    pub fn say(&mut self) -> Option<Said> {
        let soonest = (0..self.due.len()).min_by_key(|&index| self.due[index].0)?;
        (self.due[soonest].0 <= self.now).then(|| self.due.remove(soonest).1)
    }

    pub fn say_in(&mut self, ms: u64, what: Said) {
        self.due.push((self.now + ms, what));
    }

    /// Says an event, unless it was told not to.
    pub fn event_in(&mut self, ms: u64, code: u8, parameters: &[u8]) {
        if self.event_mask >> (code - 1) & 1 != 0 {
            let mut bytes = vec![code, parameters.len() as u8];
            bytes.extend(parameters);
            self.say_in(ms, Said::Event(bytes));
        }
    }

    fn room(&self) -> u8 {
        u8::from(!(self.make.forgets_room && self.heard.len() == 1))
    }

    fn complete(&mut self, opcode: u16, status: u8, answer: &[u8]) {
        let [low, high] = opcode.to_le_bytes();
        let parameters = [&[self.room(), low, high, status], answer].concat();
        self.event_in(2, 0x0E, &parameters);
    }

    fn begun(&mut self, opcode: u16, status: u8) {
        let [low, high] = opcode.to_le_bytes();
        self.event_in(2, 0x0F, &[status, self.room(), low, high]);
    }

    /// Takes a command, as it comes over the control endpoint.
    pub fn command(&mut self, bytes: &[u8]) {
        let [low, high, length, parameters @ ..] = bytes else {
            panic!("a command of {} bytes", bytes.len());
        };
        assert_eq!(usize::from(*length), parameters.len(), "a command with a wrong length");
        let opcode = u16::from_le_bytes([*low, *high]);
        self.heard.push(opcode);
        if self.make.dies_after.is_some_and(|after| self.heard.len() > after) {
            return;
        }
        match self.make.manner(opcode) {
            Manner::AsItShould => self.obey(opcode, parameters),
            Manner::Refuses(status) if matches!(opcode, 0x0401 | 0x0419) => self.begun(opcode, status),
            Manner::Refuses(status) => self.complete(opcode, status, &[]),
            Manner::Silent => {}
        }
    }

    fn obey(&mut self, opcode: u16, parameters: &[u8]) {
        match (opcode, parameters) {
            // Reset.
            (0x0C03, []) => {
                self.due.clear();
                self.inquiry_until = 0;
                self.event_mask = 0x1FFF_FFFF_FFFF;
                self.inquiry_mode = 0;
                self.simple_pairing = false;
                self.complete(opcode, 0, &[]);
            }
            // What it is.
            (0x1001, []) => {
                let [maker_low, maker_high] = self.make.maker.to_le_bytes();
                let version = self.make.version;
                self.complete(opcode, 0, &[version, 0xBB, 0x22, version, maker_low, maker_high, 0xBB, 0x22]);
            }
            (0x1003, []) => self.complete(opcode, 0, &self.make.features.to_le_bytes()),
            (0x1009, []) => self.complete(opcode, 0, &self.make.address.clone()),
            // How it is to be.
            (0x0C01, mask) => {
                self.event_mask = u64::from_le_bytes(mask.try_into().unwrap());
                self.complete(opcode, 0, &[]);
            }
            (0x0C56, &[on @ 0..=1]) if self.make.features >> 51 & 1 != 0 => {
                self.simple_pairing = on == 1;
                self.complete(opcode, 0, &[]);
            }
            (0x0C45, &[mode @ 0..=2]) => {
                self.inquiry_mode = mode;
                self.complete(opcode, 0, &[]);
            }
            (0x0C13, name) if name.len() == 248 => {
                self.name = name.iter().copied().take_while(|&byte| byte != 0).collect();
                self.complete(opcode, 0, &[]);
            }
            (0x0C24, &[low, middle, high]) => {
                self.class = u32::from_le_bytes([low, middle, high, 0]);
                self.complete(opcode, 0, &[]);
            }
            // Looking for devices: the general inquiry, a time, any number.
            (0x0401, &[0x33, 0x8B, 0x9E, units @ 1..=0x30, 0]) => {
                if self.now < self.inquiry_until {
                    return self.begun(opcode, 0x0C);
                }
                self.begun(opcode, 0);
                self.begin_inquiry(units);
            }
            (0x0402, []) => {
                let status = if self.now < self.inquiry_until { 0 } else { 0x0C };
                self.inquiry_until = 0;
                self.due.retain(|(_, said)| !matches!(said, Said::Event(bytes) if matches!(bytes[0], 0x01 | 0x02 | 0x22 | 0x2F)));
                self.complete(opcode, status, &[]);
            }
            // A name.
            (0x0419, &[a, b, c, d, e, f, _mode, 0, _, _]) => {
                self.begun(opcode, 0);
                self.ask_name([a, b, c, d, e, f]);
            }
            (0x041A, address) if address.len() == 6 => {
                self.due.retain(|(_, said)| !matches!(said, Said::Event(bytes) if bytes[0] == 0x07));
                self.complete(opcode, 0, address);
            }
            _ => self.complete(opcode, 0x01, &[]),
        }
    }

    fn begin_inquiry(&mut self, units: u8) {
        let mode = self.inquiry_mode;
        let seen: Vec<Device> = self.devices.iter().filter(|device| device.is_there && device.is_visible).cloned().collect();
        for (place, device) in seen.iter().enumerate() {
            let class = &device.class.to_le_bytes()[..3];
            // A device is mostly found several times in one inquiry.
            for again in 0..2 {
                let at = 300 + 40 * place as u64 % 2500 + 1900 * again;
                let head = [&[1][..], &device.address, &[2, 0]].concat();
                let strength = device.strength as u8;
                match mode {
                    0 => self.event_in(at, 0x02, &[&head[..], &[0], class, &[0x34, 0x12]].concat()),
                    1 => self.event_in(at, 0x22, &[&head[..], class, &[0x34, 0x12, strength]].concat()),
                    _ => {
                        let mut parameters = [&head[..], class, &[0x34, 0x12, strength]].concat();
                        // What it can do, and its name.
                        parameters.extend([3, 0x03, 0x24, 0x11]);
                        if device.tells_name {
                            let name = &device.name[..device.name.len().min(200)];
                            let kind = if name.len() < device.name.len() { 0x08 } else { 0x09 };
                            parameters.extend([name.len() as u8 + 1, kind]);
                            parameters.extend(name);
                        }
                        parameters.resize(255, 0);
                        self.event_in(at, 0x2F, &parameters);
                    }
                }
            }
        }
        let length = u64::from(units) * 1280;
        self.inquiry_until = self.now + length;
        self.event_in(length, 0x01, &[0]);
    }

    fn ask_name(&mut self, address: [u8; 6]) {
        match self.devices.iter().find(|device| device.address == address && device.is_there) {
            Some(device) => {
                let mut name = device.name.clone();
                name.resize(248, 0);
                self.event_in(700, 0x07, &[&[0][..], &address, &name].concat());
            }
            None => self.event_in(5120, 0x07, &[&[0x04][..], &address, &[0; 248]].concat()),
        }
    }
}
