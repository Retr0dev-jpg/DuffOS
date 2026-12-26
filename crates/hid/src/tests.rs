//! Whole devices: their descriptors, what is made out of them, and reports as
//! they send them. And devices that are broken or mean harm.

use crate::*;

fn roles_of(descriptor: &[u8]) -> Vec<Role> {
    roles(&parse(descriptor).unwrap())
}

/// The names of the roles, to compare all of them at once.
fn names(roles: &[Role]) -> Vec<&'static str> {
    let name = |role: &Role| match role {
        Role::Keyboard(_) => "keyboard",
        Role::Mouse(_) => "mouse",
        Role::Tablet(_) => "tablet",
        Role::TouchScreen(_) => "touch screen",
        Role::Touchpad(_) => "touchpad",
        Role::Controls(_) => "controls",
    };
    roles.iter().map(name).collect()
}

fn keys(descriptor: &[u8]) -> KeyReader {
    let find = |role| if let Role::Keyboard(map) = role { Some(map) } else { None };
    KeyReader::new(roles_of(descriptor).into_iter().find_map(find).unwrap())
}

fn pointer(descriptor: &[u8]) -> PointerReader {
    let find = |role| if let Role::Mouse(map) | Role::Tablet(map) = role { Some(map) } else { None };
    PointerReader::new(roles_of(descriptor).into_iter().find_map(find).unwrap())
}

fn contacts(descriptor: &[u8]) -> ContactMap {
    let find = |role| if let Role::TouchScreen(map) | Role::Touchpad(map) = role { Some(map) } else { None };
    roles_of(descriptor).into_iter().find_map(find).unwrap()
}

fn controls(descriptor: &[u8]) -> ControlReader {
    let find = |role| if let Role::Controls(map) = role { Some(map) } else { None };
    ControlReader::new(roles_of(descriptor).into_iter().find_map(find).unwrap())
}

fn typed(reader: &mut KeyReader, report: &[u8]) -> Vec<(u8, bool)> {
    let mut changes = Vec::new();
    reader.report(report, &mut |change| changes.push((change.usage, change.pressed)));
    changes
}

fn pressed(reader: &mut ControlReader, report: &[u8]) -> Vec<Control> {
    let mut pressed = Vec::new();
    reader.report(report, &mut |control| pressed.push(control));
    pressed
}

const fn moved(dx: i16, dy: i16, wheel: i8, pan: i8, buttons: u8) -> Option<PointerChange> {
    Some(PointerChange {
        motion: Motion::Relative { dx, dy },
        wheel,
        pan,
        buttons,
    })
}

const fn placed(x: u16, y: u16, wheel: i8, buttons: u8) -> Option<PointerChange> {
    Some(PointerChange {
        motion: Motion::Absolute { x, y },
        wheel,
        pan: 0,
        buttons,
    })
}

#[test]
fn what_the_devices_are() {
    use crate::samples::*;
    let cases: [(&[u8], usize, &[&str]); 13] = [
        (QEMU_KEYBOARD, 8, &["keyboard"]),
        (QEMU_MOUSE, 4, &["mouse"]),
        (QEMU_TABLET, 6, &["tablet"]),
        (QEMU_PEN_TABLET, 8, &["mouse"]),
        (BOOT_KEYBOARD, 8, &["keyboard"]),
        (BOOT_MOUSE, 3, &["mouse"]),
        (RECEIVER_MOUSE, 8, &["mouse", "controls"]),
        (MANY_KEYS_KEYBOARD, 32, &["keyboard"]),
        (SEVERAL_IN_ONE, 12, &["keyboard", "mouse", "controls"]),
        (PEN, 8, &["tablet"]),
        (TOUCH_SCREEN, 36, &["touch screen"]),
        (TOUCHPAD, 20, &["mouse", "touchpad"]),
        (SENSOR, 8, &[]),
    ];
    for (bytes, longest, expected) in cases {
        let descriptor = parse(bytes).unwrap();
        assert_eq!(names(&roles(&descriptor)), expected);
        assert_eq!(descriptor.longest(FieldKind::Input), longest, "{expected:?}");
    }
}

#[test]
fn a_keyboard_of_six_keys() {
    for descriptor in [samples::BOOT_KEYBOARD, samples::QEMU_KEYBOARD] {
        let mut reader = keys(descriptor);
        assert_eq!(reader.map().most_keys(), Some(6));
        assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0, 0, 0, 0, 0]), [(0x04, true)]);
        // The same report again: nothing changed.
        assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0, 0, 0, 0, 0]), []);
        // A second key; the first one moves to another place in the report.
        assert_eq!(typed(&mut reader, &[0, 0, 0x05, 0x04, 0, 0, 0, 0]), [(0x05, true)]);
        assert_eq!(typed(&mut reader, &[0, 0, 0x05, 0, 0, 0, 0, 0]), [(0x04, false)]);
        // Shift comes, the key goes, and two others come in the order of the
        // report, all at once.
        assert_eq!(
            typed(&mut reader, &[0x02, 0, 0x09, 0x07, 0, 0, 0, 0]),
            [(0xE1, true), (0x05, false), (0x09, true), (0x07, true)]
        );
        assert_eq!(typed(&mut reader, &[0; 8]), [(0xE1, false), (0x07, false), (0x09, false)]);
        // Every modifier has its bit.
        let all: Vec<(u8, bool)> = (0xE0..=0xE7).map(|usage| (usage, true)).collect();
        assert_eq!(typed(&mut reader, &[0xFF, 0, 0, 0, 0, 0, 0, 0]), all);
        let mut released = Vec::new();
        reader.release_all(&mut |change| released.push((change.usage, change.pressed)));
        assert_eq!(released, (0xE0..=0xE7).map(|usage| (usage, false)).collect::<Vec<_>>());
        assert_eq!(reader, keys(descriptor));
    }
}

#[test]
fn damaged_reports_of_a_keyboard_change_nothing() {
    let mut reader = keys(samples::BOOT_KEYBOARD);
    assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0x05, 0, 0, 0, 0]).len(), 2);
    // Too many keys at once: the keyboard says so in every place. The keys that
    // were down stay down, and Shift is held.
    assert_eq!(typed(&mut reader, &[0x02, 0, 1, 1, 1, 1, 1, 1]), [(0xE1, true)]);
    assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0x05, 0, 0, 0, 0]), [(0xE1, false)]);
    // Every error counts, also in one place only and with keys beside it. When the keyboard
    // is broken nothing of it is believed.
    for error in 2..=3 {
        assert_eq!(typed(&mut reader, &[0x02, 0, 0x04, error, 0x07, 0, 0, 0]), []);
    }
    assert_eq!(typed(&mut reader, &[0, 0, 0x04, 1, 0x07, 0, 0, 0]), []);
    assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0x05, 0, 0, 0, 0]), []);
    for length in 0..8 {
        assert_eq!(typed(&mut reader, &[0; 8][..length]), []);
    }
    // A key named twice is pressed once.
    assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0x05, 0x07, 0x07, 0, 0]), [(0x07, true)]);
    // This keyboard knows no key above 0x65: it is as if there was none.
    assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0x05, 0x07, 0x66, 0, 0]), []);
    // A longer report: the first eight bytes count.
    assert_eq!(typed(&mut reader, &[0, 0, 0x04, 0x05, 0, 0, 0, 0, 0x09, 0x0A]), [(0x07, false)]);
}

