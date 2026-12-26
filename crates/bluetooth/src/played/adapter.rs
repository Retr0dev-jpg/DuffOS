//! The adapter.

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use super::far::Far;
use super::{Device, Dice, Fault, Said, Way};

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
    /// Data gets to the computer before the event that announces it.
    pub is_hasty: bool,
    /// So many times both ends begin at once to show who they are.
    pub collisions: u8,
}

/// What a stick with a CSR8510 says that it can do.
const FEATURES: u64 = 0x875B_FFDB_FE8F_FFFF;
/// The same without telling strength, extended inquiry, simple pairing and Low
/// Energy.
const OLD_FEATURES: u64 = FEATURES & !(1 << 30 | 1 << 38 | 1 << 48 | 1 << 51);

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
            is_hasty: false,
            collisions: 0,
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

/// How many bytes and how many packets it takes, as a CSR8510 says it, and how
/// many bytes it hands over at once: few, so that every frame comes in pieces.
const PACKET_BYTES: u16 = 310;
const PACKETS: u16 = 10;
const SMALL_PACKET_BYTES: usize = 27;

/// How long after a name that is not wanted any more it is free for something else.
const BUSY_MS: u64 = 30;
/// How long it waits for a sign of a device as long as nobody says anything else, in units
/// of 0.625 ms.
const LOST_AFTER: u16 = 0x7D00;

