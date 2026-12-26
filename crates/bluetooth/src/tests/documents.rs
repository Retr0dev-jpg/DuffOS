//! What is said on the wire, byte by byte as the specification prints it. The
//! played adapter and its devices have no part in this, for they were made by the
//! same hand as what they try.
//!
//! The numbers behind the packets are the sections in which they stand: volume 4,
//! part E for the commands and events, volume 3, part A for the signals between the
//! two ends, and what else is named there. What goes over the two channels of a
//! keyboard is in the Human Interface Device Profile (HID), version 1.1.1.

use alloc::collections::VecDeque;

use super::{CHANCE, World};
use crate::address::Address;
use crate::bond::{Bond, KeyKind, LinkKey};
use crate::class::Class;
use crate::hci::{Command, Status};
use crate::l2cap::{Channels, Happened, Service};
use crate::played::adapter::Make;
use crate::sdp::{Question, Step};
use crate::{Host, News, Order, Out, Record, Why};

/// The computer with an adapter that says what is written here.
struct Script {
    host: Host,
    now: u64,
    commands: VecDeque<Vec<u8>>,
    data: VecDeque<Vec<u8>>,
}

/// Reads bytes as they are written here. `00*9` is nine zeros.
fn bytes(text: &str) -> Vec<u8> {
    let number = |digits| u8::from_str_radix(digits, 16).unwrap();
    let words = text.split_whitespace().map(|word| match word.split_once('*') {
        Some((byte, count)) => vec![number(byte); count.parse().unwrap()],
        None => vec![number(word)],
    });
    words.collect::<Vec<_>>().concat()
}

impl Script {
    /// An adapter that is on, and the devices that were paired before.
    fn new(known: &[Bond]) -> Self {
        let mut world = World::on(Make::modern(), Vec::new());
        for bond in known {
            world.host.order(Order::Know(bond.clone()), world.now);
        }
        Self::with(world.host, world.now)
    }

    fn with(host: Host, now: u64) -> Self {
        Self {
            host,
            now,
            commands: VecDeque::new(),
            data: VecDeque::new(),
        }
    }

    /// Plays a conversation. A line begins with `>` for a command and `>>` for
    /// data that the computer sends, and with `<` for an event and `<<` for data
    /// that it hears. A line without that goes on with the one before, and what is
    /// behind a semicolon is for the reader. The computer has to say exactly this.
    fn play(&mut self, conversation: &str) {
        let mut packets: Vec<(&str, String)> = Vec::new();
        for line in conversation.lines().filter_map(|line| line.split(';').next()) {
            match line.split_whitespace().next() {
                Some(sign) if sign.starts_with(['<', '>']) => packets.push((sign, line.replacen(sign, "", 1))),
                Some(_) => packets.last_mut().unwrap().1.push_str(line),
                None => {}
            }
        }
        for (number, (sign, text)) in packets.iter().enumerate() {
            let packet = bytes(text);
            match *sign {
                "<" => self.host.event(&packet, self.now),
                "<<" => self.host.data(&packet, self.now),
                _ => {
                    self.listen();
                    let said = if *sign == ">" { self.commands.pop_front() } else { self.data.pop_front() };
                    assert_eq!(said.as_deref(), Some(&packet[..]), "packet {number}: {sign}{text}");
                }
            }
        }
    }

    fn listen(&mut self) {
        while let Some(out) = self.host.next_out() {
            match out {
                Out::Command(bytes) => self.commands.push_back(bytes),
                Out::Data(bytes) => self.data.push_back(bytes),
            }
        }
    }

    fn order(&mut self, order: Order) {
        self.host.order(order, self.now);
    }

    /// Lets time pass, a tenth of a second after the other.
    fn run(&mut self, ms: u64) {
        for _ in 0..ms / 100 {
            self.now += 100;
            self.host.tick(self.now);
        }
    }

    /// The news, at a moment at which the computer has nothing more to say.
    fn news(&mut self) -> Vec<News> {
        self.listen();
        assert!(self.commands.is_empty() && self.data.is_empty(), "there is more: {:02X?} {:02X?}", self.commands, self.data);
        core::iter::from_fn(|| self.host.next_news()).collect()
    }

    /// A device of this class was found, and is being called now.
    fn calls(class: &str) -> Self {
        let mut script = Self::new(&[]);
        script.order(Order::Scan);
        script.play(&FOUND.replace("CC CC CC", class));
        script.order(Order::Stop);
        script.play(
            "> 02 04 00 ; 7.1.2 inquiry cancel
             < 0E 04 01 02 04 00",
        );
        script.news();
        script.order(Order::Pair { address: DEVICE, chance: CHANCE });
        script.play(CALL);
        script
    }

    /// The same, and it is there and has to show who it is.
    fn proves(class: &str) -> Self {
        let mut script = Self::calls(class);
        script.play(CONNECTED);
        script.play(PROVE);
        script
    }

    /// Everything that follows when the keys are there, until the device can be
    /// used. Returns what is kept of it.
    fn ends_well(&mut self) -> Bond {
        self.play(ENCRYPT);
        self.play(DESCRIBE);
        self.play(OPEN);
        self.is_used()
    }

    fn is_used(&mut self) -> Bond {
        let news = self.news();
        let bond = news.iter().find_map(|news| match news {
            News::Paired(bond) => Some(bond.clone()),
            _ => None,
        });
        assert!(matches!(news.last(), Some(News::Connected { address: DEVICE, .. })), "{news:?}");
        bond.unwrap_or_else(bond_of_the_keyboard)
    }
}

const DEVICE: Address = Address::from_bytes([0x01, 0, 0, 0x5D, 0x88, 0x34]);
/// The classes of a keyboard and of a mouse, with the lowest byte first.
const KEYBOARD: &str = "40 25 00";
const MOUSE: &str = "80 25 00";

/// It answers an inquiry, and has its name in the answer.
const FOUND: &str = "
    > 01 04 05 33 8B 9E 08 00 ; 7.1.1 inquiry; 8 units are 10.24 s (volume 3, part C, 6.1)
    < 0F 04 00 01 01 04 ; 7.7.15 command status
    ; 7.7.38 extended inquiry result: one, the address, the page scan, the class, the clock, the strength
    < 2F FF 01 01 00 00 5D 88 34 01 00 CC CC CC 34 12 C4 05 09 4B 34 38 30 00*234
";

const CALL: &str = "
    > 05 04 0D 01 00 00 5D 88 34 18 CC 01 00 34 92 01 ; 7.1.5 create connection
    < 0F 04 00 01 05 04
";
const CONNECTED: &str = "
    < 03 0B 00 05 00 01 00 00 5D 88 34 01 00 ; 7.7.3 connection complete
    < 1B 03 05 00 05 ; 7.7.27 max slots change
";
const PROVE: &str = "
    > 11 04 02 05 00 ; 7.1.15 authentication requested
    < 0F 04 00 01 11 04
