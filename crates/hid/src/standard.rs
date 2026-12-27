//! What the standards themselves show: their keyboards, mice and joystick, and the reports that
//! they print for them. These tests are there because everything else in this crate, and the devices
//! that it is tried with, was written by the same hands.
//!
//! The chapters are those of the Device Class Definition for HID 1.11. The descriptors were written
//! anew from what is said there about the fields.

use alloc::vec::Vec;

use crate::samples::{BOOT_KEYBOARD, BOOT_MOUSE};
use crate::*;

fn keyboard(descriptor: &[u8]) -> KeyReader {
    match roles(&parse(descriptor).unwrap()).into_iter().next() {
        Some(Role::Keyboard(map)) => KeyReader::new(map),
        other => panic!("{other:?}"),
    }
}

/// The keys that go down with a report, and those that go up.
type Keys = (Vec<u8>, Vec<u8>);

fn change(reader: &mut KeyReader, report: &[u8]) -> Keys {
    let (mut down, mut up) = (Vec::new(), Vec::new());
    reader.report(report, &mut |change| if change.pressed { down.push(change.usage) } else { up.push(change.usage) });
    (down, up)
}

/// Appendix E says in the descriptors of its interfaces how long the report descriptors are.
#[test]
fn the_keyboard_and_the_mouse_are_as_long_as_they_say() {
    assert_eq!((BOOT_KEYBOARD.len(), BOOT_MOUSE.len()), (0x3F, 0x32));
}

/// Appendix C: a byte for the modifier keys and a list of three keys.
#[test]
fn a_keyboard_that_cannot_tell_all_keys_apart() {
    #[rustfmt::skip]
    let descriptor = [
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, // A keyboard.
        0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, // The modifiers.
        0x19, 0x00, 0x29, 0x65, 0x25, 0x65, 0x75, 0x08, 0x95, 0x03, 0x81, 0x00, // Three keys.
        0xC0,
    ];
    let mut reader = keyboard(&descriptor);
    assert_eq!(reader.map().most_keys(), Some(3));
    const RIGHT_ALT: u8 = 0xE6;
    let nothing = || (vec![], vec![]);
    let steps: [([u8; 4], Keys); 9] = [
        ([0x00, 0, 0, 0], nothing()),
        ([0x40, 0, 0, 0], (vec![RIGHT_ALT], vec![])),
        ([0x40, 0x04, 0, 0], (vec![0x04], vec![])),
        ([0x40, 0x04, 0x1B, 0], (vec![0x1B], vec![])),
        ([0x40, 0x04, 0x05, 0x1B], (vec![0x05], vec![])),
        // Q as well: it cannot tell which keys are down, except for the modifiers.
        ([0x40, 1, 1, 1], nothing()),
        // A goes, so there is room for Q.
        ([0x40, 0x05, 0x14, 0x1B], (vec![0x14], vec![0x04])),
        ([0x40, 0x1B, 0, 0], (vec![], vec![0x05, 0x14])),
        ([0x00, 0, 0, 0], (vec![], vec![RIGHT_ALT, 0x1B])),
    ];
    for (report, expected) in &steps {
        assert_eq!(change(&mut reader, report), *expected, "{report:02x?}");
    }
    // The right Alt key is let go while too many keys are down.
    change(&mut reader, &[0x40, 0x04, 0x05, 0x1B]);
    assert_eq!(change(&mut reader, &[0x00, 1, 1, 1]), (vec![], vec![RIGHT_ALT]));
}

/// Section 8.3: the left Alt key, the right Ctrl key and Del, down and up in that order.
#[test]
fn three_keys_at_once() {
    let mut reader = keyboard(BOOT_KEYBOARD);
    let report = |modifiers, key| [modifiers, 0, key, 0, 0, 0, 0, 0];
    for (modifiers, key, expected) in [
        (0x04, 0, (vec![0xE2], vec![])),
        (0x14, 0, (vec![0xE4], vec![])),
        (0x14, 0x4C, (vec![0x4C], vec![])),
        (0x14, 0, (vec![], vec![0x4C])),
        (0x04, 0, (vec![], vec![0xE4])),
        (0x00, 0, (vec![], vec![0xE2])),
    ] {
        assert_eq!(change(&mut reader, &report(modifiers, key)), expected);
    }
}

