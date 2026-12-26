//! The bytes themselves.

use crate::address::Address;
use crate::bond::LinkKey;
use crate::class::{Class, Kind};
use crate::hci::{self, Buffers, Command, Detail, Event, Features, Found, Heard, Paging, Status, Version};
use crate::name;
use crate::pieces::{Header, Pieces};

const ADDRESS: Address = Address::from_bytes([0x01, 0x00, 0x00, 0x5D, 0x88, 0x34]);

#[test]
fn commands_as_they_are_sent() {
    let paging = Paging {
        mode: 1,
        clock: Some(0x1234),
    };
    let named = Command::AskName { address: ADDRESS, paging };
    for (command, bytes) in [
        (Command::Reset, &[0x03, 0x0C, 0][..]),
        (Command::ReadVersion, &[0x01, 0x10, 0]),
        (Command::ReadFeatures, &[0x03, 0x10, 0]),
        (Command::ReadAddress, &[0x09, 0x10, 0]),
        (Command::AllowSimplePairing, &[0x56, 0x0C, 1, 1]),
        (Command::ReportFound(Detail::Extended), &[0x45, 0x0C, 1, 2]),
        (Command::SetClass(Class::COMPUTER), &[0x24, 0x0C, 3, 0x04, 0x01, 0x00]),
        (Command::Inquiry, &[0x01, 0x04, 5, 0x33, 0x8B, 0x9E, 8, 0]),
        (Command::InquiryCancel, &[0x02, 0x04, 0]),
        (named, &[0x19, 0x04, 10, 0x01, 0x00, 0x00, 0x5D, 0x88, 0x34, 1, 0, 0x34, 0x92]),
        (Command::AskNameCancel(ADDRESS), &[0x1A, 0x04, 6, 0x01, 0x00, 0x00, 0x5D, 0x88, 0x34]),
        (Command::ReadBuffers, &[0x05, 0x10, 0]),
        (Command::AllowCalls(true), &[0x1A, 0x0C, 1, 2]),
        (Command::AllowCalls(false), &[0x1A, 0x0C, 1, 0]),
        (policy(true, true), &[0x0F, 0x08, 2, 5, 0]),
        (policy(false, true), &[0x0F, 0x08, 2, 4, 0]),
        (Command::Disconnect { handle: 0x47, why: Status::ENDED }, &[0x06, 0x04, 3, 0x47, 0x00, 0x13]),
        (Command::EndAfterSilence { handle: 0x47, slots: 3200 }, &[0x37, 0x0C, 4, 0x47, 0x00, 0x80, 0x0C]),
        (Command::Prove { handle: 0x47 }, &[0x11, 0x04, 2, 0x47, 0x00]),
        (Command::Encrypt { handle: 0x47 }, &[0x13, 0x04, 3, 0x47, 0x00, 1]),
        (Command::ReadKeySize { handle: 0x47 }, &[0x08, 0x14, 2, 0x47, 0x00]),
        (Command::SetLowEnergySearch, &[0x0B, 0x20, 7, 1, 0x60, 0, 0x60, 0, 0, 0]),
        (Command::SearchLowEnergy(true), &[0x0C, 0x20, 2, 1, 1]),
        (Command::SearchLowEnergy(false), &[0x0C, 0x20, 2, 0, 1]),
    ] {
        assert_eq!(command.packet(), bytes, "{command:?}");
    }
    // Events 1 to 8, 16, 18, 22 to 24 for all; 34 with the strength of a signal;
    // 47 with what a device says of itself; 49 to 53 and 59 for simple pairing; 62 for
    // Low Energy.
    for (features, mask) in [
        (0, [0xFF, 0x80, 0xE2, 0x00, 0x00, 0x00, 0x00, 0x00]),
        (1 << 30, [0xFF, 0x80, 0xE2, 0x00, 0x02, 0x00, 0x00, 0x00]),
        (1 << 48, [0xFF, 0x80, 0xE2, 0x00, 0x00, 0x40, 0x00, 0x00]),
        (1 << 51, [0xFF, 0x80, 0xE2, 0x00, 0x00, 0x00, 0x1F, 0x04]),
        (1 << 38, [0xFF, 0x80, 0xE2, 0x00, 0x00, 0x00, 0x00, 0x20]),
        (u64::MAX, [0xFF, 0x80, 0xE2, 0x00, 0x02, 0x40, 0x1F, 0x24]),
    ] {
        assert_eq!(Command::ChooseEvents(Features(features)).packet(), [&[0x01, 0x0C, 8], &mask[..]].concat());
    }
    let unknown = Command::AskName {
        address: ADDRESS,
        paging: Paging::default(),
    };
    assert_eq!(unknown.packet()[9..], [2, 0, 0, 0], "a clock that is not known");
}