";
/// The device is not known yet, and has to be paired.
const NO_KEY: &str = "
    < 17 06 01 00 00 5D 88 34 ; 7.7.23 link key request
    > 0C 04 06 01 00 00 5D 88 34 ; 7.1.11 link key request negative reply
    < 0E 0A 01 0C 04 00 01 00 00 5D 88 34 ; 7.7.14 command complete
";
/// The two ends say what they can show, and what can be typed on them. `CC` is
/// what the device has.
const ABILITIES: &str = "
    < 31 06 01 00 00 5D 88 34 ; 7.7.40 io capability request
    > 2B 04 09 01 00 00 5D 88 34 01 00 05 ; 7.1.29 io capability request reply
    < 0E 0A 01 2B 04 00 01 00 00 5D 88 34
    < 32 09 01 00 00 5D 88 34 CC 00 05 ; 7.7.41 io capability response
";
const SAME: &str = "
    > 2C 04 06 01 00 00 5D 88 34 ; 7.1.30 user confirmation request reply
    < 0E 0A 01 2C 04 00 01 00 00 5D 88 34
";
/// `CC` is the kind of the key.
const KEY: &str = "
    < 36 07 00 01 00 00 5D 88 34 ; 7.7.45 simple pairing complete
    < 18 17 01 00 00 5D 88 34 07*16 CC ; 7.7.24 link key notification
    < 06 03 00 05 00 ; 7.7.6 authentication complete
";
const ENCRYPT: &str = "
    > 13 04 03 05 00 01 ; 7.1.16 set connection encryption
    < 0F 04 00 01 13 04
    < 08 04 00 05 00 01 ; 7.7.8 encryption change
    > 08 14 02 05 00 ; 7.5.7 read encryption key size
    < 0E 07 01 08 14 00 05 00 10
";

/// The device is asked what it is.
const DESCRIBE: &str = "
    >> 05 20 0C 00 08 00 01 00 02 01 04 00 01 00 40 00 ; connection request, 4.2
    << 05 20 10 00 0C 00 01 00 03 01 08 00 51 00 40 00 00 00 00 00 ; response, 4.3
    >> 05 20 0C 00 08 00 01 00 04 02 04 00 51 00 00 00 ; configuration request, 4.4
    << 05 20 0E 00 0A 00 01 00 05 02 06 00 40 00 00 00 00 00 ; response, 4.5
    << 05 20 10 00 0C 00 01 00 04 01 08 00 40 00 00 00 01 02 30 00 ; the device configures its direction, MTU 48
    >> 05 20 0E 00 0A 00 01 00 05 01 06 00 51 00 00 00 00 00 ; response, 4.5
    ; service search attribute request, part B 4.7.1
    >> 05 20 18 00 14 00 51 00 06 00 01 00 0F 35 03 19 11 24 FF FF 35 05 0A 00 00 FF
       FF 00
    ; the first part of the answer, 4.7.2
    << 05 20 4A 00 46 00 40 00 07 00 01 00 41 00 3C 35 71 35 6F 09 00 00 0A 00 01 00
       01 09 00 01 35 03 19 11 24 09 00 04 35 0D 35 06 19 01 00 09 00 11 35 03 19 00
       11 09 02 04 28 01 09 02 05 28 01 09 02 06 35 39 35 37 08 22 25 33 05 02 AB CD
    ; the same with the continuation state, part B 4.3
    >> 05 20 1A 00 16 00 51 00 06 00 02 00 11 35 03 19 11 24 FF FF 35 05 0A 00 00 FF
       FF 02 AB CD
    ; the rest of the answer
    << 05 20 43 00 3F 00 40 00 07 00 02 00 3A 00 37 01 09 06 A1 01 85 01 05 07 75 01
       95 08 15 00 25 01 19 E0 29 E7 81 02 75 08 95 06 25 65 19 00 29 65 81 00 05 08
       75 01 95 08 25 01 19 01 29 08 91 02 C0 09 02 0E 28 01 00
    >> 05 20 0C 00 08 00 01 00 06 03 04 00 51 00 40 00 ; disconnection request, part A 4.6
    << 05 20 0C 00 08 00 01 00 07 03 04 00 51 00 40 00 ; response, 4.7
";

/// The two channels of a keyboard are opened from here. It may call from now on.
const OPEN: &str = "
    <  13 05 01 05 00 06 00 ; number of completed packets, 7.7.19
    >> 05 20 0C 00 08 00 01 00 02 04 04 00 11 00 41 00 ; connection request, 4.2
    << 05 20 10 00 0C 00 01 00 03 04 08 00 52 00 41 00 00 00 00 00 ; response, 4.3
    >> 05 20 0C 00 08 00 01 00 04 05 04 00 52 00 00 00 ; configuration request, 4.4
    << 05 20 0E 00 0A 00 01 00 05 05 06 00 41 00 00 00 00 00 ; response, 4.5
    << 05 20 0C 00 08 00 01 00 04 02 04 00 41 00 00 00 ; the device configures its direction
    >> 05 20 0E 00 0A 00 01 00 05 02 06 00 52 00 00 00 00 00 ; response, 4.5
    >> 05 20 0C 00 08 00 01 00 02 06 04 00 13 00 42 00 ; connection request, 4.2
    << 05 20 10 00 0C 00 01 00 03 06 08 00 53 00 42 00 00 00 00 00 ; response, 4.3
    >> 05 20 0C 00 08 00 01 00 04 07 04 00 53 00 00 00 ; configuration request, 4.4
    << 05 20 0E 00 0A 00 01 00 05 07 06 00 42 00 00 00 00 00 ; response, 4.5
    << 05 20 0C 00 08 00 01 00 04 03 04 00 42 00 00 00 ; the device configures its direction
    >> 05 20 0E 00 0A 00 01 00 05 03 06 00 53 00 00 00 00 00 ; response, 4.5
    <  13 05 01 05 00 07 00 ; number of completed packets
    > 1A 0C 01 02 ; 7.3.18 write scan enable
    < 0E 04 01 1A 0C 00
    > 37 0C 04 05 00 80 0C ; 7.3.42 write link supervision timeout: two seconds (HID 5.1.6)
    < 0E 06 01 37 0C 00 05 00
";

/// The same if the device was not asked for anything before.
const OPEN_AT_ONCE: &str = "
    >> 05 20 0C 00 08 00 01 00 02 01 04 00 11 00 40 00 ; connection request, 4.2
    << 05 20 10 00 0C 00 01 00 03 01 08 00 51 00 40 00 00 00 00 00 ; response, 4.3
    >> 05 20 0C 00 08 00 01 00 04 02 04 00 51 00 00 00 ; configuration request, 4.4
    << 05 20 0E 00 0A 00 01 00 05 02 06 00 40 00 00 00 00 00 ; response, 4.5
    << 05 20 0C 00 08 00 01 00 04 01 04 00 40 00 00 00 ; the device configures its direction
    >> 05 20 0E 00 0A 00 01 00 05 01 06 00 51 00 00 00 00 00 ; response, 4.5
    >> 05 20 0C 00 08 00 01 00 02 03 04 00 13 00 41 00 ; connection request, 4.2
    << 05 20 10 00 0C 00 01 00 03 03 08 00 52 00 41 00 00 00 00 00 ; response, 4.3
    >> 05 20 0C 00 08 00 01 00 04 04 04 00 52 00 00 00 ; configuration request, 4.4
    << 05 20 0E 00 0A 00 01 00 05 04 06 00 41 00 00 00 00 00 ; response, 4.5
    << 05 20 0C 00 08 00 01 00 04 02 04 00 41 00 00 00 ; the device configures its direction
    >> 05 20 0E 00 0A 00 01 00 05 02 06 00 52 00 00 00 00 00 ; response, 4.5
    > 37 0C 04 05 00 80 0C ; 7.3.42 write link supervision timeout
    < 0E 06 01 37 0C 00 05 00