#[test]
fn a_keyboard_with_a_bit_for_every_key() {
    let mut reader = keys(samples::MANY_KEYS_KEYBOARD);
    assert_eq!(reader.map().most_keys(), None);
    // Its number, the modifiers, then 30 bytes with a bit for each key.
    let mut report = [0; 32];
    report[0] = 6;
    assert_eq!(typed(&mut reader, &report), []);
    // Twenty letters at once: the keys 0x04 to 0x17.
    let twenty: Vec<u8> = (0x04..0x18).collect();
    for usage in &twenty {
        report[2 + usize::from(usage / 8)] |= 1 << (usage % 8);
    }
    report[1] = 0x01;
    let mut expected = vec![(0xE0, true)];
    expected.extend(twenty.iter().map(|&usage| (usage, true)));
    assert_eq!(typed(&mut reader, &report), expected);
    // One of them goes. The modifier also has a bit among the others, which
    // changes nothing as long as one of the two is set.
    report[2] &= !(1 << 4);
    report[1] = 0;
    report[2 + 28] = 0x01;
    assert_eq!(typed(&mut reader, &report), [(0x04, false)]);
    report[2 + 28] = 0;
    assert_eq!(typed(&mut reader, &report), [(0xE0, false)]);
    // The report of somebody else, and one that is cut off.
    assert_eq!(typed(&mut reader, &[7; 32]), []);
    assert_eq!(typed(&mut reader, &report[..31]), []);
    let mut released = 0;
    reader.release_all(&mut |change| released += u32::from(!change.pressed));
    assert_eq!(released, 19);
}

#[test]
fn a_key_in_one_report_is_not_let_go_by_another() {
    // The keyboard of many keys behind one with a list of six: some firmware
    // sends the first six keys in the list and the others as bits.
    let both = [samples::SEVERAL_IN_ONE, samples::MANY_KEYS_KEYBOARD].concat();
    let mut reader = keys(&both);
    assert_eq!(reader.map().most_keys(), None);
    assert_eq!(typed(&mut reader, &[1, 0x02, 0, 0x04, 0, 0, 0, 0, 0]), [(0xE1, true), (0x04, true)]);
    let mut bits = [0; 32];
    bits[0] = 6;
    bits[2] = 1 << 5;
    assert_eq!(typed(&mut reader, &bits), [(0x05, true)]);
    // The key 0x04 is down in both now; it goes when the second one lets go.
    bits[2] |= 1 << 4;
    assert_eq!(typed(&mut reader, &bits), []);
    assert_eq!(typed(&mut reader, &[1, 0, 0, 0, 0, 0, 0, 0, 0]), [(0xE1, false)]);
    bits[2] = 0;
    assert_eq!(typed(&mut reader, &bits), [(0x04, false), (0x05, false)]);
}

#[test]
fn a_list_of_keys_with_the_largest_numbers_there_are() {
    // Two numbers of 32 bits, over the whole range, for the keys from 0x04 on.
    // What a report says is taken for a place in a list, and nearly every place
    // is far behind the end of it.
    let descriptor = [
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0x04, 0x29, 0x65, 0x17, 0x00, 0x00, 0x00, 0x80, 0x27, 0xFF, 0xFF, 0xFF, 0x7F,
        0x75, 0x20, 0x95, 0x02, 0x81, 0x00, 0xC0,
    ];
    let mut reader = keys(&descriptor);
    let report = |first: i32, second: i32| [first.to_le_bytes(), second.to_le_bytes()].concat();
    assert_eq!(typed(&mut reader, &report(i32::MIN, i32::MAX)), [(0x04, true)]);
    assert_eq!(typed(&mut reader, &report(i32::MIN + 1, i32::MIN + 0x61)), [(0x04, false), (0x05, true), (0x65, true)]);
    assert_eq!(typed(&mut reader, &report(i32::MIN + 0x62, 0)), [(0x05, false), (0x65, false)]);
}

#[test]
fn the_lights_of_a_keyboard() {
    let lights = |descriptor, lights| keys(descriptor).map().light_report(lights);
    let report = |number, bytes: &[u8]| {
        Some(LightReport {
            number,
            bytes: bytes.to_vec(),
        })
    };
    // Num Lock, Caps Lock and Scroll Lock are the lowest three bits in all of
    // them, and the two lights above are not touched.
    assert_eq!(lights(samples::BOOT_KEYBOARD, 0b101), report(0, &[0b101]));
    assert_eq!(lights(samples::QEMU_KEYBOARD, 0xFF), report(0, &[0b111]));
    // With a number in front if the reports have one.
    assert_eq!(lights(samples::MANY_KEYS_KEYBOARD, 0b010), report(6, &[6, 0b010]));
    assert_eq!(lights(samples::SEVERAL_IN_ONE, 0), report(1, &[1, 0]));
    // A keypad without lights.
    let without: Vec<u8> = [&samples::BOOT_KEYBOARD[..32], &samples::BOOT_KEYBOARD[46..]].concat();
    let reader = keys(&without);
    assert!(!reader.map().has_lights());
    assert_eq!(reader.map().light_report(7), None);
}

#[test]
fn mice() {
    let mut mouse = pointer(samples::QEMU_MOUSE);
    assert_eq!((mouse.map().buttons(), mouse.map().has_wheel(), mouse.map().has_pan()), (5, true, false));
    // Left button, right 5, up 3.
    assert_eq!(mouse.report(&[0x01, 5, 0xFD, 0]), moved(5, -3, 0, 0, 0x01));
    // Nothing new, although the button is still down.
    assert_eq!(mouse.report(&[0x01, 0, 0, 0]), None);
    // The wheel turned towards the user: the report counts down. The two buttons
    // at the side.
    assert_eq!(mouse.report(&[0x18, 0x80, 0x7F, 0xFF]), moved(-128, 127, 1, 0, 0x18));
    assert_eq!(mouse.report(&[0x18, 0, 0, 0x80]), moved(0, 0, 127, 0, 0x18));
    // Bits that fill up the byte are no buttons.
    assert_eq!(mouse.report(&[0xF8, 0, 0, 0]), None);
    for length in 0..4 {
        assert_eq!(mouse.report(&[0; 4][..length]), None);
    }
    assert_eq!(mouse.report(&[0, 0, 0, 0, 9, 9, 9, 9]), moved(0, 0, 0, 0, 0));
    assert_eq!(mouse.release_all(), None);
    assert!(mouse.report(&[0x02, 0, 0, 0]).is_some());
    assert_eq!(mouse.release_all(), moved(0, 0, 0, 0, 0));
    assert_eq!(mouse.release_all(), None);

    let mut mouse = pointer(samples::BOOT_MOUSE);
    assert_eq!((mouse.map().buttons(), mouse.map().has_wheel()), (3, false));
    assert_eq!(mouse.report(&[0x04, 1, 2]), moved(1, 2, 0, 0, 0x04));
}

#[test]
fn a_mouse_with_sixteen_buttons_and_twelve_bits() {
    let mut mouse = pointer(samples::RECEIVER_MOUSE);
    assert_eq!((mouse.map().buttons(), mouse.map().has_wheel(), mouse.map().has_pan()), (16, true, true));
    // Its number, two bytes of buttons, X and Y in three bytes, wheel, pan. Here
    // 1000 to the left (0xC18) and 1000 down (0x3E8).
    assert_eq!(mouse.report(&[2, 0x09, 0xFF, 0x18, 0x8C, 0x3E, 0xFE, 0x01]), moved(-1000, 1000, 2, 1, 0x09));
    assert_eq!(mouse.report(&[2, 0x09, 0x00, 0, 0, 0, 0, 0]), None);
    // Keys for the volume are none of its business.
    assert_eq!(mouse.report(&[3, 0xE9, 0, 0, 0, 0, 0, 0]), None);
    assert_eq!(mouse.report(&[2, 0, 0, 0, 0, 0, 0]), None);
    assert_eq!(mouse.report(&[2, 0, 0, 0, 0, 0, 0, 0]), moved(0, 0, 0, 0, 0));
}

