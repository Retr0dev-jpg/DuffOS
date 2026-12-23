//! The bytes themselves.

use crate::address::Address;
use crate::class::{Class, Kind};
use crate::hci::{Command, Detail, Event, Found, Paging, Status, Version};
use crate::name;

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
        (Command::Inquiry, &[0x01, 0x04, 5, 0x33, 0x8B, 0x9E, 4, 0]),
        (Command::InquiryCancel, &[0x02, 0x04, 0]),
        (named, &[0x19, 0x04, 10, 0x01, 0x00, 0x00, 0x5D, 0x88, 0x34, 1, 0, 0x34, 0x92]),
        (Command::AskNameCancel(ADDRESS), &[0x1A, 0x04, 6, 0x01, 0x00, 0x00, 0x5D, 0x88, 0x34]),
    ] {
        assert_eq!(command.packet(), bytes, "{command:?}");
    }
    let unknown = Command::AskName {
        address: ADDRESS,
        paging: Paging::default(),
    };
    assert_eq!(unknown.packet()[9..], [0, 0, 0, 0], "a clock that is not known");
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
    let long = clean("ä".repeat(200).as_bytes()).unwrap();
    assert_eq!(long.chars().count(), 64);
}