";

/// The device opens them itself: the one for speaking, and the one for reports.
const OPENED_FIRST: &str = "
    << 05 20 0C 00 08 00 01 00 02 01 04 00 11 00 61 00 ; connection request, 4.2
    >> 05 20 10 00 0C 00 01 00 03 01 08 00 40 00 61 00 00 00 00 00 ; response, 4.3
    >> 05 20 0C 00 08 00 01 00 04 01 04 00 61 00 00 00 ; configuration request, 4.4
    << 05 20 0C 00 08 00 01 00 04 02 04 00 40 00 00 00 ; configuration request of the device
    >> 05 20 0E 00 0A 00 01 00 05 02 06 00 61 00 00 00 00 00 ; response, 4.5
    << 05 20 0E 00 0A 00 01 00 05 01 06 00 40 00 00 00 00 00 ; response of the device
";
const OPENED_SECOND: &str = "
    << 05 20 0C 00 08 00 01 00 02 03 04 00 13 00 62 00 ; connection request, 4.2
    >> 05 20 10 00 0C 00 01 00 03 03 08 00 41 00 62 00 00 00 00 00 ; response, 4.3
    >> 05 20 0C 00 08 00 01 00 04 02 04 00 62 00 00 00 ; configuration request, 4.4
    << 05 20 0C 00 08 00 01 00 04 04 04 00 41 00 00 00 ; configuration request of the device
    >> 05 20 0E 00 0A 00 01 00 05 04 06 00 62 00 00 00 00 00 ; response, 4.5
    << 05 20 0E 00 0A 00 01 00 05 02 06 00 41 00 00 00 00 00 ; response of the device
";
/// The connection is over when nothing was heard for two seconds, and not after twenty.
const LOST_AFTER: &str = "
    > 37 0C 04 05 00 80 0C ; 7.3.42 write link supervision timeout
    < 0E 06 01 37 0C 00 05 00
";

/// What is kept of the keyboard that is paired here.
fn bond_of_the_keyboard() -> Bond {
    Bond {
        address: DEVICE,
        name: Some("K480".into()),
        class: Class(0x00_2540),
        key: LinkKey::copy_of(&[7; 16]),
        kind: KeyKind::Confirmed,
        record: Record {
            descriptor: DESCRIPTOR.to_vec(),
            has_boot_protocol: true,
            calls_back: true,
            has_virtual_cable: true,
            lost_after: None,
        },
    }
}

/// What its reports mean: number 1 has eight modifiers, six keys, and the lights in
/// the other direction.
const DESCRIPTOR: [u8; 51] = [
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x75, 0x01, 0x95, 0x08, 0x15, 0x00,
    0x25, 0x01, 0x19, 0xE0, 0x29, 0xE7, 0x81, 0x02, 0x75, 0x08, 0x95, 0x06, 0x25, 0x65, 0x19, 0x00,
    0x29, 0x65, 0x81, 0x00, 0x05, 0x08, 0x75, 0x01, 0x95, 0x08, 0x25, 0x01, 0x19, 0x01, 0x29, 0x08,
    0x91, 0x02, 0xC0,
];

/// An adapter is switched on.
#[test]
fn starting() {
    let mut host = Host::new("DuffOS");
    host.order(Order::On, 5000);
    let mut script = Script::with(host, 5000);
    script.play(
        "
        > 03 0C 00 ; 7.3.2 reset
        < 0E 04 01 03 0C 00
        > 01 10 00 ; 7.4.1 read local version information
        < 0E 0C 01 01 10 00 0C 34 12 0C 5D 00 78 56
        > 03 10 00 ; 7.4.3 read local supported features
        < 0E 0C 01 03 10 00 FF FF 8F FE DB FF 5B 87
        > 05 10 00 ; 7.4.5 read buffer size
        < 0E 0B 01 05 10 00 FD 03 40 08 00 08 00
        > 09 10 00 ; 7.4.6 read bd_addr
        < 0E 0A 01 09 10 00 13 71 DA 7D 1A 00
        > 01 0C 08 FF 80 E2 00 02 40 1F 24 ; 7.3.1 set event mask
        < 0E 04 01 01 0C 00
        > 56 0C 01 01 ; 7.3.59 write simple pairing mode
        < 0E 04 01 56 0C 00
        > 45 0C 01 02 ; 7.3.50 write inquiry mode
        < 0E 04 01 45 0C 00
        > 13 0C F8 44 75 66 66 4F 53 00*242 ; 7.3.11 write local name
        < 0E 04 01 13 0C 00
        > 24 0C 03 04 01 00 ; 7.3.26 write class of device
        < 0E 04 01 24 0C 00
        > 0F 08 02 05 00 ; 7.2.12 write default link policy settings
        < 0E 04 01 0F 08 00
        ",
    );
    let [News::Ready(adapter)] = script.news()[..] else { panic!() };
    assert_eq!((adapter.address.to_string().as_str(), adapter.maker), ("00:1A:7D:DA:71:13", 93));
    assert_eq!(adapter.version.to_string(), "5.3");
}