#[test]
fn a_mouse_that_says_it_goes_one_way_only() {
    // The mouse of a touchpad: its number, the buttons, two times 16 bits.
    let mut mouse = pointer(samples::TOUCHPAD);
    assert_eq!((mouse.map().buttons(), mouse.map().has_wheel()), (2, false));
    assert_eq!(mouse.report(&[5, 0x03, 0xFF, 0xFF, 0x0C, 0x00]), moved(-1, 12, 0, 0, 0x03));
}

#[test]
fn tablets() {
    let mut tablet = pointer(samples::QEMU_TABLET);
    assert_eq!((tablet.map().buttons(), tablet.map().has_wheel()), (3, true));
    // From 0 to 0x7FFF: the lower right corner with the left button.
    assert_eq!(tablet.report(&[0x01, 0xFF, 0x7F, 0xFF, 0x7F, 0]), placed(65535, 65535, 0, 0x01));
    assert_eq!(tablet.report(&[0x01, 0xFF, 0x7F, 0xFF, 0x7F, 0]), None);
    assert_eq!(tablet.report(&[0x00, 0x00, 0x40, 0x00, 0x00, 0]), placed(32768, 0, 0, 0));
    // The wheel only: the place stays the same.
    assert_eq!(tablet.report(&[0x00, 0x00, 0x40, 0x00, 0x00, 1]), placed(32768, 0, -1, 0));
    assert!(tablet.report(&[0x02, 0x00, 0x40, 0x00, 0x00, 0]).is_some());
    assert_eq!(tablet.release_all(), placed(32768, 0, 0, 0));
    assert_eq!(tablet.report(&[0; 5]), None);
}

#[test]
fn a_mouse_that_is_a_tablet_too() {
    // Two reports of one device, as a server has them that is worked at from far
    // away: a movement with two buttons, and a place with three and a wheel.
    let descriptor = [
        0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x01, 0x05, 0x09, 0x19, 0x01, 0x29, 0x02, 0x25, 0x01, 0x75, 0x01, 0x95, 0x02, 0x81, 0x02,
        0x95, 0x06, 0x81, 0x01, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x02, 0x81, 0x06, 0x85, 0x02,
        0x05, 0x09, 0x19, 0x01, 0x29, 0x03, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x03, 0x81, 0x02, 0x95, 0x05, 0x81, 0x01, 0x05, 0x01,
        0x09, 0x30, 0x09, 0x31, 0x26, 0xFF, 0x7F, 0x75, 0x10, 0x95, 0x02, 0x81, 0x02, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95,
        0x01, 0x81, 0x06, 0xC0,
    ];
    assert_eq!(names(&roles_of(&descriptor)), ["tablet"]);
    let mut device = pointer(&descriptor);
    assert_eq!((device.map().buttons(), device.map().has_wheel(), device.map().has_pan()), (3, true, false));
    assert_eq!(device.report(&[1, 0x01, 5, 0xFD]), moved(5, -3, 0, 0, 0x01));
    // The button that one report holds down is not let go by the other.
    assert_eq!(device.report(&[2, 0x00, 0xFF, 0x7F, 0, 0, 0]), placed(65535, 0, 0, 0x01));
    assert_eq!(device.report(&[2, 0x04, 0xFF, 0x7F, 0, 0, 0xFF]), placed(65535, 0, 1, 0x05));
    assert_eq!(device.report(&[1, 0x00, 0, 0]), moved(0, 0, 0, 0, 0x04));
    assert_eq!(device.report(&[1, 0x00, 0, 0]), None);
    assert_eq!(device.report(&[2, 0x00, 0, 0, 0, 0]), None);
    assert_eq!(device.release_all(), placed(65535, 0, 0, 0));
}

#[test]
fn a_tablet_with_nothing_but_a_tip() {
    let descriptor = [
        0x05, 0x0D, 0x09, 0x01, 0xA1, 0x01, 0x09, 0x20, 0xA1, 0x00, 0x09, 0x42, 0x25, 0x01, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02, 0x05, 0x01,
        0x09, 0x30, 0x09, 0x31, 0x25, 0x64, 0x95, 0x02, 0x81, 0x02, 0xC0, 0xC0,
    ];
    assert_eq!(names(&roles_of(&descriptor)), ["tablet"]);
    let mut tablet = pointer(&descriptor);
    assert_eq!((tablet.map().buttons(), tablet.map().has_wheel()), (1, false));
    assert_eq!(tablet.report(&[1, 100, 0]), placed(65535, 0, 0, 0x01));
    assert_eq!(tablet.report(&[0, 100, 0]), placed(65535, 0, 0, 0));
}

#[test]
fn the_pen_tablet_of_qemu_does_not_send_what_it_says() {
    // It announces a number in front and sends none, so nothing is read from its
    // four bytes, whatever they are. That is why it has to be left alone.
    let mut mouse = pointer(samples::QEMU_PEN_TABLET);
    for buttons in 0..8 {
        assert_eq!(mouse.report(&[buttons, 5, 5, 1]), None);
    }
    assert_eq!(mouse.report(&[1, 0x01, 5, 5, 1]), moved(5, 5, -1, 0, 0x01));
}

#[test]
fn a_pen() {
    let mut pen = pointer(samples::PEN);
    assert_eq!((pen.map().buttons(), pen.map().has_wheel()), (3, false));
    // Its number; tip, two buttons, near; X, Y; how hard it is pressed. It
    // hovers in the middle.
    let report = |bits: u8, x: u16, y: u16| {
        let ([x0, x1], [y0, y1]) = (x.to_le_bytes(), y.to_le_bytes());
        [7, bits, x0, x1, y0, y1, 0, 0]
    };
    assert_eq!(pen.report(&report(0b1000, 10504, 7400)), placed(32767, 32767, 0, 0));
    assert_eq!(pen.report(&report(0b1001, 21008, 14800)), placed(65535, 65535, 0, 0x01));
    assert_eq!(pen.report(&report(0b1110, 21008, 14800)), placed(65535, 65535, 0, 0x06));
    // Taken away: where it says to be means nothing, and nothing is held.
    assert_eq!(pen.report(&report(0b0111, 0, 0)), placed(65535, 65535, 0, 0));
    assert_eq!(pen.report(&report(0b0000, 0, 0)), None);
    // Near, but outside of the surface: such a place does not count, because the
    // pen says so of itself ("null state").
    assert_eq!(pen.report(&report(0b1000, 21009, 14801)), None);
    assert_eq!(pen.report(&report(0b1000, 0, 0)), placed(0, 0, 0, 0));
}