/// Section 8.5: the number of a report can be said after a collection has begun.
#[test]
fn a_mouse_with_a_number_for_its_report() {
    #[rustfmt::skip]
    let descriptor = [
        0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x01, 0xA1, 0x00, 0x85, 0x0A,
        0x09, 0x30, 0x09, 0x31, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x02, 0x81, 0x06,
        0x05, 0x09, 0x19, 0x01, 0x29, 0x03, 0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02,
        0x95, 0x01, 0x75, 0x05, 0x81, 0x03,
        0xC0, 0xC0,
    ];
    let Some(Role::Mouse(map)) = roles(&parse(&descriptor).unwrap()).into_iter().next() else { panic!() };
    let mut reader = PointerReader::new(map);
    let moved = |dx, dy, buttons| Some(PointerChange { motion: Motion::Relative { dx, dy }, wheel: 0, pan: 0, buttons });
    assert_eq!(reader.report(&[0x0A, 5, 0xFB, 0b001]), moved(5, -5, 1));
    assert_eq!(reader.report(&[0x0A, 0, 0, 0b110]), moved(0, 0, 0b110));
    assert_eq!(reader.report(&[0x0B, 5, 5, 0b001]), None);
}

/// Appendix F.5: a pad of 17 keys whose list does not name the keys but counts them.
#[test]
fn a_list_of_keys_that_begins_at_num_lock() {
    #[rustfmt::skip]
    let descriptor = [
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07,
        0x09, 0x00, 0x19, 0x53, 0x29, 0x63, 0x15, 0x00, 0x25, 0x11, 0x75, 0x08, 0x95, 0x03, 0x81, 0x00,
        0xC0,
    ];
    let mut reader = keyboard(&descriptor);
    // Zero is the key with the number zero, which there is none.
    assert_eq!(change(&mut reader, &[0, 0, 0]), (vec![], vec![]));
    assert_eq!(change(&mut reader, &[0x0B, 0, 0]), (vec![0x5D], vec![]));
    assert_eq!(change(&mut reader, &[0x01, 0x11, 0]), (vec![0x53, 0x63], vec![0x5D]));
    // Beyond the end of the list.
    assert_eq!(change(&mut reader, &[0x12, 0xFF, 0]), (vec![], vec![0x53, 0x63]));
}

/// The same appendix: A, F1 and the five of the number pad in the boot protocol.
#[test]
fn a_letter_a_function_key_and_a_digit() {
    assert_eq!(change(&mut keyboard(BOOT_KEYBOARD), &[0, 0, 0x04, 0x3A, 0x5D, 0, 0, 0]), (vec![0x04, 0x3A, 0x5D], vec![]));
}

/// Appendix D.1: X and Y, a hat of four bits that can point nowhere, four buttons, and what was put away
/// with push for the throttle.
#[test]
fn a_joystick() {
    #[rustfmt::skip]
    let descriptor = [
        0x05, 0x01, 0x09, 0x04, 0xA1, 0x01, 0x09, 0x01, 0xA1, 0x00,
        0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x02, 0xA4, 0x09, 0x30, 0x09, 0x31, 0x81, 0x02,
        0x09, 0x39, 0x15, 0x00, 0x25, 0x03, 0x35, 0x00, 0x46, 0x0E, 0x01, 0x65, 0x14, 0x95, 0x01, 0x75, 0x04, 0x81, 0x42,
        0x15, 0x00, 0x25, 0x01, 0x95, 0x02, 0x75, 0x01, 0x05, 0x09, 0x19, 0x01, 0x29, 0x02, 0x65, 0x00, 0x81, 0x02,
        0xC0,
        0x19, 0x03, 0x29, 0x04, 0x81, 0x02,
        0xB4, 0x09, 0x36, 0x95, 0x01, 0x81, 0x02,
        0xC0,
    ];
    let descriptor = parse(&descriptor).unwrap();
    assert_eq!(descriptor.longest(FieldKind::Input), 4);
    let fields: Vec<(u32, u8, u16, (i32, i32))> =
        descriptor.fields.iter().map(|field| (field.bit, field.size, field.count, field.logical)).collect();
    assert_eq!(fields, [(0, 8, 2, (-127, 127)), (16, 4, 1, (0, 3)), (20, 1, 2, (0, 1)), (22, 1, 2, (0, 1)), (24, 8, 1, (-127, 127))]);
    assert!(descriptor.fields[1].flags.has_null());
    // Nobody works a computer with it.
    assert_eq!(roles(&descriptor), []);
}