/// The three kinds of answers to an inquiry, a name that is asked for, and a device
/// that speaks Bluetooth Low Energy.
#[test]
fn finding() {
    let mut script = Script::new(&[]);
    script.order(Order::Scan);
    script.play(&FOUND.replace("CC CC CC", KEYBOARD));
    script.play(
        "
        ; 7.7.33 inquiry result with rssi
        < 22 0F 01 02 00 00 5D 88 34 02 00 80 25 00 00 01 D0
        ; 7.7.2 inquiry result
        < 02 0F 01 03 00 00 5D 88 34 00 00 00 04 04 24 02 01
        < 01 01 00 ; 7.7.1 inquiry complete
        ",
    );
    // The adapter rests for a moment.
    script.run(500);
    script.play(
        "
        > 0B 20 07 01 60 00 60 00 00 00 ; 7.8.10 le set scan parameters
        < 0E 04 01 0B 20 00
        > 0C 20 02 01 01 ; 7.8.11 le set scan enable
        < 0E 04 01 0C 20 00
        ; 7.7.65.2 le advertising report: flags, the service 0x1812, and the appearance of a mouse
        < 3E 17 02 01 00 01 04 00 00 5D 88 34 0B 02 01 06 03 03 12 18 03 19 C2 03 BA
        ",
    );
    script.run(1500);
    script.play(
        "
        > 0C 20 02 00 01
        < 0E 04 01 0C 20 00
        > 19 04 0A 02 00 00 5D 88 34 02 00 00 81 ; 7.1.19 remote name request
        < 0F 04 00 01 19 04
        < 07 FF 00 02 00 00 5D 88 34 4D 31 00*246 ; 7.7.7 remote name request complete
        > 19 04 0A 03 00 00 5D 88 34 00 00 02 81
        < 0F 04 00 01 19 04
        < 07 FF 04 03 00 00 5D 88 34 00*248
        > 19 04 0A 03 00 00 5D 88 34 00 00 02 81
        < 0F 04 00 01 19 04
        ",
    );
    script.order(Order::Stop);
    // The end is said twice.
    script.play(
        "
        > 1A 04 06 03 00 00 5D 88 34 ; 7.1.20 remote name request cancel
        < 0E 0A 01 1A 04 00 03 00 00 5D 88 34
        < 07 FF 02 03 00 00 5D 88 34 00*248
        ",
    );
    script.news();
    let found: Vec<_> = script.host.neighbours().map(|device| (device.class, device.name.as_deref(), device.strength)).collect();
    assert_eq!(
        found,
        [
            (Class(0x00_2540), Some("K480"), Some(-60)),
            (Class(0x00_2580), Some("M1"), Some(-48)),
            (Class(0x24_0404), None, None),
            (Class::of(crate::Kind::Mouse), None, Some(-70)),
        ]
    );
}

/// Both ends show a number, and the user says that it is the same.
#[test]
fn pairing_with_a_number_on_both_ends() {
    let mut script = Script::proves(KEYBOARD);
    script.play(NO_KEY);
    script.play(&ABILITIES.replace("CC", "01"));
    script.play("< 33 0A 01 00 00 5D 88 34 40 E2 01 00 ; 7.7.42 user confirmation request");
    assert_eq!(script.news(), [News::Confirm { address: DEVICE, number: 123_456 }]);
    script.order(Order::Confirm(DEVICE));
    script.play(SAME);
    script.play(&KEY.replace("CC", "05"));
    let bond = script.ends_well();
    assert_eq!(bond, bond_of_the_keyboard());
}

/// The computer shows a number, and the user types it on the keyboard.
#[test]
fn pairing_with_a_number_that_is_typed() {
    let mut script = Script::proves(KEYBOARD);
    script.play(NO_KEY);
    script.play(&ABILITIES.replace("CC", "02"));
    script.play(
        "
        < 3B 0A 01 00 00 5D 88 34 40 E2 01 00 ; 7.7.48 user passkey notification
        < 3C 07 01 00 00 5D 88 34 00 ; 7.7.49 keypress notification
        < 3C 07 01 00 00 5D 88 34 01
        < 3C 07 01 00 00 5D 88 34 04
        ",
    );
    let digits = "123456".into();
    assert_eq!(script.news(), [News::Type { address: DEVICE, digits }]);
    script.play(&KEY.replace("CC", "05"));
    assert_eq!(script.ends_well().kind, KeyKind::Confirmed);
}

/// A mouse shows nothing and takes nothing. The adapter asks all the same.
#[test]
fn pairing_with_nothing() {
    let mut script = Script::proves(MOUSE);
    script.play(NO_KEY);
    script.play(&ABILITIES.replace("CC", "03"));
    script.play("< 33 0A 01 00 00 5D 88 34 40 E2 01 00 ; 7.7.42 user confirmation request");
    script.play(SAME);
    assert_eq!(script.news(), []);
    script.play(&KEY.replace("CC", "04"));
    script.play(ENCRYPT);
    script.play(DESCRIBE);
    // It is a keyboard after all, and nobody can say which.
    assert_eq!(script.news(), [News::Unproven(DEVICE)]);
    script.order(Order::Confirm(DEVICE));
    script.play(OPEN);
    assert_eq!(script.is_used().kind, KeyKind::Unconfirmed);
}

/// The code of a device of the old kind: six digits that are typed on a keyboard,
/// and the usual one for a mouse. The key that comes of it is of kind 0.
const CODE: &str = "
    < 16 06 01 00 00 5D 88 34 ; 7.7.22 pin code request
    > 0D 04 17 01 00 00 5D 88 34 06 30 30 30 34 32 30 00*10 ; 7.1.12 pin code request reply
    < 0E 0A 01 0D 04 00 01 00 00 5D 88 34
";
const KEY_OF_A_CODE: &str = "< 18 17 01 00 00 5D 88 34 07*16 00 ; 7.7.24 link key notification";

#[test]
fn pairing_with_a_code() {
    let mut script = Script::proves(KEYBOARD);
    script.play(NO_KEY);
    script.play(CODE);
    let digits = "000420".into();
    assert_eq!(script.news(), [News::Type { address: DEVICE, digits }]);
    script.play(KEY_OF_A_CODE);
    script.play("< 06 03 00 05 00 ; 7.7.6 authentication complete");
    assert_eq!(script.ends_well().kind, KeyKind::Code);
    let mut script = Script::proves(MOUSE);
    script.play(NO_KEY);
    script.play(&CODE.replace("06 30 30 30 34 32 30 00*10", "04 30 30 30 30 00*12"));
    assert_eq!(script.news(), []);
}

/// A device of the old kind can want to know who the computer is before there is a
/// connection, and pairs then (volume 2, part F, section 3.1, steps 6 to 9; security
/// mode 3 of volume 3, part C, section 5.2.1.3).
#[test]
fn pairing_before_the_connection() {
    for is_encrypted in [false, true] {
        let mut script = Script::calls(KEYBOARD);
        script.play(NO_KEY);
        script.play(CODE);
        let digits = "000420".into();
        assert_eq!(script.news(), [News::Type { address: DEVICE, digits }]);
        // Somebody has to find the keys first.
        script.run(30_000);
        script.play(KEY_OF_A_CODE);
        script.play(if is_encrypted { "< 03 0B 00 05 00 01 00 00 5D 88 34 01 01" } else { CONNECTED });
        script.play(PROVE);
        script.play(
            "
            < 17 06 01 00 00 5D 88 34 ; 7.7.23 link key request
            > 0B 04 16 01 00 00 5D 88 34 07*16 ; 7.1.10 link key request reply
            < 0E 0A 01 0B 04 00 01 00 00 5D 88 34
            < 06 03 00 05 00
            ",
        );
        if is_encrypted {
            script.play(
                "
                > 08 14 02 05 00 ; 7.5.7 read encryption key size
                < 0E 07 01 08 14 00 05 00 10
                ",
            );
        } else {
            script.play(ENCRYPT);
        }
        script.play(DESCRIBE);
        script.play(OPEN);
        assert_eq!(script.is_used().kind, KeyKind::Code);
    }
}