#[test]
fn keys_for_the_volume_and_the_like() {
    use Control::*;
    let mut keys = controls(samples::RECEIVER_MOUSE);
    // Its number, and room for two keys of 16 bits.
    assert_eq!(pressed(&mut keys, &[3, 0xE9, 0, 0, 0]), [VolumeUp]);
    assert_eq!(pressed(&mut keys, &[3, 0xE9, 0, 0, 0]), []);
    assert_eq!(pressed(&mut keys, &[3, 0xE9, 0, 0xCD, 0]), [PlayPause]);
    assert_eq!(pressed(&mut keys, &[3, 0, 0, 0, 0]), []);
    assert_eq!(pressed(&mut keys, &[3, 0xEA, 0, 0, 0]), [VolumeDown]);
    // A key nobody here knows (the calculator).
    assert_eq!(pressed(&mut keys, &[3, 0x92, 0x01, 0, 0]), []);
    // The keys for the whole computer: a list of three in two bits. Zero, which
    // is outside of the range, is none.
    assert_eq!(pressed(&mut keys, &[4, 0]), []);
    assert_eq!(pressed(&mut keys, &[4, 1]), [Sleep]);
    assert_eq!(pressed(&mut keys, &[4, 2]), [Power]);
    assert_eq!(pressed(&mut keys, &[4, 3]), []);
    // Movements of the mouse, and a report that is cut off.
    assert_eq!(pressed(&mut keys, &[2, 0xE9, 0, 0, 0, 0, 0, 0]), []);
    assert_eq!(pressed(&mut keys, &[3, 0xE9, 0, 0]), []);

    let mut keys = controls(samples::SEVERAL_IN_ONE);
    let all = [
        (0x30, Power),
        (0x32, Sleep),
        (0x6F, BrightnessUp),
        (0x70, BrightnessDown),
        (0xB5, Next),
        (0xB6, Previous),
        (0xB7, Stop),
        (0xCD, PlayPause),
        (0xE2, Mute),
        (0xE9, VolumeUp),
        (0xEA, VolumeDown),
    ];
    for (usage, control) in all {
        assert_eq!(pressed(&mut keys, &[3, usage, 0]), [control]);
        assert_eq!(pressed(&mut keys, &[3, 0, 0]), []);
    }
}

#[test]
fn keys_for_the_volume_with_a_bit_for_each() {
    // As headsets and many keyboards have them.
    let descriptor = [
        0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x15, 0x00, 0x25, 0x01, 0x09, 0xE9, 0x09, 0xEA, 0x09, 0xE2, 0x75, 0x01, 0x95, 0x03, 0x81, 0x02,
        0x95, 0x05, 0x81, 0x01, 0xC0,
    ];
    let mut keys = controls(&descriptor);
    assert_eq!((pressed(&mut keys, &[0b001]), keys.held()), (vec![Control::VolumeUp], Some(Control::VolumeUp)));
    assert_eq!((pressed(&mut keys, &[0b100]), keys.held()), (vec![Control::Mute], None));
    assert_eq!(pressed(&mut keys, &[0b001]), [Control::VolumeUp]);
    assert_eq!(pressed(&mut keys, &[0b111]), [Control::Mute, Control::VolumeDown]);
    assert_eq!(pressed(&mut keys, &[0b1111_1000]), []);
    assert_eq!(pressed(&mut keys, &[]), []);

    // A list of numbers of one byte. The maker calls it relative, as if a key was
    // a movement; 0xE9 is 233 all the same and not minus 23.
    let descriptor = [
        0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x19, 0x00, 0x2A, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x01, 0x81, 0x04, 0xC0,
    ];
    let mut keys = controls(&descriptor);
    assert_eq!(pressed(&mut keys, &[0xE9]), [Control::VolumeUp]);
}

#[test]
fn keys_for_the_volume_among_the_letters() {
    use Control::*;

    let known: Vec<(u8, Control)> = (0..=255).filter_map(|usage| Some((usage, Control::of_key(usage)?))).collect();
    let expected = [(0x7F, Mute), (0x80, VolumeUp), (0x81, VolumeDown), (0xE8, PlayPause), (0xE9, Stop), (0xEA, Previous), (0xEB, Next)];
    assert_eq!(known, expected);
    // Whoever holds down what switches something would switch it back.
    assert_eq!([Mute, VolumeUp, VolumeDown, PlayPause, Next].map(Control::repeats), [false, true, true, false, false]);
}

#[test]
fn a_touch_screen() {
    let map = contacts(samples::TOUCH_SCREEN);
    assert_eq!((map.report, map.contacts.len()), (1, 2));
    // 12.05 by 9.06 inches.
    assert_eq!(map.size(), Some((30607, 23012)));
    // A width alone is no size: here the unit is gone for Y.
    let mut without_height = samples::TOUCH_SCREEN.to_vec();
    let y = without_height.windows(2).position(|items| items == [0x09, 0x31]).unwrap();
    without_height.splice(y..y, [0x65, 0x00]);
    assert_eq!(contacts(&without_height).size(), None);
    assert_eq!(map.settings.most_contacts.map(|place| place.report), Some(2));
    assert_eq!(map.settings.certificate, Some(0x44));
    assert!(map.count.is_some() && map.scan_time.is_some() && map.contacts[0].width.is_some());
    assert_eq!(map.buttons, [None; 3]);

    /// A finger: whether it touches, its number, and its place, which is there
    /// twice.
    fn finger((tip, id, x, y): (u8, u8, u16, u16)) -> Vec<u8> {
        let mut bytes = vec![tip, id];
        // The size of the finger and its angle follow.
        [x, x, y, y, 40, 40, 0].iter().for_each(|number| bytes.extend(number.to_le_bytes()));
        bytes
    }
    let report = |first, second, count: u8| [vec![1], finger(first), finger(second), vec![0, 0], vec![count]].concat();
    let none = (0, 0, 0, 0);
    let mut reader = TouchReader::new(map);
    assert_eq!(reader.report(&report((1, 0, 4095, 0), none, 1)), placed(65535, 0, 0, 1));
    assert_eq!(reader.report(&report((1, 0, 4095, 0), none, 1)), None);
    // A second finger does nothing, wherever it is in the report.
    assert_eq!(reader.report(&report((1, 1, 10, 10), (1, 0, 0, 4095), 2)), placed(0, 65535, 0, 1));
    // The first one is lifted, the second one moves on: that is no new touch.
    assert_eq!(reader.report(&report((0, 0, 0, 4095), (1, 1, 20, 20), 2)), placed(0, 65535, 0, 0));
    assert_eq!(reader.report(&report((1, 1, 30, 30), none, 1)), None);
    assert_eq!(reader.report(&report((0, 1, 30, 30), none, 1)), None);
    // Now one is.
    assert_eq!(reader.report(&report((1, 2, 0, 0), none, 1)), placed(0, 0, 0, 1));
    // It goes without a word: there is no finger any more.
    assert_eq!(reader.report(&report(none, none, 0)), placed(0, 0, 0, 0));
    assert_eq!(reader.report(&report((1, 2, 0, 0), none, 1)[..35]), None);
    assert_eq!(reader.release_all(), None);
    assert!(reader.report(&report((1, 2, 0, 0), none, 1)).is_some());
    assert_eq!(reader.release_all(), placed(0, 0, 0, 0));
}

#[test]
fn more_fingers_than_a_report_has_room_for() {
    let map = contacts(samples::TOUCHPAD);
    // Confidence, tip and the number of the finger in one byte.
    let finger = |tip: u8, id: u8, x: u8| vec![1 | tip << 1 | id << 2, x, 0, 0, 0];
    let report = |fingers: [Vec<u8>; 3], count: u8| [vec![1], fingers.concat(), vec![0, 0], vec![count, 0]].concat();
    let none = || vec![0; 5];
    let mut reader = TouchReader::new(map);
    // Four fingers in two reports, and the first of them has the number zero, as
    // the places that are not used.
    assert_eq!(reader.report(&report([finger(1, 0, 0), finger(1, 1, 0), finger(1, 2, 0)], 4)), placed(0, 0, 0, 1));
    assert_eq!(reader.report(&report([finger(1, 3, 0), none(), none()], 0)), None);
    // It moves, and comes in the second report this time.
    assert_eq!(reader.report(&report([finger(1, 3, 0), finger(1, 1, 0), finger(1, 2, 0)], 4)), None);
    assert_eq!(reader.report(&report([finger(1, 0, 255), none(), none()], 0)), placed(4080, 0, 0, 1));
    // It is lifted in the second report.
    assert_eq!(reader.report(&report([finger(1, 3, 0), finger(1, 1, 0), finger(1, 2, 0)], 4)), None);
    assert_eq!(reader.report(&report([finger(0, 0, 255), none(), none()], 0)), placed(4080, 0, 0, 0));
    // The second report of the next four never comes. The next time begins anew.
    assert_eq!(reader.report(&report([finger(0, 1, 0), finger(0, 2, 0), finger(0, 3, 0)], 4)), None);
    assert_eq!(reader.report(&report([finger(0, 1, 0), none(), none()], 1)), None);
    assert_eq!(reader.report(&report([finger(1, 1, 0), none(), none()], 1)), placed(0, 0, 0, 1));
}