/// Section 6.2.2.7: a mouse with 400 counts for an inch.
#[test]
fn how_far_a_mouse_has_gone() {
    #[rustfmt::skip]
    let descriptor = [
        0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x30, 0x15, 0x81, 0x25, 0x7F, 0x36, 0x99, 0xF3, 0x46, 0x67, 0x0C,
        0x55, 0x0C, 0x65, 0x13, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06, 0xC0,
    ];
    let field = &parse(&descriptor).unwrap().fields[0];
    assert_eq!((field.physical, field.unit), ((-3175, 3175), Unit { code: 0x13, exponent: -4 }));
    // 254 counts are 0.635 inches, in hundredths of a millimetre.
    assert_eq!(field.length(), 1613);
}

/// The volume, the music, the brightness and the switch of the computer by their numbers in the HID
/// Usage Tables 1.5, tables 4.1 and 15.1, each on a device that has only that.
#[test]
fn keys_for_the_whole_computer() {
    for (page, application, id, expected) in [
        (0x01, 0x80, 0x81, Some(Control::Power)),
        (0x01, 0x80, 0x82, Some(Control::Sleep)),
        (0x01, 0x80, 0x83, None),
        (0x0C, 0x01, 0x30, Some(Control::Power)),
        (0x0C, 0x01, 0x32, Some(Control::Sleep)),
        (0x0C, 0x01, 0x6F, Some(Control::BrightnessUp)),
        (0x0C, 0x01, 0x70, Some(Control::BrightnessDown)),
        (0x0C, 0x01, 0xB0, Some(Control::PlayPause)),
        (0x0C, 0x01, 0xB1, Some(Control::PlayPause)),
        (0x0C, 0x01, 0xB5, Some(Control::Next)),
        (0x0C, 0x01, 0xB6, Some(Control::Previous)),
        (0x0C, 0x01, 0xB7, Some(Control::Stop)),
        (0x0C, 0x01, 0xCD, Some(Control::PlayPause)),
        (0x0C, 0x01, 0xE2, Some(Control::Mute)),
        (0x0C, 0x01, 0xE9, Some(Control::VolumeUp)),
        (0x0C, 0x01, 0xEA, Some(Control::VolumeDown)),
    ] {
        let descriptor =
            [0x05, page, 0x09, application, 0xA1, 0x01, 0x09, id, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0xC0];
        let found = roles(&parse(&descriptor).unwrap());
        let Some(expected) = expected else {
            assert_eq!(found, []);
            continue;
        };
        let [Role::Controls(map)] = &found[..] else { panic!("{id:02x}") };
        let mut heard = Vec::new();
        ControlReader::new(map.clone()).report(&[1], &mut |control| heard.push(control));
        assert_eq!(heard, [expected], "{id:02x}");
    }
}

/// Usage Tables 16.1: a pen can call itself by either of two names as a whole.
#[test]
fn a_stylus_is_a_pen() {
    let mut descriptor = samples::PEN.to_vec();
    assert_eq!(descriptor[2..4], [0x09, 0x02]);
    descriptor[3] = 0x20;
    let roles = |bytes: &[u8]| roles(&parse(bytes).unwrap());
    assert!(matches!(roles(&descriptor)[..], [Role::Tablet(_)]));
    assert_eq!(roles(&descriptor), roles(samples::PEN));
}