/// The digits of a code are sent as text, all sixteen if there are so many. This is
/// the example of volume 3, part C, section 3.2.3.3.
#[test]
fn a_long_code() {
    let digits = "0196554200906493".into();
    let expected = bytes("0D 04 17 01 00 00 5D 88 34 10 30 31 39 36 35 35 34 32 30 30 39 30 36 34 39 33");
    assert_eq!(Command::Code { address: DEVICE, digits }.packet(), expected);
}

/// The keyboard was paired yesterday, and calls when a key is pressed.
const CALLED: &str = "
    > 1A 0C 01 02 ; 7.3.18 write scan enable
    < 0E 04 01 1A 0C 00
    < 04 0A 01 00 00 5D 88 34 40 25 00 01 ; 7.7.4 connection request
    > 09 04 07 01 00 00 5D 88 34 00 ; 7.1.8 accept connection request
    < 0F 04 00 01 09 04
    < 12 08 00 01 00 00 5D 88 34 00 ; 7.7.18 role change
";
const SHOW_KEY: &str = "
    < 17 06 01 00 00 5D 88 34 ; 7.7.23 link key request
    > 0B 04 16 01 00 00 5D 88 34 07*16 ; 7.1.10 link key request reply
    < 0E 0A 01 0B 04 00 01 00 00 5D 88 34
    < 06 03 00 05 00 ; 7.7.6 authentication complete
";

impl Script {
    /// The keyboard has called, and can be used.
    fn working() -> Self {
        let mut script = Self::new(&[bond_of_the_keyboard()]);
        for part in [CALLED, CONNECTED, PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST, OPENED_SECOND, LOST_AFTER] {
            script.play(part);
            assert_eq!(script.host.is_connecting(), ![OPENED_SECOND, LOST_AFTER].contains(&part), "{part}");
        }
        script.is_used();
        script
    }
}

#[test]
fn a_keyboard_comes_back() {
    let mut script = Script::working();
    script.play("< 05 04 00 05 00 13 ; 7.7.5 disconnection complete");
    assert_eq!(script.news(), [News::Lost { address: DEVICE, why: Why::Ended }]);
}

/// It is called from here.
const CALLED_BACK: &str = "
    > 1A 0C 01 02 ; 7.3.18 write scan enable
    < 0E 04 01 1A 0C 00
    > 05 04 0D 01 00 00 5D 88 34 18 CC 02 00 00 00 01 ; 7.1.5 create connection
    < 0F 04 00 01 05 04
";

/// One that does not call by itself is called, and gets its channels from here.
#[test]
fn a_device_is_called_back() {
    let mut bond = bond_of_the_keyboard();
    bond.record.calls_back = false;
    let mut script = Script::new(&[bond]);
    script.play(CALLED_BACK);
    for part in [CONNECTED, PROVE, SHOW_KEY, ENCRYPT] {
        script.play(part);
    }
    // The device may ask for its channels first, and does not.
    script.run(3000);
    script.play(OPEN_AT_ONCE);
    script.is_used();
}

/// Reports in one packet and in two, and the lights.
#[test]
fn typing() {
    let mut script = Script::working();
    let an_a = News::Report {
        address: DEVICE,
        bytes: vec![1, 0, 4, 0, 0, 0, 0, 0],
    };
    script.play("<< 05 20 0D 00 09 00 41 00 A1 01 00 04 00 00 00 00 00");
    assert_eq!(script.news(), core::slice::from_ref(&an_a));
    // The second packet has the mark of one that goes on (volume 4, part E, 5.4.2).
    script.play(
        "
        << 05 20 06 00 09 00 41 00 A1 01
        << 05 10 07 00 00 04 00 00 00 00 00
        ",
    );
    assert_eq!(script.news(), [an_a]);
    script.order(Order::Send {
        address: DEVICE,
        report: vec![1, 2],
    });
    script.play(
        "
        >> 05 20 07 00 03 00 62 00 A2 01 02
        < 13 05 01 05 00 01 00 ; 7.7.19 number of completed packets
        ",
    );
}

/// The user removes the keyboard. It is told, and ends the connection itself (HID
/// 3.1.2.2.3).
#[test]
fn removing() {
    const UNPLUG: &str = "
        >> 05 20 05 00 01 00 61 00 15
        > 1A 0C 01 00 ; 7.3.18 write scan enable
        < 0E 04 01 1A 0C 00
        ; The device ends the channel for reports first, then the other one, then the connection.
        << 05 20 0C 00 08 00 01 00 06 09 04 00 41 00 62 00 ; 4.6 disconnection request
        >> 05 20 0C 00 08 00 01 00 07 09 04 00 41 00 62 00 ; 4.7 its response
        << 05 20 0C 00 08 00 01 00 06 0A 04 00 40 00 61 00
        >> 05 20 0C 00 08 00 01 00 07 0A 04 00 40 00 61 00
    ";
    let gone = [News::Lost {
        address: DEVICE,
        why: Why::ByUser,
    }];
    let mut script = Script::working();
    script.order(Order::Forget(DEVICE));
    script.play(UNPLUG);
    script.play("< 05 04 00 05 00 13 ; 7.7.5 disconnection complete");
    assert_eq!(script.news(), gone);
    script.run(60_000);
    assert_eq!(script.news(), []);
    // One that only closes its channels. The last answer has to reach it.
    let mut script = Script::working();
    script.order(Order::Forget(DEVICE));
    script.play(UNPLUG);
    assert_eq!(script.news(), gone);
    script.run(200);
    script.play(END);
    // One that sleeps between two reports, and hears of it later.
    let mut script = Script::working();
    script.order(Order::Forget(DEVICE));
    script.run(1900);
    script.play(UNPLUG);
    script.run(100);
    script.play(END);
    // One that does not know what it is told is told to go.
    let mut bond = bond_of_the_keyboard();
    bond.record.has_virtual_cable = false;
    let mut script = Script::new(&[bond]);
    for part in [CALLED, CONNECTED, PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST, OPENED_SECOND, LOST_AFTER] {
        script.play(part);
    }
    script.order(Order::Forget(DEVICE));
    script.play(END);
    script.play(
        "
        > 1A 0C 01 00
        < 0E 04 01 1A 0C 00
        ",
    );
}

/// The connection is ended from here.
const END: &str = "
    > 06 04 03 05 00 13 ; 7.1.6 disconnect
    < 0F 04 00 01 06 04
    < 05 04 00 05 00 16 ; 7.7.5 disconnection complete
";
/// The same because the other end has not shown who it is, or nobody can say who listens
/// (volume 3, part C, section 5.2.2.1.1).
const END_FOR_SAFETY: &str = "
    > 06 04 03 05 00 05
    < 0F 04 00 01 06 04
";