#[test]
fn a_hand_on_the_screen_is_no_finger() {
    let map = contacts(samples::TOUCHPAD);
    // Whether it is a finger, whether it touches, and its number.
    let contact = |is_finger: u8, tip: u8, id: u8, x: u8| vec![is_finger | tip << 1 | id << 2, x, 0, 0, 0];
    let report = |first: Vec<u8>, second: Vec<u8>, count: u8| [vec![1], first, second, vec![0; 5], vec![0, 0], vec![count, 0]].concat();
    let none = || vec![0; 5];
    let mut reader = TouchReader::new(map);
    // The hand comes first and stays; the finger beside it is followed.
    assert_eq!(reader.report(&report(contact(0, 1, 0, 255), none(), 1)), None);
    assert_eq!(reader.report(&report(contact(0, 1, 0, 255), contact(1, 1, 1, 0), 2)), placed(0, 0, 0, 1));
    assert_eq!(reader.report(&report(contact(0, 1, 0, 255), contact(1, 0, 1, 0), 2)), placed(0, 0, 0, 0));
    assert_eq!(reader.report(&report(contact(0, 1, 0, 255), contact(1, 1, 2, 0), 2)), placed(0, 0, 0, 1));
    // What was taken for a finger turns out to be the hand: it lets go, where it
    // was the last time.
    assert_eq!(reader.report(&report(contact(0, 1, 0, 255), contact(0, 1, 2, 255), 2)), placed(0, 0, 0, 0));
    assert_eq!(reader.report(&report(contact(0, 0, 0, 255), contact(0, 0, 2, 255), 2)), None);
}

#[test]
fn fingers_that_come_and_go_as_they_like() {
    // Up to four fingers, in reports with room for three. What the reader says is
    // held against what is known here about all of them at once.
    let map = contacts(samples::TOUCHPAD);
    let mut reader = TouchReader::new(map);
    let mut dice = Dice(9);
    let mut hand: [Option<u8>; 4] = [None; 4];
    let (mut followed, mut is_gone, mut at): (Option<usize>, _, _) = (None, false, 0);
    let (mut buttons, mut x) = (0, 0);
    let mut touches = 0;
    for _ in 0..50_000 {
        let before = hand;
        for finger in &mut hand {
            match dice.below(5) {
                0 | 1 => *finger = None,
                2 => *finger = Some(dice.next() as u8),
                _ => {}
            }
        }
        // The places are given out as the device likes. A finger that was lifted is
        // named once more, or not at all.
        let mut order = [0, 1, 2, 3];
        (1..4).for_each(|index| order.swap(index, dice.below(index + 1)));
        let says_goodbye = dice.below(2) == 0;
        let named: Vec<usize> = order.into_iter().filter(|&id| hand[id].is_some() || (says_goodbye && before[id].is_some())).collect();

        // The first finger that touches while none did is followed until it goes. The
        // others begin nothing before all of them are gone.
        match followed {
            Some(id) if hand[id].is_none() => (followed, is_gone) = (None, true),
            None if !is_gone => {
                followed = named.iter().copied().find(|&id| hand[id].is_some());
                touches += u32::from(followed.is_some());
            }
            _ => {}
        }
        is_gone &= hand.iter().any(Option::is_some);
        if let Some(id) = followed {
            at = hand[id].unwrap();
        }

        let mut count = named.len() as u8;
        let mut changes = 0;
        for fingers in named.chunks(3).chain(named.is_empty().then_some(&[][..])) {
            let mut report = vec![1];
            for &id in fingers {
                let number = (id as u8) << 2;
                report.extend(hand[id].map_or([1 | number, 0, 0, 0, 0], |x| [3 | number, x, 0, 0, 0]));
            }
            // What stands in the places that are not used is of no interest.
            report.resize_with(18, || dice.next() as u8);
            report.extend([count, 0]);
            count = 0;
            if let Some(change) = reader.report(&report) {
                let Motion::Absolute { x: place, .. } = change.motion else { panic!("a finger is at a place") };
                changes += u32::from(change.buttons != buttons);
                (buttons, x) = (change.buttons, place);
            }
        }
        assert_eq!((buttons, x), (u8::from(followed.is_some()), (u32::from(at) * 65535 / 4095) as u16));
        assert!(changes <= 1);
    }
    assert!(touches > 5000, "{touches}");
}

#[test]
fn a_finger_that_is_not_in_one_report_is_none() {
    // A screen with fingers, each a list of: number of a report, page, usage.
    let screen = |fingers: &[&[[u8; 3]]]| {
        let mut bytes = vec![0x05, 0x0D, 0x09, 0x04, 0xA1, 0x01, 0x25, 0x64, 0x75, 0x08, 0x95, 0x01];
        for finger in fingers {
            bytes.extend([0x05, 0x0D, 0x09, 0x22, 0xA1, 0x02]);
            for &[number, page, usage] in *finger {
                bytes.extend([0x85, number, 0x05, page, 0x09, usage, 0x81, 0x02]);
            }
            bytes.push(0xC0);
        }
        // How many fingers there are, in the first report.
        bytes.extend([0x85, 0x01, 0x05, 0x0D, 0x09, 0x54, 0x81, 0x02, 0xC0]);
        bytes
    };
    let torn = [[1, 0x0D, 0x42], [2, 0x01, 0x30], [2, 0x01, 0x31]];
    let whole = [[3, 0x0D, 0x42], [3, 0x01, 0x30], [3, 0x01, 0x31]];
    assert_eq!(roles_of(&screen(&[&torn])), []);
    let map = contacts(&screen(&[&torn, &whole]));
    assert_eq!((map.report, map.contacts.len(), map.count), (3, 1, None));
}