fn policy(switching: bool, sleeping: bool) -> Command {
    Command::AllowOnLinks { switching, sleeping }
}

/// The commands that begin with the address of a device.
#[test]
fn commands_about_a_device() {
    let (address, handle) = (ADDRESS, [0x01, 0x00, 0x00, 0x5D, 0x88, 0x34]);
    let paging = Paging {
        mode: 1,
        clock: Some(0x1234),
    };
    let call = Command::Call {
        address,
        paging,
        may_switch: true,
    };
    let refuse = Command::Refuse {
        address,
        why: Status::NOT_WANTED,
    };
    let code = Command::Code {
        address,
        digits: "0420".into(),
    };
    let key = Command::Key {
        address,
        key: LinkKey::copy_of(&core::array::from_fn(|index| index as u8)),
    };
    let coded = [4, b'0', b'4', b'2', b'0', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for (command, number, rest) in [
        (call, 0x0405u16, &[0x18, 0xCC, 1, 0, 0x34, 0x92, 1][..]),
        (Command::CallCancel(address), 0x0408, &[]),
        (Command::Accept { address, as_central: true }, 0x0409, &[0]),
        (Command::Accept { address, as_central: false }, 0x0409, &[1]),
        (refuse, 0x040A, &[0x0F]),
        (key, 0x040B, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]),
        (Command::NoKey(address), 0x040C, &[]),
        (code, 0x040D, &coded),
        (Command::NoCode(address), 0x040E, &[]),
        (Command::CanShowAndConfirm(address), 0x042B, &[1, 0, 5]),
        (Command::Same(address), 0x042C, &[]),
        (Command::NotSame(address), 0x042D, &[]),
        (Command::NoNumber(address), 0x042F, &[]),
        (Command::NothingElse(address), 0x0433, &[]),
        (Command::MayNotPair(address), 0x0434, &[0x18]),
    ] {
        let [low, high] = number.to_le_bytes();
        let expected = [&[low, high, 6 + rest.len() as u8], &handle[..], rest].concat();
        assert_eq!(command.packet(), expected, "{command:?}");
    }
}