/// The device ends it for good. Whoever hears that closes the channels, the one for
/// reports first, and ends the connection (HID 3.1.2.2.3 and 5.2.2).
#[test]
fn removed_by_the_device() {
    const UNPLUGGED: &str = "
        << 05 20 05 00 01 00 40 00 15
        >> 05 20 0C 00 08 00 01 00 06 03 04 00 62 00 41 00 ; 4.6 disconnection request
        > 1A 0C 01 00
        < 0E 04 01 1A 0C 00
    ";
    let gone = [
        News::Lost {
            address: DEVICE,
            why: Why::Ended,
        },
        News::Forgotten(DEVICE),
    ];
    let mut script = Script::working();
    script.play(UNPLUGGED);
    assert_eq!(script.news(), gone);
    script.play(
        "
        ; What it sends now does not count any more.
        << 05 20 0D 00 09 00 41 00 A1 01 00 04 00 00 00 00 00
        << 05 20 0C 00 08 00 01 00 07 03 04 00 62 00 41 00 ; 4.7 disconnection response
        >> 05 20 0C 00 08 00 01 00 06 04 04 00 61 00 40 00
        << 05 20 0C 00 08 00 01 00 07 04 04 00 61 00 40 00
        ",
    );
    script.run(200);
    script.play(END);
    assert_eq!(script.news(), []);
    // One that does not answer does not keep its connection.
    let mut script = Script::working();
    script.play(UNPLUGGED);
    assert_eq!(script.news(), gone);
    script.run(1900);
    assert_eq!(script.news(), []);
    script.run(100);
    script.play(END);
}

/// The device does the same at the same time, and the adapter says so in one of these
/// ways: two authentications (0x23), one while the other end encrypts already (0x24;
/// volume 2, part C, section 4.2.5.1), or a change of places (0x32; volume 1, part F,
/// section 2.48).
#[test]
fn both_ends_begin() {
    for error in ["0C", "23", "24", "2A", "32"] {
        let mut script = Script::new(&[bond_of_the_keyboard()]);
        for part in [CALLED, CONNECTED, PROVE] {
            script.play(part);
        }
        script.play(&format!("< 06 03 {error} 05 00 ; 7.7.6 authentication complete"));
        script.run(200);
        script.play(PROVE);
        script.play(SHOW_KEY);
        script.play(&format!(
            "
            > 13 04 03 05 00 01 ; 7.1.16 set connection encryption
            < 0F 04 {error} 01 13 04
            "
        ));
        script.run(200);
        for part in [ENCRYPT, OPENED_FIRST, OPENED_SECOND, LOST_AFTER] {
            script.play(part);
        }
        script.is_used();
    }
}

/// That the encryption was not changed (volume 4, part E, section 7.7.8) does not say
/// that it is off.
#[test]
fn a_change_that_did_not_come_about() {
    let mut script = Script::working();
    for error in ["05", "24", "25", "32"] {
        script.play(&format!("< 08 04 {error} 05 00 00"));
        assert_eq!(script.news(), []);
        script.play("<< 05 20 0D 00 09 00 41 00 A1 01 00 04 00 00 00 00 00");
        assert!(matches!(script.news()[..], [News::Report { .. }]));
    }
}

/// Two ends of which one is older than Bluetooth 2.1 stop the encryption to change
/// places, and nothing may be said until it is there again (volume 2, part H, section
/// 1.1, and part C, section 4.4.2).
const ENCRYPTION_RESTS: &str = "< 08 04 00 05 00 00 ; 7.7.8 encryption change";
const ENCRYPTION_IS_BACK: &str = "
    < 12 08 00 01 00 00 5D 88 34 01 ; 7.7.18 role change
    < 08 04 00 05 00 01 ; 7.7.8 encryption change
    > 08 14 02 05 00 ; 7.5.7 read encryption key size
";

#[test]
fn a_change_of_places_without_encryption() {
    let mut script = Script::working();
    script.play(ENCRYPTION_RESTS);
    // What comes now can be from anybody, and is not taken.
    script.play("<< 05 20 0D 00 09 00 41 00 A1 01 00 04 00 00 00 00 00");
    script.order(Order::Send {
        address: DEVICE,
        report: vec![1, 2],
    });
    assert_eq!(script.news(), []);
    script.run(5000);
    assert!(script.host.is_connecting());
    script.play(ENCRYPTION_IS_BACK);
    script.play(
        "
        < 0E 07 01 08 14 00 05 00 10
        >> 05 20 07 00 03 00 62 00 A2 01 02
        << 05 20 0D 00 09 00 41 00 A1 01 00 04 00 00 00 00 00
        ",
    );
    assert!(matches!(script.news()[..], [News::Report { .. }]));
    assert!(!script.host.is_connecting());
    script.run(60_000);
    assert_eq!(script.news(), []);
    // The computer leads again, and with that the time is the usual one again.
    script.play("< 12 08 00 01 00 00 5D 88 34 00 ; 7.7.18 role change");
    script.play(LOST_AFTER);
}

/// It is encrypted again, and the length of the key is still being asked for. A key that
/// is let go now is let go, or it would be down for ever.
#[test]
fn reports_while_the_key_is_measured() {
    const A_IS_LET_GO: &str = "<< 05 20 0D 00 09 00 41 00 A1 01 00 00 00 00 00 00 00";
    let mut script = Script::working();
    script.play(ENCRYPTION_RESTS);
    script.play(ENCRYPTION_IS_BACK);
    script.play(A_IS_LET_GO);
    assert_eq!(script.news(), []);
    script.play("< 0E 07 01 08 14 00 05 00 10");
    assert!(matches!(script.news()[..], [News::Report { .. }]));
    // Not if the key is worth nothing, and not if it is off again before that is known:
    // then nobody will ever say how good it was.
    script.play(ENCRYPTION_RESTS);
    script.play(ENCRYPTION_IS_BACK);
    script.play(A_IS_LET_GO);
    script.play(ENCRYPTION_RESTS);
    script.play("< 0E 07 01 08 14 00 05 00 10");
    script.play(ENCRYPTION_IS_BACK);
    script.play("< 0E 07 01 08 14 00 05 00 10");
    assert_eq!(script.news(), []);
    script.play(ENCRYPTION_RESTS);
    script.play(ENCRYPTION_IS_BACK);
    script.play(A_IS_LET_GO);
    script.play("< 0E 07 01 08 14 00 05 00 06");
    script.play(END_FOR_SAFETY);
    assert!(matches!(script.news()[..], [News::Lost { .. }]));
}

#[test]
fn encryption_that_does_not_come_back() {
    let lost = [News::Lost {
        address: DEVICE,
        why: Why::NotEncrypted,
    }];
    // It has a worse key than before.
    let mut script = Script::working();
    script.play(ENCRYPTION_RESTS);
    script.play(ENCRYPTION_IS_BACK);
    script.play("< 0E 07 01 08 14 00 05 00 01");
    script.play(END_FOR_SAFETY);
    assert_eq!(script.news(), lost);
    // It does not come at all.
    let mut script = Script::working();
    script.play(ENCRYPTION_RESTS);
    script.run(9900);
    assert_eq!(script.news(), []);
    script.run(100);
    script.play(END_FOR_SAFETY);
    assert_eq!(script.news(), lost);
    // The adapter does not say either that the connection has ended. The keyboard can
    // come back all the same.
    script.run(5000);
    let (_, call) = CALLED.split_once("1A 0C 00").unwrap();
    for part in [call, CONNECTED, PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST, OPENED_SECOND, LOST_AFTER] {
        script.play(part);
    }
    script.is_used();
}