#[test]
fn a_touch_screen_that_does_not_count() {
    // One finger, no number, no count: tip and place, as the first ones had it.
    let descriptor = [
        0x05, 0x0D, 0x09, 0x04, 0xA1, 0x01, 0x09, 0x22, 0xA1, 0x00, 0x09, 0x42, 0x15, 0x00, 0x25, 0x01, 0x75, 0x08, 0x95, 0x01, 0x81, 0x02,
        0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x25, 0x64, 0x95, 0x02, 0x81, 0x02, 0xC0, 0xC0,
    ];
    let map = contacts(&descriptor);
    assert_eq!((map.size(), map.count, map.contacts[0].id), (None, None, None));
    let mut reader = TouchReader::new(map);
    assert_eq!(reader.report(&[0, 0, 0]), None);
    assert_eq!(reader.report(&[1, 100, 50]), placed(65535, 32767, 0, 1));
    assert_eq!(reader.report(&[0, 0, 0]), placed(65535, 32767, 0, 0));
    // And once more.
    assert_eq!(reader.report(&[1, 0, 100]), placed(0, 65535, 0, 1));
    assert_eq!(reader.report(&[0, 0, 0]), placed(0, 65535, 0, 0));

    // Two fingers, and still no number and no count: a finger is known by its
    // place in the report.
    let finger = [
        0x05, 0x0D, 0x09, 0x22, 0xA1, 0x02, 0x09, 0x42, 0x81, 0x02, 0x05, 0x01, 0x09, 0x30, 0x81, 0x02, 0x09, 0x31, 0x81, 0x02, 0xC0,
    ];
    let screen = [0x05, 0x0D, 0x09, 0x04, 0xA1, 0x01, 0x25, 0x64, 0x75, 0x08, 0x95, 0x01];
    let mut reader = TouchReader::new(contacts(&[&screen[..], &finger, &finger, &[0xC0]].concat()));
    assert_eq!(reader.report(&[1, 100, 0, 0, 0, 0]), placed(65535, 0, 0, 1));
    assert_eq!(reader.report(&[1, 100, 0, 1, 50, 50]), None);
    // The first one is lifted: the second one does not go on with its touch.
    assert_eq!(reader.report(&[0, 100, 0, 1, 50, 50]), placed(65535, 0, 0, 0));
    assert_eq!(reader.report(&[0, 0, 0, 1, 60, 60]), None);
    assert_eq!(reader.report(&[0, 0, 0, 0, 0, 0]), None);
    assert_eq!(reader.report(&[0, 0, 0, 1, 0, 100]), placed(0, 65535, 0, 1));
}

#[test]
fn a_touchpad() {
    let descriptor = parse(samples::TOUCHPAD).unwrap();
    let map = contacts(samples::TOUCHPAD);
    assert_eq!((map.report, map.contacts.len()), (1, 3));
    // 4.00 by 2.75 inches.
    assert_eq!(map.size(), Some((10160, 6985)));
    let report = [1, 0b0000_0111, 0xD0, 0x07, 0x10, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x34, 0x12, 1, 0b001];
    assert!(map.is_report(&report));
    assert!(!map.is_report(&report[..19]));
    let read = |place: Option<Place>| place.unwrap().read(&report);
    let first = map.contacts[0];
    assert_eq!((read(Some(first.tip)), read(first.confidence), read(first.id)), (Some(1), Some(1), Some(1)));
    assert_eq!((first.x.read(&report), first.y.read(&report)), (Some(2000), Some(272)));
    assert_eq!((read(map.scan_time), read(map.count)), (Some(0x1234), Some(1)));
    assert_eq!(map.buttons.map(read), [Some(1), Some(0), Some(0)]);

    // What a driver has to read and to set.
    let settings = map.settings;
    let feature = |number| descriptor.report(FieldKind::Feature, number).unwrap().bytes();
    let kind = [2, 0x15];
    assert_eq!((read_in(settings.most_contacts, &kind), read_in(settings.kind, &kind)), (5, 1));
    assert_eq!(settings.certificate, Some(8));
    assert_eq!((feature(2), feature(8), feature(3), feature(4)), (2, 257, 2, 2));
    let mut mode = [3, 0];
    assert!(settings.input_mode.unwrap().write(&mut mode, 3));
    assert_eq!(mode, [3, 3]);
    let mut switches = [4, 0];
    assert!(settings.surface_switch.unwrap().write(&mut switches, 1));
    assert!(settings.button_switch.unwrap().write(&mut switches, 1));
    assert_eq!(switches, [4, 0b11]);
}

fn read_in(place: Option<Place>, report: &[u8]) -> i64 {
    place.unwrap().read(report).unwrap()
}

#[test]
fn what_is_no_use_to_anybody_has_no_role() {
    // Only a gamepad: it has a place, too, but is no tablet.
    let start = samples::SEVERAL_IN_ONE.windows(4).position(|items| items == [0x05, 0x01, 0x09, 0x05]).unwrap();
    assert_eq!(roles_of(&samples::SEVERAL_IN_ONE[start..]), []);
    // What only its maker understands, even if it has keys and a place.
    let mut keyboard = samples::BOOT_KEYBOARD.to_vec();
    keyboard.splice(0..2, [0x06, 0x00, 0xFF]);
    assert_eq!(roles_of(&keyboard), []);
    // A list with nothing in it but the errors of a keyboard, and no modifiers.
    let mut keyboard = samples::BOOT_KEYBOARD.to_vec();
    (keyboard[9], keyboard[11], keyboard[59]) = (0x00, 0x00, 0x03);
    assert_eq!(roles_of(&keyboard), []);
    // Buttons that do not move are no mouse.
    let mut mouse = samples::BOOT_MOUSE.to_vec();
    mouse.truncate(32);
    mouse.extend([0xC0, 0xC0]);
    assert_eq!(roles_of(&mouse), []);
    // Fields in no application, and none at all.
    let mut mouse = samples::BOOT_MOUSE.to_vec();
    mouse[5] = 0x00;
    assert_eq!(roles_of(&mouse), []);
    assert_eq!(roles_of(&[]), []);
}

/// Numbers that look random and are the same in every run (xorshift64*).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }

    /// Below `end`, which is not zero.
    fn below(&mut self, end: usize) -> usize {
        self.next() as usize % end
    }
}

const ALL: [&[u8]; 13] = [
    samples::QEMU_KEYBOARD,
    samples::QEMU_MOUSE,
    samples::QEMU_TABLET,
    samples::QEMU_PEN_TABLET,
    samples::BOOT_KEYBOARD,
    samples::BOOT_MOUSE,
    samples::RECEIVER_MOUSE,
    samples::MANY_KEYS_KEYBOARD,
    samples::SEVERAL_IN_ONE,
    samples::PEN,
    samples::TOUCH_SCREEN,
    samples::TOUCHPAD,
    samples::SENSOR,
];

/// Every reader for the roles of a device, and what must be right whatever is
/// reported.
struct Readers {
    keys: Vec<(KeyReader, [bool; 256])>,
    pointers: Vec<(PointerReader, u8)>,
    touches: Vec<(TouchReader, u8)>,
    controls: Vec<ControlReader>,
    /// With the buttons that are down.
    pads: Vec<(FrameReader, Touchpad, u8)>,
    now_ms: u64,
}

/// A device that hands over everything it is asked for, and has filled it with one byte. Every
/// third thing it is told it does not take.
struct Filled(u8);

impl Features for Filled {
    type Error = ();

    fn get(&mut self, number: u8, report: &mut [u8]) -> Result<usize, ()> {
        report.fill(self.0);
        if number != 0
            && let Some(first) = report.first_mut()
        {
            *first = number;
        }
        self.0 = self.0.wrapping_add(1);
        Ok(report.len())
    }

    fn set(&mut self, _: u8, report: &[u8]) -> Result<(), ()> {
        assert!(report.len() <= MAX_REPORT_BYTES);
        self.0 = self.0.wrapping_mul(3);
        if self.0.is_multiple_of(3) { Err(()) } else { Ok(()) }
    }
}

/// Keeps the buttons that a touchpad has pressed: each goes down once, and up once.
fn hear(held: &mut u8, action: Action) {
    match action {
        Action::Press(button) => {
            assert!(button.is_power_of_two() && button <= button::MIDDLE && *held & button == 0);
            *held |= button;
        }
        Action::Release(button) => {
            assert!(*held & button != 0);
            *held &= !button;
        }
        Action::Move { .. } | Action::Wheel(_) | Action::Pan(_) => {}
    }
}