/// A connection to a device.
#[derive(Debug)]
struct Line {
    handle: u16,
    device: usize,
    /// The device leads, and this end follows it.
    is_led: bool,
    lost_after: u16,
    is_encrypted: bool,
    /// What was compared or typed counts for this number.
    number: u32,
    /// The code that the computer has given for an old device.
    code: Option<Vec<u8>>,
    far: Far,
    /// The frame that comes from the computer, so far.
    frame: Vec<u8>,
    /// Packets from the computer that have not left yet.
    held: u16,
    /// How many frames the device has heard.
    heard: usize,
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
    /// It listens to devices that speak Bluetooth Low Energy, once it was told how.
    is_listening: bool,
    knows_how_to_listen: bool,
    /// What it was told to do.
    pub event_mask: u64,
    pub inquiry_mode: u8,
    pub simple_pairing: bool,
    pub name: Vec<u8>,
    pub class: u32,
    pub scan_enable: u8,
    pub policy: u16,
    /// It does nothing new before this time.
    busy_until: u64,
    /// The device whose name it asks for.
    asking: Option<[u8; 6]>,
    /// The device that is being called, and one that has called and waits.
    calling: Option<[u8; 6]>,
    called: Option<usize>,
    lines: Vec<Line>,
    next_handle: u16,
    /// What it told a device the last time it ended a connection.
    pub ended_with: Option<u8>,
    /// The key that the next pairing makes, for whoever wants to look where it goes. Otherwise it
    /// is one by chance.
    pub key: Option<[u8; 16]>,
    dice: Dice,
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
            is_listening: false,
            knows_how_to_listen: false,
            event_mask: 0x1FFF_FFFF_FFFF,
            inquiry_mode: 0,
            simple_pairing: false,
            name: Vec::new(),
            class: 0,
            scan_enable: 0,
            policy: 0,
            busy_until: 0,
            asking: None,
            calling: None,
            called: None,
            lines: Vec::new(),
            next_handle: 0x47,
            ended_with: None,
            key: None,
            dice: Dice(99),
        }
    }

    pub fn set_time(&mut self, now: u64) {
        self.now = now;
    }

    /// The next thing it says by now.
    pub fn say(&mut self) -> Option<Said> {
        let soonest = (0..self.due.len()).min_by_key(|&index| self.due[index].0)?;
        if self.due[soonest].0 > self.now {
            return None;
        }
        let said = self.due.remove(soonest).1;
        if let Said::Event(bytes) = &said
            && bytes[0] == 0x03
            && self.calling.is_some_and(|address| bytes[5..11] == address)
        {
            // The call has led to something, or to nothing.
            self.calling = None;
        }
        if matches!(&said, Said::Event(bytes) if bytes[0] == 0x07) {
            self.asking = None;
        }
        Some(said)
    }

    pub fn say_in(&mut self, ms: u64, what: Said) {
        self.due.push((self.now + ms, what));
    }

    /// Says an event, unless it was told not to. What becomes of a command, and that packets
    /// have left, it says in any case.
    pub fn event_in(&mut self, ms: u64, code: u8, parameters: &[u8]) {
        if matches!(code, 0x0E | 0x0F | 0x13) || self.event_mask >> (code - 1) & 1 != 0 {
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
            Manner::Refuses(status) if matches!(opcode, 0x0401 | 0x0405 | 0x0406 | 0x0409 | 0x040A | 0x0411 | 0x0413 | 0x0419) => {
                self.begun(opcode, status);
            }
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
                (self.is_listening, self.knows_how_to_listen) = (false, false);
                self.event_mask = 0x1FFF_FFFF_FFFF;
                self.inquiry_mode = 0;
                self.simple_pairing = false;
                self.scan_enable = 0;
                self.lines.clear();
                (self.calling, self.called, self.asking, self.busy_until) = (None, None, None, 0);
                self.complete(opcode, 0, &[]);
            }
            // What it is.
            (0x1001, []) => {
                let [maker_low, maker_high] = self.make.maker.to_le_bytes();
                let version = self.make.version;
                self.complete(opcode, 0, &[version, 0xBB, 0x22, version, maker_low, maker_high, 0xBB, 0x22]);
            }
            (0x1003, []) => self.complete(opcode, 0, &self.make.features.to_le_bytes()),
            (0x1005, []) => {
                let ([a, b], [c, d]) = (PACKET_BYTES.to_le_bytes(), PACKETS.to_le_bytes());
                self.complete(opcode, 0, &[a, b, 64, c, d, 8, 0]);
            }
            (0x1009, []) => self.complete(opcode, 0, &self.make.address.clone()),
            // How it is to be.
            (0x0C01, mask) => {
                let mask = u64::from_le_bytes(mask.try_into().unwrap());
                // Events that belong to something it cannot do: with the strength of a
                // signal, with what a device says of itself, for simple pairing, with
                // Low Energy.
                let later = [(30, 1 << 33), (48, 1 << 46), (51, 0x041F << 48), (38, 1 << 61)];
                // Those that come in any case have no bit.
                let has_no_bit = 1 << 13 | 1 << 14 | 1 << 18;
                let is_known = mask & has_no_bit == 0
                    && later.iter().all(|&(ability, events)| self.make.features >> ability & 1 != 0 || mask & events == 0);
                if is_known {
                    self.event_mask = mask;
                }
                self.complete(opcode, if is_known { 0 } else { 0x12 }, &[]);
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
            // Who may call it. Nobody is ever to find it.
            (0x0C1A, &[enable @ (0 | 2)]) => {
                self.scan_enable = enable;
                self.complete(opcode, 0, &[]);
            }
            (0x080F, &[low, high]) => {
                self.policy = u16::from_le_bytes([low, high]);
                self.complete(opcode, 0, &[]);
            }
            // Looking for devices: the general inquiry, a time, any number.
            (0x0401, &[0x33, 0x8B, 0x9E, units @ 1..=0x30, 0]) => {
                if self.now < self.inquiry_until {
                    return self.begun(opcode, 0x0C);
                }
                assert!(!self.is_listening, "it listens to others");
                self.begun(opcode, 0);
                self.begin_inquiry(units);
            }
            (0x0402, []) => {
                let status = if self.now < self.inquiry_until { 0 } else { 0x0C };
                self.inquiry_until = 0;
                self.due.retain(|(_, said)| !matches!(said, Said::Event(bytes) if matches!(bytes[0], 0x01 | 0x02 | 0x22 | 0x2F)));
                self.complete(opcode, status, &[]);
            }
            // Listening to devices of the other kind: asking them, all the time, with
            // its own address, and all of them.
            (0x200B, [1, 0x60, 0, 0x60, 0, 0, 0]) if self.make.features >> 38 & 1 != 0 => {
                let status = if self.is_listening { 0x0C } else { 0 };
                self.knows_how_to_listen = true;
                self.complete(opcode, status, &[]);
            }
            (0x200C, &[on @ 0..=1, 1]) if self.knows_how_to_listen => {
                self.is_listening = on == 1;
                self.complete(opcode, 0, &[]);
                if self.is_listening {
                    self.listen();
                } else {
                    self.due.retain(|(_, said)| !matches!(said, Said::Event(bytes) if bytes[0] == 0x3E));
                }
            }
            // A name.
            (0x0419, &[a, b, c, d, e, f, _mode, 0, _, _]) => {
                self.begun(opcode, 0);
                self.asking = Some([a, b, c, d, e, f]);
                self.ask_name([a, b, c, d, e, f]);
            }
            (0x041A, address) if address.len() == 6 => {
                if self.asking.take().is_none_or(|asked| asked != address) {
                    return self.complete(opcode, 0x12, address);
                }
                self.due.retain(|(_, said)| !matches!(said, Said::Event(bytes) if bytes[0] == 0x07));
                self.complete(opcode, 0, address);
                // It says that there is no name, and is not free before that.
                self.busy_until = self.now + BUSY_MS;
                self.event_in(BUSY_MS, 0x07, &[&[0x02][..], address, &[0; 248]].concat());
            }
            _ => self.obey_for_device(opcode, parameters),
        }
    }

    /// The commands about connections. Each begins with an address or with the
    /// handle of a connection.
    fn obey_for_device(&mut self, opcode: u16, parameters: &[u8]) {
        if let Some((address, rest)) = parameters.split_first_chunk::<6>()
            && opcode != 0x0413
        {
            return self.obey_for_address(opcode, *address, rest);
        }
        let handle = u16::from_le_bytes([parameters[0], parameters[1]]);
        let line = self.lines.iter().position(|line| line.handle == handle);
        match (opcode, &parameters[2..], line) {
            // It ends a connection, because it wants to or because of the proof.
            (0x0406, [why @ (0x13 | 0x05)], Some(line)) => {
                self.ended_with = Some(*why);
                self.begun(opcode, 0);
                self.end(line, 0x16);
            }
            // How long it waits for a sign of a device. That is for the one that leads.
            (0x0C37, &[low, high], Some(line)) => {
                let slots = u16::from_le_bytes([low, high]);
                // The least that every adapter has to be able to do.
                assert!(slots >= 0x0190, "it ends a connection after {slots} slots");
                let line = &mut self.lines[line];
                if !line.is_led {
                    line.lost_after = slots;
                }
                let status = if line.is_led { 0x0C } else { 0 };
                self.complete(opcode, status, &handle.to_le_bytes());
            }
            // Both ends show who they are.
            (0x0411, [], Some(line)) => {
                self.begun(opcode, 0);
                if let Some(fewer) = self.make.collisions.checked_sub(1) {
                    self.make.collisions = fewer;
                    return self.proven(line, 0x23);
                }
                let address = self.address_of(line);
                self.event_in(5, 0x17, &address);
            }
            (0x0413, [1], Some(line)) => {
                self.begun(opcode, 0);
                self.lines[line].is_encrypted = true;
                let [low, high] = handle.to_le_bytes();
                self.event_in(20, 0x08, &[0, low, high, 1]);
            }
            (0x1408, [], Some(line)) => {
                let [low, high] = handle.to_le_bytes();
                let bytes = self.devices[self.lines[line].device].key_bytes;
                self.complete(opcode, 0, &[low, high, bytes]);
            }
            (0x0406 | 0x0411 | 0x0413, _, None) => self.begun(opcode, 0x02),
            (0x1408 | 0x0C37, _, None) => self.complete(opcode, 0x02, &[]),
            other => panic!("a command nobody knows: {other:02x?}"),
        }
    }

    fn obey_for_address(&mut self, opcode: u16, address: [u8; 6], rest: &[u8]) {
        let line = self.lines.iter().position(|line| self.address_of_device(line.device) == address);
        match (opcode, rest) {
            // It calls a device.
            (0x0405, [0x18, 0xCC, _mode, 0, _, _, 0 | 1]) => {
                assert_eq!(self.calling, None, "it calls one after the other");
                assert!(self.now >= self.inquiry_until && !self.is_listening, "it looks for devices");
                if self.now < self.busy_until {
                    return self.begun(opcode, 0x0C);
                }
                self.begun(opcode, 0);
                self.calling = Some(address);
                match self.devices.iter().position(|device| device.address == address && device.is_there && device.answers) {
                    Some(device) if line.is_none() => self.connect(device, 600, false),
                    _ => self.event_in(5120, 0x03, &[&[0x04, 0, 0][..], &address, &[1, 0]].concat()),
                }
            }
            (0x0408, []) => {
                if self.calling.take() == Some(address) {
                    // The connection that was coming about does not.
                    self.due.retain(|(_, said)| !matches!(said, Said::Event(bytes) if bytes[0] == 0x03));
                    self.lines.retain(|line| self.devices[line.device].address != address);
                    self.complete(opcode, 0, &address);
                    self.event_in(3, 0x03, &[&[0x02, 0, 0][..], &address, &[1, 0]].concat());
                } else {
                    self.complete(opcode, 0x02, &address);
                }
            }
            // It takes a call, or does not.
            (0x0409, [follows @ (0 | 1)]) => match self.called.take() {
                Some(device) if self.devices[device].address == address => {
                    self.begun(opcode, 0);
                    self.connect(device, 50, *follows == 1);
                }
                _ => self.begun(opcode, 0x02),
            },
            (0x040A, [why]) => {
                self.called = None;
                self.begun(opcode, 0);
                self.event_in(3, 0x03, &[&[*why, 0, 0][..], &address, &[1, 0]].concat());
            }
            _ => {
                self.complete(opcode, 0, &address);
                if let Some(line) = line {
                    self.on_reply(line, opcode, rest);
                }
            }
        }
    }

    /// The answer to something the adapter has asked while two ends were showing
    /// who they are.
    fn on_reply(&mut self, line: usize, opcode: u16, rest: &[u8]) {
        let device = self.devices[self.lines[line].device].clone();
        let number = (self.dice.roll() % 1_000_000) as u32;
        self.lines[line].number = number;
        let number = number.to_le_bytes();
        match (opcode, rest, device.way) {
            // The key it has for the device.
            (0x040B, key, _) => match device.key {
                Some(own) if own == key => self.proven(line, 0),
                Some(_) => self.proven(line, 0x05),
                None => self.proven(line, 0x06),
            },
            // None: a new one is made.
            (0x040C, [], Way::Refuses) => self.proven(line, 0x18),
            (0x040C, [], way) if !self.simple_pairing || matches!(way, Way::FixedCode(_) | Way::TypedCode) => {
                self.event_in(5, 0x16, &device.address);
            }
            (0x040C, [], _) => self.event_in(5, 0x31, &device.address),
            // A code for an old device.
            (0x040D, [length, code @ ..], way) => {
                assert_eq!(code.len(), 16);
                let code = &code[..usize::from(*length)];
                match way {
                    Way::FixedCode(own) if own.as_bytes() == code => self.pair(line, 0),
                    Way::FixedCode(_) => self.proven(line, 0x05),
                    // Somebody has to type it.
                    _ => self.lines[line].code = Some(code.to_vec()),
                }
            }
            (0x040E | 0x0434, ..) => self.proven(line, 0x18),
            // What the computer has: it can show a number and ask.
            (0x042B, [1, 0, 5], way) => {
                let own = match way {
                    Way::Compares => 1,
                    Way::Types => 2,
                    _ => 3,
                };
                self.event_in(5, 0x32, &[&device.address[..], &[own, 0, 2]].concat());
                let code = if way == Way::Types { 0x3B } else { 0x33 };
                self.event_in(40, code, &[&device.address[..], &number].concat());
            }
            // The number is the same, says the user.
            (0x042C, [], way) => self.pair(line, if way == Way::Compares { 5 } else { 4 }),
            (0x042D, [], _) => self.proven(line, 0x05),
            other => panic!("a reply to nothing: {other:02x?}"),
        }
    }

    /// Two ends have shown who they are, or not.
    fn proven(&mut self, line: usize, status: u8) {
        let [low, high] = self.lines[line].handle.to_le_bytes();
        self.event_in(30, 0x06, &[status, low, high]);
    }

    /// Both ends make a key.
    fn pair(&mut self, line: usize, kind: u8) {
        let key = self.key.unwrap_or_else(|| core::array::from_fn(|_| self.dice.roll() as u8));
        let device = &mut self.devices[self.lines[line].device];
        device.key = Some(key);
        let address = device.address;
        self.event_in(20, 0x18, &[&address[..], &key, &[kind]].concat());
        self.proven(line, 0);
    }

    /// Somebody types digits on a device, and Enter.
    pub fn type_on(&mut self, address: [u8; 6], digits: &str) {
        let line = self.lines.iter().position(|line| self.address_of_device(line.device) == address).expect("no connection");
        let kind = match self.lines[line].code.take() {
            Some(code) if code == digits.as_bytes() => 0,
            None if format!("{:06}", self.lines[line].number) == digits => 5,
            _ => return self.proven(line, 0x05),
        };
        self.pair(line, kind);
    }

    /// The digits that are to be typed on a device, as the user reads them at the
    /// computer. `None` if it is not being paired.
    pub fn digits_for(&self, address: [u8; 6]) -> Option<Vec<u8>> {
        let line = self.lines.iter().find(|line| self.address_of_device(line.device) == address)?;
        match (&line.code, line.number) {
            (Some(code), _) => Some(code.clone()),
            (None, 0) => None,
            (None, number) => Some(format!("{number:06}").into_bytes()),
        }
    }

    fn address_of_device(&self, device: usize) -> [u8; 6] {
        self.devices[device].address
    }

    fn address_of(&self, line: usize) -> [u8; 6] {
        self.address_of_device(self.lines[line].device)
    }

    /// The number a device shows.
    pub fn shown_on(&self, address: [u8; 6]) -> u32 {
        self.lines.iter().find(|line| self.address_of_device(line.device) == address).unwrap().number
    }

    /// The end of a device that is connected.
    pub fn far(&mut self, address: [u8; 6]) -> Option<&mut Far> {
        let device = self.devices.iter().position(|device| device.address == address)?;
        self.lines.iter_mut().find(|line| line.device == device).map(|line| &mut line.far)
    }

    /// A connection comes about. In one of them the device leads.
    fn connect(&mut self, device: usize, ms: u64, is_led: bool) {
        self.next_handle += 1;
        let handle = self.next_handle;
        let (address, habits) = (self.devices[device].address, self.devices[device].habits.clone());
        let is_from_device = self.calling != Some(address);
        let mut far = Far::new(habits);
        far.is_confused = matches!(self.devices[device].fault, Some(Fault::Garbles { .. }));
        if is_from_device && far.habits.opens_itself {
            far.open_both();
        }
        self.lines.push(Line {
            handle,
            device,
            is_led,
            lost_after: LOST_AFTER,
            is_encrypted: false,
            number: 0,
            code: None,
            far,
            frame: Vec::new(),
            held: 0,
            heard: 0,
        });
        let [low, high] = handle.to_le_bytes();
        self.event_in(ms, 0x03, &[&[0, low, high][..], &address, &[1, 0]].concat());
        if !self.make.is_hasty {
            self.settle_in(ms + 1);
        } else {
            self.settle_in(ms - 5);
        }
    }

    /// A device calls. Says whether it is heard.
    pub fn call_from(&mut self, address: [u8; 6]) -> bool {
        let device = self.devices.iter().position(|device| device.address == address).unwrap();
        self.devices[device].is_there = true;
        if self.scan_enable & 2 == 0 || self.called.is_some() {
            return false;
        }
        self.called = Some(device);
        let class = &self.devices[device].class.to_le_bytes()[..3];
        self.event_in(10, 0x04, &[&address[..], class, &[1]].concat());
        true
    }

    /// The two ends change places, by the wish of the device. With that the time after
    /// which it is lost is the usual one again.
    pub fn change_places(&mut self, address: [u8; 6], is_led: bool) {
        let line = self.lines.iter().position(|line| self.address_of_device(line.device) == address).unwrap();
        (self.lines[line].is_led, self.lines[line].lost_after) = (is_led, LOST_AFTER);
        self.event_in(5, 0x12, &[&[0][..], &address, &[u8::from(is_led)]].concat());
    }

    /// A connection ends, for this reason.
    fn end(&mut self, line: usize, why: u8) {
        self.end_in(5, line, why);
    }

    fn end_in(&mut self, ms: u64, line: usize, why: u8) {
        let line = self.lines.remove(line);
        let [low, high] = line.handle.to_le_bytes();
        if self.calling == Some(self.devices[line.device].address) {
            self.calling = None;
        }
        self.event_in(ms, 0x05, &[0, low, high, why]);
    }

    /// A device is out of reach, or has no power any more. The adapter notices that only
    /// after a while, as long as it was told to wait for a sign of the device.
    pub fn go_out_of_reach(&mut self, address: [u8; 6]) {
        if let Some(line) = self.lines.iter().position(|line| self.address_of_device(line.device) == address) {
            let ms = u64::from(self.lines[line].lost_after) * 5 / 8;
            self.end_in(ms, line, 0x08);
        }
    }

    /// A device ends its connection, or the adapter has noticed that it is out of reach.
    pub fn lose(&mut self, address: [u8; 6], why: u8) {
        if let Some(line) = self.lines.iter().position(|line| self.address_of_device(line.device) == address) {
            self.end(line, why);
        }
    }

    pub fn handle(&self, address: [u8; 6]) -> u16 {
        self.lines.iter().find(|line| self.address_of_device(line.device) == address).unwrap().handle
    }

    pub fn is_connected(&self, address: [u8; 6]) -> bool {
        self.lines.iter().any(|line| self.address_of_device(line.device) == address)
    }

    /// Takes data, as it comes over the bulk endpoint.
    pub fn data(&mut self, bytes: &[u8]) {
        let first = u16::from_le_bytes([bytes[0], bytes[1]]);
        let content = &bytes[4..];
        assert_eq!(usize::from(u16::from_le_bytes([bytes[2], bytes[3]])), content.len());
        assert!(content.len() <= PACKET_BYTES.into(), "more than the adapter takes");
        assert!(self.lines.iter().map(|line| line.held).sum::<u16>() < PACKETS, "more packets than it has room for");
        let handle = first & 0x0FFF;
        // The connection can have gone in the meantime.
        let Some(line) = self.lines.iter().position(|line| line.handle == handle) else { return };
        self.lines[line].held += 1;
        match first >> 12 {
            0b0010 => self.lines[line].frame = content.to_vec(),
            0b0001 => self.lines[line].frame.extend(content),
            mark => panic!("a packet with the marks {mark:#b}"),
        }
        let frame = &self.lines[line].frame;
        if usize::from(u16::from_le_bytes([frame[0], frame[1]])) + 4 == frame.len() {
            let frame = core::mem::take(&mut self.lines[line].frame);
            self.on_frame(line, u16::from_le_bytes([frame[2], frame[3]]), &frame[4..]);
        }
        self.settle();
    }

    fn on_frame(&mut self, index: usize, channel: u16, content: &[u8]) {
        let line = &mut self.lines[index];
        line.heard += 1;
        let device = &self.devices[line.device];
        // It asks for a channel, or gives one.
        let opens = matches!(content, [0x02, ..] | [0x03, _, 8, 0, _, _, _, _, 0, 0, ..]);
        assert!(line.is_encrypted || (channel == 1 && !opens), "something is said in the open");
        match device.fault {
            Some(Fault::Leaves { after }) if line.heard > after => return self.end(index, 0x13),
            Some(Fault::FallsSilent { after }) if line.heard > after => return,
            _ => line.far.hear(channel, content),
        }
        if line.far.is_unplugged {
            self.devices[line.device].key = None;
            // Its channels are closed, one after the other.
            if line.far.is_done() {
                self.end(index, 0x13);
            }
        }
    }

    /// Has the devices say what they have to say, and the packets leave.
    pub fn settle(&mut self) {
        self.settle_in(3);
    }

    fn settle_in(&mut self, ms: u64) {
        let mut data = Vec::new();
        let mut sent = Vec::new();
        for line in &mut self.lines {
            let garbles = match self.devices[line.device].fault {
                Some(Fault::Garbles { seed, one_in }) => {
                    let dice = Dice(seed.wrapping_add(self.now).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
                    Some((dice, one_in))
                }
                _ => None,
            };
            let mut out = core::mem::take(&mut line.far.out);
            if let Some((mut dice, one_in)) = garbles {
                garble(&mut out, &mut dice, one_in);
            }
            for (channel, content) in out {
                let mut frame = (content.len() as u16).to_le_bytes().to_vec();
                frame.extend(channel.to_le_bytes());
                frame.extend(content);
                for (index, piece) in frame.chunks(SMALL_PACKET_BYTES).enumerate() {
                    let first = line.handle | if index == 0 { 0x2000 } else { 0x1000 };
                    data.push([&first.to_le_bytes()[..], &(piece.len() as u16).to_le_bytes(), piece].concat());
                }
            }
            if line.held > 0 {
                let ([a, b], [c, d]) = (line.handle.to_le_bytes(), line.held.to_le_bytes());
                sent.push([1, a, b, c, d]);
                line.held = 0;
            }
        }
        data.into_iter().for_each(|packet| self.say_in(ms, Said::Data(packet)));
        sent.into_iter().for_each(|parameters| self.event_in(ms, 0x13, &parameters));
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

    /// Every device that speaks Low Energy says what it is, and is asked for more.
    fn listen(&mut self) {
        for (place, device) in self.devices.clone().iter().enumerate().filter(|(_, device)| device.is_there) {
            let said = device.low_energy.iter().flatten();
            for (more, content) in said.enumerate() {
                let head = [2, 1, if more == 0 { 0 } else { 4 }, 0];
                let parameters = [&head[..], &device.address, &[content.len() as u8], content, &[device.strength as u8]].concat();
                self.event_in(100 + 40 * place as u64 + 10 * more as u64, 0x3E, &parameters);
            }
        }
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

/// Does something to what a device says that it should not do.
fn garble(out: &mut Vec<(u16, Vec<u8>)>, dice: &mut Dice, one_in: usize) {
    for (channel, content) in out.iter_mut() {
        match dice.below(one_in) {
            0 if !content.is_empty() => {
                let at = dice.below(content.len());
                content[at] = dice.roll() as u8;
            }
            1 if !content.is_empty() => {
                let at = dice.below(content.len());
                content[at] ^= 1 << dice.below(8);
            }
            2 => content.truncate(dice.below(content.len() + 1)),
            3 => content.extend((0..dice.below(40)).map(|_| dice.roll() as u8)),
            4 => *channel = dice.roll() as u16 & 0x7F,
            _ => {}
        }
    }
    match dice.below(one_in) {
        0 if out.len() > 1 => out.reverse(),
        1 => out.extend_from_within(..),
        2 if !out.is_empty() => {
            out.pop();
        }
        _ => {}
    }
}