/// A device that is used with the plain reports is told to send them on the channel for
/// speaking, before there is the one for reports (HID 3.1.2.6 and 5.2.2).
#[test]
fn plain_reports() {
    let mut bond = bond_of_the_keyboard();
    bond.record.descriptor = vec![];
    // It opens the channels itself. That the other one is there does not make it ready.
    let mut script = Script::new(core::slice::from_ref(&bond));
    for part in [CALLED, CONNECTED, PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST] {
        script.play(part);
    }
    script.play(
        "
        >> 05 20 05 00 01 00 61 00 70 ; set protocol: the plain one
        << 05 20 05 00 01 00 40 00 01 ; handshake: not ready, HID 3.1.2.1
        ",
    );
    script.play(OPENED_SECOND);
    assert_eq!(script.news(), []);
    script.run(200);
    script.play(">> 05 20 05 00 01 00 61 00 70");
    // What it sends before it has agreed can be anything.
    script.play("<< 05 20 0D 00 09 00 41 00 A1 01 00 04 00 00 00 00 00");
    script.run(1000);
    assert_eq!(script.news(), []);
    script.play("<< 05 20 05 00 01 00 40 00 00 ; handshake: done");
    script.play(LOST_AFTER);
    script.is_used();

    // They are opened from here.
    bond.record.calls_back = false;
    let mut script = Script::new(core::slice::from_ref(&bond));
    script.play(CALLED_BACK);
    for part in [CONNECTED, PROVE, SHOW_KEY, ENCRYPT] {
        script.play(part);
    }
    script.run(3000);
    let (first, second) = OPEN_AT_ONCE.split_once("    >> 05 20 0C 00 08 00 01 00 02 03").unwrap();
    script.play(first);
    script.play(">> 05 20 05 00 01 00 51 00 70");
    assert_eq!(script.news(), []);
    script.play("<< 05 20 05 00 01 00 40 00 00");
    script.play(&[">> 05 20 0C 00 08 00 01 00 02 03", second].concat());
    script.is_used();

    // One that does not do it, whatever it has said of itself, is of no use.
    for refusal in ["02", "03", "04", "0E", "0F"] {
        let mut script = Script::new(core::slice::from_ref(&bond));
        script.play(CALLED_BACK);
        for part in [CONNECTED, PROVE, SHOW_KEY, ENCRYPT] {
            script.play(part);
        }
        script.run(3000);
        script.play(first);
        script.play(">> 05 20 05 00 01 00 51 00 70");
        script.play(&format!("<< 05 20 05 00 01 00 40 00 {refusal}"));
        script.play(END);
        assert_eq!(script.news(), [News::NotUsed {
            address: DEVICE,
            why: Why::NotUsable
        }]);
    }
}

/// Some devices have no room for the channels of their reports as long as they are asked
/// what they are (HID 5.3.4.9).
#[test]
fn one_channel_after_the_other() {
    let paired = || {
        let mut script = Script::proves(KEYBOARD);
        script.play(NO_KEY);
        script.play(&ABILITIES.replace("CC", "02"));
        script.play(&KEY.replace("CC", "05"));
        script.play(ENCRYPT);
        let (before, answer) = DESCRIBE.rsplit_once("<<").unwrap();
        script.play(before);
        script.play("> 1A 0C 01 02");
        script.play("< 0E 04 01 1A 0C 00");
        script.run(2900);
        assert!(matches!(script.news()[..], [News::Paired(_)]));
        (script, ["<<", answer].concat())
    };
    let (open, _) = OPEN.split_once("    > 1A").unwrap();
    let (mut script, answer) = paired();
    script.play(&answer);
    script.play(open);
    script.play(LOST_AFTER);
    script.is_used();
    // One that forgets to answer.
    let (mut script, _) = paired();
    script.run(100);
    script.play(open);
    script.play(LOST_AFTER);
    script.is_used();
}

/// Somebody presses a key on a keyboard that is being called. It calls itself then, and
/// does not listen any more. The call from here is given up (7.1.7), and that is told as a
/// connection that did not come about.
#[test]
fn a_device_calls_while_it_is_called() {
    const CANCELLED: &str = "< 03 0B 02 00 00 01 00 00 5D 88 34 01 00 ; 7.7.3 connection complete";
    const ACCEPTED: &str = "
        > 09 04 07 01 00 00 5D 88 34 00 ; 7.1.8 accept connection request
        < 0F 04 00 01 09 04
    ";
    for is_told_late in [false, true] {
        let mut script = Script::new(&[bond_of_the_keyboard()]);
        script.order(Order::Connect(DEVICE));
        script.play(CALLED_BACK);
        script.run(1000);
        script.play(
            "
            < 04 0A 01 00 00 5D 88 34 40 25 00 01 ; 7.7.4 connection request
            > 08 04 06 01 00 00 5D 88 34 ; 7.1.7 create connection cancel
            < 0E 0A 01 08 04 00 01 00 00 5D 88 34
            ",
        );
        if is_told_late {
            script.play(ACCEPTED);
            script.play(CANCELLED);
        } else {
            script.play(CANCELLED);
            script.play(ACCEPTED);
        }
        for part in [CONNECTED, PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST, OPENED_SECOND, LOST_AFTER] {
            script.play(part);
        }
        script.is_used();
    }
    // The call from here has just succeeded: there is nothing to give up, and nobody calls.
    let mut script = Script::new(&[bond_of_the_keyboard()]);
    script.order(Order::Connect(DEVICE));
    script.play(CALLED_BACK);
    script.play(
        "
        < 04 0A 01 00 00 5D 88 34 40 25 00 01
        > 08 04 06 01 00 00 5D 88 34
        < 0E 0A 01 08 04 0B 01 00 00 5D 88 34 ; there is a connection already
        ",
    );
    script.play("> 09 04 07 01 00 00 5D 88 34 00");
    script.play(CONNECTED);
    script.play("< 0F 04 02 01 09 04");
    for part in [PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST, OPENED_SECOND, LOST_AFTER] {
        script.play(part);
    }
    script.is_used();
}