impl Readers {
    fn new(descriptor: &Descriptor) -> Self {
        let mut readers = Self {
            keys: Vec::new(),
            pointers: Vec::new(),
            touches: Vec::new(),
            controls: Vec::new(),
            pads: Vec::new(),
            now_ms: 0,
        };
        for role in roles(descriptor) {
            match role {
                Role::Keyboard(map) => {
                    let _ = (map.most_keys(), map.light_report(7));
                    readers.keys.push((KeyReader::new(map), [false; 256]));
                }
                Role::Mouse(map) | Role::Tablet(map) => {
                    let _ = map.buttons();
                    readers.pointers.push((PointerReader::new(map), 0));
                }
                Role::TouchScreen(map) | Role::Touchpad(map) => {
                    let facts = set_up(descriptor, &map, &mut Filled(descriptor.fields.len() as u8));
                    let facts = facts.unwrap_or(PadFacts { most_fingers: None, kind: PadKind::Whole });
                    assert!(facts.abilities(&map).len() < 80);
                    let reader = FrameReader::new(map.clone(), facts.most_fingers);
                    let preferences = Preferences { speed: 5, tap: true, natural: true, ignore_while_typing: false };
                    let pad = Touchpad::new(reader.size(), facts.kind, preferences);
                    readers.pads.push((reader, pad, 0));
                    readers.touches.push((TouchReader::new(map), 0));
                }
                Role::Controls(map) => readers.controls.push(ControlReader::new(map)),
            }
        }
        readers
    }

    fn report(&mut self, bytes: &[u8]) {
        for (reader, down) in &mut self.keys {
            reader.report(bytes, &mut |change| {
                // Only keys that are up go down, and the other way round.
                assert_ne!(down[usize::from(change.usage)], change.pressed);
                down[usize::from(change.usage)] = change.pressed;
            });
        }
        for (reader, buttons) in &mut self.pointers {
            if let Some(change) = reader.report(bytes) {
                *buttons = change.buttons;
            }
        }
        for (reader, buttons) in &mut self.touches {
            if let Some(change) = reader.report(bytes) {
                assert!(change.buttons <= 1);
                *buttons = change.buttons;
            }
        }
        for reader in &mut self.controls {
            reader.report(bytes, &mut |_| {});
        }
        self.now_ms += 1 + self.now_ms % 97;
        for (reader, pad, held) in &mut self.pads {
            pad.tick(self.now_ms, &mut |action| hear(held, action));
            reader.report(bytes, &mut |frame| pad.frame(frame, self.now_ms, None, &mut |action| hear(held, action)));
        }
    }

    fn release_all(&mut self) {
        for (reader, down) in &mut self.keys {
            reader.release_all(&mut |change| {
                assert!(!change.pressed && down[usize::from(change.usage)]);
                down[usize::from(change.usage)] = false;
            });
            assert_eq!(*down, [false; 256]);
        }
        for (reader, buttons) in &mut self.pointers {
            assert_eq!(reader.release_all().is_some(), *buttons != 0);
        }
        for (reader, buttons) in &mut self.touches {
            assert_eq!(reader.release_all().is_some(), *buttons != 0);
        }
        for (_, pad, held) in &mut self.pads {
            pad.release_all(&mut |action| hear(held, action));
            assert_eq!(*held, 0);
        }
    }
}

/// Reads a descriptor and, if it can be read, reports of 1 to 64 bytes for
/// everything that is made out of it. Says whether it could be read.
fn try_out(bytes: &[u8], reports: usize, dice: &mut Dice) -> bool {
    let descriptor = match parse(bytes) {
        Ok(descriptor) => descriptor,
        Err(error) => {
            assert!(error.at <= bytes.len());
            return false;
        }
    };
    assert!(descriptor.longest(FieldKind::Input) <= MAX_REPORT_BYTES);
    for field in &descriptor.fields {
        let end = field.bit + u32::from(field.size) * u32::from(field.count);
        assert!((1..=32).contains(&field.size) && field.count > 0 && field.logical.0 <= field.logical.1);
        assert!(end.div_ceil(8) as usize <= descriptor.report(field.kind, field.report).unwrap().bytes());
    }
    let mut readers = Readers::new(&descriptor);
    for _ in 0..reports {
        let mut report = [0; 64];
        match dice.below(4) {
            // Behind the byte for the number, too.
            0 => report[dice.below(2)..].as_chunks_mut().0.iter_mut().for_each(|number| *number = EDGES[dice.below(EDGES.len())].to_le_bytes()),
            _ => report.iter_mut().for_each(|byte| *byte = dice.next() as u8),
        }
        // Mostly one that the device has said it sends.
        if dice.below(8) != 0 && !descriptor.reports.is_empty() {
            report[0] = descriptor.reports[dice.below(descriptor.reports.len())].number;
        }
        readers.report(&report[..1 + dice.below(64)]);
    }
    readers.release_all();
    true
}

#[test]
fn every_length_and_every_content_of_a_report() {
    let mut dice = Dice(1);
    for bytes in ALL {
        let descriptor = parse(bytes).unwrap();
        let mut readers = Readers::new(&descriptor);
        for length in 0..=64 {
            for number in descriptor.reports.iter().map(|report| report.number).chain([0, 0xFF]) {
                for fill in [0x00, 0xFF, dice.next() as u8] {
                    let mut report = vec![fill; length];
                    if let Some(first) = report.first_mut() {
                        *first = number;
                    }
                    readers.report(&report);
                }
            }
        }
        readers.release_all();
    }
}

#[test]
fn a_descriptor_that_is_cut_off() {
    let mut dice = Dice(2);
    for bytes in ALL {
        let whole = (0..bytes.len()).filter(|&length| try_out(&bytes[..length], 20, &mut dice)).count();
        // Without its last byte there is always a collection that has not ended.
        assert!(whole < bytes.len() / 2);
        assert!(try_out(bytes, 20, &mut dice));
    }
}

/// The numbers at which something begins or ends.
const EDGES: [u32; 8] = [0, 1, 0x7F, 0xFF, 0x7FFF, 0x7FFF_FFFF, 0x8000_0000, u32::MAX];

/// Changes a few bytes of a descriptor: another value, one more, one less, a
/// whole item with a number at an edge, or a piece of another descriptor.
fn damage(bytes: &mut Vec<u8>, dice: &mut Dice) {
    for _ in 0..1 + dice.below(6) {
        let at = dice.below(bytes.len().max(1)).min(bytes.len());
        match dice.below(10) {
            0..=2 if !bytes.is_empty() => bytes[at] = dice.next() as u8,
            // One bit: a neighbour, or another length of the item.
            3 | 4 if !bytes.is_empty() => bytes[at] ^= 1 << dice.below(8),
            5 => bytes.insert(at, dice.next() as u8),
            6 if !bytes.is_empty() => {
                bytes.remove(at);
            }
            7 | 8 => {
                // Three in the lowest two bits: four bytes follow.
                let value = EDGES[dice.below(EDGES.len())].to_le_bytes();
                bytes.splice(at..at, [dice.next() as u8 | 3].into_iter().chain(value));
            }
            _ => {
                let other = ALL[dice.below(ALL.len())];
                let from = dice.below(other.len());
                let length = dice.below((other.len() - from).min(40));
                bytes.splice(at..at, other[from..from + length].iter().copied());
            }
        }
    }
}