#[test]
fn events_about_a_device() {
    let address = ADDRESS;
    let with = |before: &[u8], after: &[u8]| [before, &address.to_bytes(), after].concat();
    let connected = |handle, is_for_data| Event::Connected {
        address,
        is_for_data,
        handle,
        is_encrypted: false,
    };
    let keyed = [&[7; 16][..], &[5]].concat();
    let new_key = Event::NewKey {
        address,
        key: LinkKey::copy_of(&[7; 16]),
        kind: 5,
    };
    let abilities = Event::Abilities {
        address,
        input_and_output: 2,
    };
    for (code, bytes, event) in [
        (0x03, with(&[0, 0x47, 0], &[1, 0]), connected(Ok(0x47), true)),
        (0x03, with(&[4, 0, 0], &[1, 0]), connected(Err(Status(4)), true)),
        (0x03, with(&[0, 0x48, 0], &[2, 0]), connected(Ok(0x48), false)),
        (0x04, with(&[], &[0x40, 0x25, 0, 1]), Event::Called { address, is_for_data: true }),
        (0x04, with(&[], &[0x40, 0x25, 0, 0]), Event::Called { address, is_for_data: false }),
        (0x05, vec![0, 0x47, 0, 0x13], Event::Disconnected { handle: 0x47, why: Status(0x13) }),
        (0x06, vec![0, 0x47, 0], Event::Proven { handle: 0x47, result: Ok(()) }),
        (0x06, vec![5, 0x47, 0], Event::Proven { handle: 0x47, result: Err(Status(5)) }),
        (0x08, vec![0, 0x47, 0, 1], Event::Encrypted { handle: 0x47, result: Ok(true) }),
        (0x08, vec![0, 0x47, 0, 0], Event::Encrypted { handle: 0x47, result: Ok(false) }),
        (0x08, vec![0x25, 0x47, 0, 1], Event::Encrypted { handle: 0x47, result: Err(Status(0x25)) }),
        (0x13, vec![2, 0x47, 0, 3, 0, 0x48, 0, 1, 0], Event::Sent(vec![(0x47, 3), (0x48, 1)])),
        (0x13, vec![9, 0x47, 0, 3, 0, 0x48, 0], Event::Sent(vec![(0x47, 3)])),
        (0x12, with(&[0], &[0]), Event::PlacesChanged { address, is_leading: true }),
        (0x12, with(&[0], &[1]), Event::PlacesChanged { address, is_leading: false }),
        (0x16, with(&[], &[]), Event::CodeWanted(address)),
        (0x17, with(&[], &[]), Event::KeyWanted(address)),
        (0x18, with(&[], &keyed), new_key),
        (0x31, with(&[], &[]), Event::AbilitiesWanted(address)),
        (0x32, with(&[], &[2, 0, 5]), abilities),
        (0x33, with(&[], &[0x40, 0xE2, 0x01, 0]), Event::ConfirmationWanted { address, number: 123_456 }),
        (0x34, with(&[], &[]), Event::NumberWanted(address)),
        (0x35, with(&[], &[]), Event::SomethingElseWanted(address)),
        (0x3B, with(&[], &[0x40, 0xE2, 0x01, 0]), Event::NumberToType { address, number: 123_456 }),
    ] {
        assert_eq!(Event::read(code, &bytes), Some(event), "{code:#x}");
        // Every one that is too short is none, but one with a list.
        for length in (0..bytes.len()).filter(|_| code != 0x13) {
            let cut = Event::read(code, &bytes[..length]);
            assert!(cut.is_none() || length >= bytes.len() - 2, "{code:#x}, {length}");
        }
    }
    // The connection is still there, and the two ends are where they were.
    assert_eq!(Event::read(0x12, &with(&[0x0C], &[0])), None);
    assert_eq!(Event::read(0x05, &[0x0C, 0x47, 0, 0x13]), None);
}

#[test]
fn nothing_is_kept_of_packets_that_were_taken_out() {
    let mut pieces = Pieces::new(Header::Event);
    for _ in 0..1000 {
        pieces.add(&[0x01, 1, 0, 0x01], 0);
        assert_eq!(*pieces.next().unwrap(), [0x01, 1, 0]);
        assert_eq!(pieces.next(), None);
        pieces.add(&[1, 0], 0);
        assert_eq!(*pieces.next().unwrap(), [0x01, 1, 0]);
    }
    assert!(format!("{pieces:?}").len() < 200);
}

#[test]
fn how_much_room_there_is() {
    let buffers = Buffers { size: 310, count: 10 };
    assert_eq!(hci::read_buffers(&[0x36, 0x01, 64, 10, 0, 8, 0]), Some(buffers));
    assert_eq!(hci::read_buffers(&[0, 0, 64, 10, 0, 8, 0]), None);
    assert_eq!(hci::read_buffers(&[0x36, 0x01, 64, 0, 0, 8, 0]), None);
    assert_eq!(hci::read_buffers(&[0x36, 0x01, 64, 10]), None);
}

#[test]
fn a_key_is_not_shown() {
    assert_eq!(format!("{:?}", LinkKey::copy_of(&[7; 16])), "LinkKey(..)");
}

#[test]
fn a_name_is_filled_up_and_ends_with_a_zero() {
    let packet = Command::SetName("DuffOS".into()).packet();
    assert_eq!(packet[..3], [0x13, 0x0C, 248]);
    assert_eq!(packet.len(), 251);
    assert!(packet[3..].starts_with(b"DuffOS\0"));
    let long = Command::SetName("x".repeat(300)).packet();
    assert_eq!(long.len(), 251);
    assert_eq!(long[249..], [b'x', 0]);
}