/// An adapter that has to end something else first, such as the question for a name, does
/// not begin a call (7.1.20 and volume 1, part F, 2.12).
#[test]
fn a_call_that_comes_too_soon() {
    const TOO_SOON: &str = "
        > 05 04 0D 01 00 00 5D 88 34 18 CC 02 00 00 00 01
        < 0F 04 0C 01 05 04
    ";
    let new = || {
        let mut script = Script::new(&[bond_of_the_keyboard()]);
        script.play("> 1A 0C 01 02");
        script.play("< 0E 04 01 1A 0C 00");
        script.order(Order::Connect(DEVICE));
        script
    };
    let mut script = new();
    for _ in 0..5 {
        script.play(TOO_SOON);
        assert_eq!(script.news(), []);
        script.run(200);
    }
    script.play(&TOO_SOON.replace("04 0C 01", "04 00 01"));
    script.play(CONNECTED);
    script.play(PROVE);
    // It is not tried for ever.
    let mut script = new();
    for _ in 0..5 {
        script.play(TOO_SOON);
        script.run(200);
    }
    script.play(TOO_SOON);
    let why = Why::Other(Status(0x0C));
    assert_eq!(script.news(), [News::NotUsed { address: DEVICE, why }]);
    script.run(5000);
    assert_eq!(script.news(), []);
}

/// How long nothing has to be heard of a device until it is gone: as it wishes, but not
/// less than a second and not more than ten (HID 5.1.6 and 5.3.4.13).
#[test]
fn when_a_device_is_lost() {
    for (wish, bytes) in [
        (Some(0x0C80), "80 0C"),
        (Some(0x1F40), "40 1F"),
        (Some(0xFFFF), "80 3E"),
        (Some(1), "40 06"),
        // Zero would be never.
        (Some(0), "80 0C"),
        (None, "80 0C"),
    ] {
        let mut bond = bond_of_the_keyboard();
        bond.record.lost_after = wish;
        let mut script = Script::new(&[bond]);
        for part in [CALLED, CONNECTED, PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST, OPENED_SECOND] {
            script.play(part);
        }
        script.play(&format!("> 37 0C 04 05 00 {bytes}"));
        // The device leads, so the adapter may not do it. That is no reason to give up.
        script.play("< 0E 06 01 37 0C 0C 05 00");
        script.is_used();
        script.run(10_000);
        assert_eq!(script.news(), []);
    }
    // An adapter that does not know what it is told and says nothing at all is not
    // started again for that, and not told a second time.
    let mut script = Script::new(&[bond_of_the_keyboard()]);
    for part in [CALLED, CONNECTED, PROVE, SHOW_KEY, ENCRYPT, OPENED_FIRST, OPENED_SECOND] {
        script.play(part);
    }
    script.play("> 37 0C 04 05 00 80 0C");
    script.is_used();
    script.run(10_000);
    script.play("< 12 08 00 01 00 00 5D 88 34 00 ; 7.7.18 role change");
    assert_eq!(script.news(), []);
}

/// The long answer in volume 3, part B, appendix B.3: three records of these lengths,
/// of which the last does not fit into the first part, and eight bytes that say where
/// it goes on. There the lengths of the whole list and of the first part are more than
/// what is in them, by 24 and by 12 bytes; here they are what they have to be.
#[test]
fn an_answer_in_two_parts() {
    // The name of a service, as long as it has to be, and the attribute 0x020E.
    let first = bytes("35 B0 09 01 00 25 AB 78*171");
    let second = bytes("35 AD 09 01 00 25 A8 78*168");
    let third = bytes("35 69 09 01 00 25 5F 78*95 09 02 0E 28 01");
    assert_eq!([&first, &second, &third].map(Vec::len), [178, 175, 107]);
    let mut question = Question::default();
    question.begin();
    let part = [bytes("07 00 01 01 6F 01 64 36 01 CC"), first, second, bytes("08 01 02 03 04 05 06 07 08")].concat();
    let next = bytes("06 00 02 00 17 35 03 19 11 24 FF FF 35 05 0A 00 00 FF FF 08 01 02 03 04 05 06 07 08");
    assert_eq!(question.on_answer(&part), Some(Step::Ask(next)));
    let part = [bytes("07 00 02 00 6E 00 6B"), third, bytes("00")].concat();
    let Some(Step::Done(Some(record))) = question.on_answer(&part) else { panic!() };
    assert!(record.has_boot_protocol && record.descriptor.is_empty());
}

/// Values as they are in volume 3, part B, appendices B.1 and B.2: numbers of services
/// with 32 bits, lists in lists, and numbers of one and of four bytes. None of it is a
/// keyboard, and none of it is in the way of one.
#[test]
fn values_of_other_services() {
    let printer = "09 00 00 0A 00 01 00 02 09 00 04 35 17 35 05 1A 00 00 01 00 35 07 1A 00 00 00 03 08 02 35 05 1A 00 00 11 18";
    let answer = |records: &str| {
        let list = bytes(records);
        let head = [0x07, 0, 1, 0, list.len() as u8 + 5, 0, list.len() as u8 + 2, 0x35, list.len() as u8];
        let mut question = Question::default();
        question.begin();
        question.on_answer(&[&head[..], &list, &[0]].concat())
    };
    assert_eq!(answer(&format!("35 24 {printer}")), Some(Step::Done(None)));
    let both = answer(&format!("35 24 {printer} 35 29 {printer} 09 02 0E 28 01"));
    assert!(matches!(both, Some(Step::Done(Some(Record { has_boot_protocol: true, .. })))));
}

/// Says something on the channel for signals, and returns what comes back.
fn say(channels: &mut Channels, signal: &str) -> (Vec<Vec<u8>>, Vec<Happened>) {
    let happened = channels.frame(1, bytes(signal));
    let answers = channels.take_out().into_iter().map(|(channel, answer)| {
        assert_eq!(channel, 1);
        answer
    });
    (answers.collect(), happened)
}

/// How two ends agree on a channel, in the pictures of volume 3, part A, appendix A:
/// they say how much they take (A.1), one names something that the other has never
/// heard of (A.2), or a channel that is not there (A.3).
#[test]
fn how_two_ends_agree() {
    let mut channels = Channels::new();
    channels.trust();
    let (said, _) = say(&mut channels, "02 01 04 00 11 00 61 00");
    assert_eq!(said, ["03 01 08 00 40 00 61 00 00 00 00 00", "04 01 04 00 61 00 00 00"].map(bytes));
    let (said, _) = say(&mut channels, "04 02 0B 00 40 00 00 00 01 02 00 02 20 01 05");
    assert_eq!(said, [bytes("05 02 09 00 61 00 00 00 03 00 20 01 05")]);
    let (said, happened) = say(&mut channels, "04 03 08 00 40 00 00 00 01 02 80 00");
    assert_eq!((said, happened), (vec![bytes("05 03 06 00 61 00 00 00 00 00")], vec![]));
    // The other end takes everything, and says how much it will send at most.
    let (said, happened) = say(&mut channels, "05 01 0A 00 40 00 00 00 00 00 01 02 80 00");
    assert_eq!((said, happened), (vec![], vec![Happened::Opened(Service::Control)]));
    assert!(channels.send(Service::Control, vec![0; 0x80]) && !channels.send(Service::Control, vec![0; 0x81]));
    channels.take_out();
    let (said, _) = say(&mut channels, "04 04 04 00 67 45 00 00");
    assert_eq!(said, [bytes("01 04 06 00 02 00 67 45 00 00")]);
}