fn damaged_descriptors(tries: usize, seed: u64) {
    let mut dice = Dice(seed);
    let mut readable = 0;
    for _ in 0..tries {
        let mut bytes = ALL[dice.below(ALL.len())].to_vec();
        damage(&mut bytes, &mut dice);
        readable += usize::from(try_out(&bytes, 8, &mut dice));
    }
    // If nearly all of them could be read, or none, little would be tried.
    assert!((tries / 10..tries * 9 / 10).contains(&readable), "{readable} of {tries}");
}

#[test]
fn damaged_descriptors_end_in_an_error_or_a_result() {
    damaged_descriptors(100_000, 3);
}

/// An item with a number of four bytes: one at an edge, or one below `end`.
fn item(prefix: u8, end: usize, dice: &mut Dice) -> [u8; 5] {
    let value = if dice.below(2) == 0 { EDGES[dice.below(EDGES.len())] } else { dice.below(end) as u32 };
    let [a, b, c, d] = value.to_le_bytes();
    [prefix | 3, a, b, c, d]
}

/// A descriptor without a mistake in its structure, for a device that makes no
/// sense. Damage alone hardly ever leads to one: a changed byte mostly leaves
/// everything as it was or ends in an error.
fn made_up(dice: &mut Dice) -> Vec<u8> {
    /// Page and number of what a device can be, and of what can be in it.
    const DEVICES: [[u8; 2]; 7] = [[0x01, 0x02], [0x01, 0x06], [0x0C, 0x01], [0x0D, 0x01], [0x0D, 0x02], [0x0D, 0x04], [0x0D, 0x05]];
    const PAGES: [u8; 5] = [0x01, 0x07, 0x09, 0x0C, 0x0D];
    const CONTROLS: [[u8; 2]; 14] = [
        [0x01, 0x30],
        [0x01, 0x31],
        [0x01, 0x38],
        [0x08, 0x01],
        [0x08, 0x02],
        [0x09, 0x01],
        [0x0C, 0xE9],
        [0x0D, 0x32],
        [0x0D, 0x42],
        [0x0D, 0x44],
        [0x0D, 0x48],
        [0x0D, 0x51],
        [0x0D, 0x52],
        [0x0D, 0x54],
    ];
    let mut bytes = Vec::new();
    for _ in 0..1 + dice.below(3) {
        let [page, usage] = DEVICES[dice.below(DEVICES.len())];
        bytes.extend([0x05, page, 0x09, usage, 0xA1, 0x01]);
        if dice.below(2) == 0 {
            bytes.extend([0x85, 1 + dice.below(3) as u8]);
        }
        let groups = dice.below(3);
        for group in 0..=groups {
            // A finger, or no group for the last fields.
            if group < groups {
                bytes.extend([0x05, 0x0D, 0x09, 0x22, 0xA1, 0x02]);
            }
            for _ in 0..1 + dice.below(5) {
                for prefix in [0x14, 0x24, 0x34, 0x44, 0x54, 0x64] {
                    if dice.below(3) == 0 {
                        bytes.extend(item(prefix, 0x20, dice));
                    }
                }
                if dice.below(6) == 0 {
                    // The widest range there is.
                    bytes.extend([0x17, 0x00, 0x00, 0x00, 0x80, 0x27, 0xFF, 0xFF, 0xFF, 0x7F]);
                }
                for _ in 0..1 + dice.below(3) {
                    if dice.below(3) == 0 {
                        bytes.extend([0x05, PAGES[dice.below(PAGES.len())]]);
                        bytes.extend(item(0x18, 0x100, dice));
                        bytes.extend(item(0x28, 0x100, dice));
                    } else {
                        let [page, usage] = CONTROLS[dice.below(CONTROLS.len())];
                        bytes.extend([0x05, page, 0x09, usage]);
                    }
                }
                let size = [1, 1, 8, 12, 16, 32][dice.below(6)];
                let main = [0x81, 0x81, 0x81, 0x81, 0x91, 0xB1][dice.below(6)];
                let flags = [0x00, 0x02, 0x02, 0x06, 0x42, 0x46, 0x40][dice.below(7)];
                bytes.extend([0x75, size, 0x95, 1 + dice.below(6) as u8, main, flags]);
            }
            if group < groups {
                bytes.push(0xC0);
            }
        }
        bytes.push(0xC0);
    }
    bytes
}

fn made_up_descriptors(tries: usize, seed: u64) {
    let mut dice = Dice(seed);
    let readable = (0..tries).filter(|_| try_out(&made_up(&mut dice), 16, &mut dice)).count();
    // The others have a field whose values end before they begin.
    assert!(readable > tries / 10, "{readable} of {tries}");
}

#[test]
fn devices_that_make_no_sense() {
    made_up_descriptors(100_000, 7);
}

/// The two of above for longer; run by hand with `cargo test -p duffos-hid
/// --release -- --ignored`.
#[test]
#[ignore = "takes minutes"]
fn broken_devices_for_long() {
    damaged_descriptors(20_000_000, 4);
    made_up_descriptors(20_000_000, 8);
}

#[test]
fn random_bytes_are_no_descriptor_but_do_no_harm() {
    let mut dice = Dice(5);
    for _ in 0..20_000 {
        let length = dice.below(300);
        let bytes: Vec<u8> = (0..length).map(|_| dice.next() as u8).collect();
        try_out(&bytes, 2, &mut dice);
    }
}

#[test]
fn a_descriptor_made_to_cost_time() {
    let mut dice = Dice(6);
    // Bits for keys, each with a usage of its own that is far from its
    // neighbours: as many as fit, in one report of 1024 bytes.
    let mut bytes = vec![0x05, 0x07, 0x09, 0x06, 0xA1, 0x01, 0x15, 0x00, 0x25, 0x01];
    for index in 0..4000 {
        bytes.extend([0x09, 0x04 + (index * 7 % 200) as u8]);
    }
    bytes.extend([0x75, 0x01, 0x96, 0x00, 0x20, 0x81, 0x02, 0xC0]);
    let descriptor = parse(&bytes).unwrap();
    assert_eq!(descriptor.longest(FieldKind::Input), MAX_REPORT_BYTES);
    let mut readers = Readers::new(&descriptor);
    for _ in 0..100 {
        let report: Vec<u8> = (0..MAX_REPORT_BYTES).map(|_| dice.next() as u8).collect();
        readers.report(&report);
    }
    readers.release_all();

    // Fingers without end, each in a collection of its own.
    let finger = [
        0x05, 0x0D, 0x09, 0x22, 0xA1, 0x02, 0x09, 0x42, 0x81, 0x02, 0x05, 0x01, 0x09, 0x30, 0x81, 0x02, 0x09, 0x31, 0x81, 0x02, 0xC0,
    ];
    let mut bytes = vec![0x05, 0x0D, 0x09, 0x04, 0xA1, 0x01, 0x25, 0x01, 0x75, 0x01, 0x95, 0x01];
    (0..MAX_FIELDS / 3).for_each(|_| bytes.extend(finger));
    bytes.push(0xC0);
    let map = contacts(&bytes);
    assert_eq!(map.contacts.len(), MAX_FIELDS / 3);
    let mut reader = TouchReader::new(map);
    assert!(reader.report(&[0xFF; 64]).is_some());

    // Applications without end, and a report for each number.
    let mut bytes = Vec::new();
    for number in 1..=170 {
        bytes.extend([0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, number, 0x25, 0x01, 0x75, 0x01, 0x95, 0x01]);
        bytes.extend([0x09, 0x30, 0x81, 0x06, 0x09, 0x31, 0x81, 0x06, 0x09, 0x38, 0x81, 0x06, 0xC0]);
    }
    let mut mouse = pointer(&bytes);
    assert_eq!(mouse.report(&[170, 0b001]), moved(-1, 0, 0, 0, 0));
}