fn found(name: Option<&str>, strength: Option<i8>) -> Found {
    Found {
        address: ADDRESS,
        class: Class(0x00_2540),
        paging: Paging {
            mode: 1,
            clock: Some(0x1234),
        },
        strength,
        name: name.map(Into::into),
    }
}

const PLAIN: [u8; 14] = [0x01, 0x00, 0x00, 0x5D, 0x88, 0x34, 1, 0, 0, 0x40, 0x25, 0x00, 0x34, 0x12];
const WITH_STRENGTH: [u8; 14] = [0x01, 0x00, 0x00, 0x5D, 0x88, 0x34, 1, 0, 0x40, 0x25, 0x00, 0x34, 0x12, 0xC4];

#[test]
fn devices_that_were_found() {
    let one = [&[1][..], &PLAIN].concat();
    assert_eq!(Event::read(0x02, &one), Some(Event::Found(vec![found(None, None)])));
    let two = [&[2][..], &WITH_STRENGTH, &WITH_STRENGTH].concat();
    let expected = found(None, Some(-60));
    assert_eq!(Event::read(0x22, &two), Some(Event::Found(vec![expected.clone(), expected.clone()])));
    // More are announced than there are.
    let cut = [&[200][..], &WITH_STRENGTH, &WITH_STRENGTH[..13]].concat();
    assert_eq!(Event::read(0x22, &cut), Some(Event::Found(vec![expected])));
    assert_eq!(Event::read(0x22, &[]), None);
}

#[test]
fn what_a_device_says_of_itself() {
    let read = |pieces: &[u8]| {
        let event = [&[1][..], &WITH_STRENGTH, pieces].concat();
        match Event::read(0x2F, &event) {
            Some(Event::Found(found)) => found[0].name.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(read(b"\x03\x03\x24\x11\x05\x09K480\0\0"), Some("K480".into()));
    assert_eq!(read(b"\x05\x08Keyb\x03\x03\x24\x11"), Some("Keyb".into()));
    assert_eq!(read(b"\x05\x08Keyb\x09\x09Keyboard"), Some("Keyboard".into()));
    // Behind the end, longer than there are bytes, without a type.
    assert_eq!(read(b"\0\x05\x09K480"), None);
    assert_eq!(read(b"\xFF\x09K480"), None);
    assert_eq!(read(b"\x03\x08Ab\xFF\x09K480"), Some("Ab".into()));
    assert_eq!(read(b"\x01"), None);
    assert_eq!(read(b""), None);
}

#[test]
fn answers() {
    let answer = |opcode, room, result, is_begun| {
        Some(Event::Answer {
            opcode,
            room,
            result,
            is_begun,
        })
    };
    assert_eq!(Event::read(0x0E, &[1, 0x09, 0x10, 0, 7, 8]), answer(0x1009, 1, Ok(&[7, 8]), false));
    assert_eq!(Event::read(0x0E, &[0, 0x09, 0x10, 1, 7, 8]), answer(0x1009, 0, Err(Status(1)), false));
    assert_eq!(Event::read(0x0F, &[0, 1, 0x01, 0x04]), answer(0x0401, 1, Ok(&[]), true));
    assert_eq!(Event::read(0x0F, &[0x0C, 1, 0x01, 0x04]), answer(0x0401, 1, Err(Status(0x0C)), true));
    // Only that there is room again.
    assert_eq!(Event::read(0x0E, &[2, 0, 0]), answer(0, 2, Err(Status::UNSPECIFIED), false));
    assert_eq!(Event::read(0x0E, &[2, 0]), None);
    assert_eq!(Event::read(0x0F, &[0, 1, 0x01]), None);
    // An event nobody knows.
    assert_eq!(Event::read(0xFF, &[1, 2, 3]), None);
    assert_eq!(Event::read(0x00, &[]), None);
}

#[test]
fn how_things_are_written() {
    assert_eq!(ADDRESS.to_string(), "34:88:5D:00:00:01");
    assert_eq!(Version(6).to_string(), "4.0");
    assert_eq!(Version(12).to_string(), "5.3");
    assert_eq!(Version(200).to_string(), "version 200");
    assert_eq!(Status(4).to_string(), "the device does not answer (error 0x04)");
    assert_eq!(Status(0xEE).to_string(), "unspecified error (error 0xee)");
}

#[test]
fn what_a_class_says() {
    for (class, kind) in [
        (0x00_2540, Kind::Keyboard),
        (0x00_2580, Kind::Mouse),
        (0x00_25C0, Kind::KeyboardAndMouse),
        (0x00_0508, Kind::OtherInput),
        (0x24_0404, Kind::Other),
        (0x00_0104, Kind::Other),
        (0, Kind::Other),
    ] {
        assert_eq!(Class(class).kind(), kind, "{class:06x}");
    }
    assert!(Kind::KeyboardAndMouse.has_keys() && Kind::KeyboardAndMouse.moves_the_pointer());
    assert!(!Kind::Mouse.has_keys() && !Kind::Keyboard.moves_the_pointer());
}

#[test]
fn names_that_play_tricks() {
    let clean = |bytes: &[u8]| name::clean(bytes);
    assert_eq!(clean(b"K480\0rest"), Some("K480".into()));
    assert_eq!(clean("Tastatur von Jürgen".as_bytes()), Some("Tastatur von Jürgen".into()));
    assert_eq!(clean(b"  two \n\t lines\r\n"), Some("two lines".into()));
    assert_eq!(clean("\u{202E}draobyek\u{200B}\x1B[2J".as_bytes()), Some("draobyek[2J".into()));
    assert_eq!(clean(b"\xFF\xFEmouse\xC3"), Some("mouse".into()));
    for nothing in [&b""[..], b"\0name", b" \n ", "\u{200B}\u{FEFF}\u{3164}".as_bytes(), b"\xFF\xFF"] {
        assert_eq!(clean(nothing), None);
    }
    let long = clean("\u{1F600}".repeat(100).as_bytes()).unwrap();
    assert_eq!(long.chars().count(), 60);
}

/// What devices say to everybody over Low Energy.
#[test]
fn devices_that_were_heard() {
    let heard = |about: &[u8], strength: u8| {
        let head = [2, 1, 0, 1, 0x01, 0x00, 0x00, 0x5D, 0x88, 0x34, about.len() as u8];
        match Event::read(0x3E, &[&head[..], about, &[strength]].concat()) {
            Some(Event::Heard(mut all)) if all.len() == 1 => all.remove(0),
            other => panic!("{other:?}"),
        }
    };
    let read = heard(b"\x02\x01\x06\x03\x19\xC2\x03\x05\x09Mick", 0xC4);
    let expected = Heard {
        address: ADDRESS,
        is_only_low_energy: true,
        kind: Some(Kind::Mouse),
        name: Some("Mick".into()),
        strength: Some(-60),
    };
    assert_eq!(read, expected);
    assert!(!heard(b"\x02\x01\x02", 0).is_only_low_energy);
    assert_eq!(heard(b"", 127).strength, None, "it does not say");
    // By its service, whatever else there is; what it looks like says more.
    assert_eq!(heard(b"\x05\x02\x0F\x18\x12\x18", 0).kind, Some(Kind::OtherInput));
    assert_eq!(heard(b"\x03\x03\x12\x18\x03\x19\xC1\x03", 0).kind, Some(Kind::Keyboard));
    assert_eq!(heard(b"\x03\x03\x0F\x18\x03\x19\x00\x04", 0).kind, None);
    // Something about a connection, and pieces that are none.
    assert_eq!(Event::read(0x3E, &[1, 0, 0, 0]), None);
    assert_eq!(Event::read(0x3E, &[2]), None);
    assert_eq!(Event::read(0x3E, &[2, 9, 0, 1, 1, 2, 3]), Some(Event::Heard(Vec::new())));
    assert_eq!(Event::read(0x3E, &[2, 1, 0, 1, 1, 0, 0, 0x5D, 0x88, 0x34, 200, 1, 2]), Some(Event::Heard(Vec::new())));
}
