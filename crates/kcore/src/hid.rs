//! USB keyboards and mice: the requests of the human interface device class,
//! and its boot protocol.
//!
//! A human interface device describes the layout of its reports itself, in a
//! language that takes a parser to read (`duffos-hid`). Keyboards and mice can
//! be switched to a fixed, simple layout instead, the boot protocol, which is
//! what this module reads (Device Class Definition for HID 1.11, appendix B).

use crate::keyboard::led;
use crate::mouse::{Buttons, MousePacket};
use crate::usb::Setup;
use crate::usb::configuration::{Setting, descriptors};

/// Interface subclass of devices that have a boot protocol.
pub const SUBCLASS_BOOT: u8 = 1;
/// Interface protocol of a keyboard.
pub const PROTOCOL_KEYBOARD: u8 = 1;
/// Interface protocol of a mouse.
pub const PROTOCOL_MOUSE: u8 = 2;

/// Length of a keyboard report in the boot protocol.
pub const KEYBOARD_REPORT_BYTES: usize = 8;
/// Shortest mouse report in the boot protocol; a mouse may send more.
pub const MOUSE_REPORT_BYTES: usize = 3;

const GET_REPORT: u8 = 0x01;
const SET_REPORT: u8 = 0x09;
const SET_IDLE: u8 = 0x0A;
const SET_PROTOCOL: u8 = 0x0B;

/// Kind of the descriptor that an interface of this class has behind its own.
const DESCRIPTOR_HID: u8 = 0x21;
/// Kind of the descriptor that says what the reports mean.
const DESCRIPTOR_REPORT: u8 = 0x22;

/// How long the report descriptor of an interface is, in bytes. `None` if the
/// interface does not say that it has one.
pub fn report_descriptor_bytes(interface: &Setting) -> Option<u16> {
    let its_own = descriptors(interface.bytes).find(|descriptor| descriptor.kind == DESCRIPTOR_HID)?;
    // After six bytes, each kind of descriptor there is with its length.
    let (others, _) = its_own.bytes.get(6..)?.as_chunks::<3>();
    others.iter().find_map(|other| match *other {
        [DESCRIPTOR_REPORT, low, high] => Some(u16::from_le_bytes([low, high])),
        _ => None,
    })
}

/// The request for the report descriptor of an interface.
pub const fn get_report_descriptor(interface: u8, bytes: u16) -> Setup {
    Setup::get_interface_descriptor(DESCRIPTOR_REPORT, interface, bytes)
}

/// The request that switches an interface to the boot protocol.
pub const fn set_boot_protocol(interface: u8) -> Setup {
    Setup::class_interface(false, SET_PROTOCOL, 0, interface, 0)
}

/// The request that has an interface send the reports it describes.
pub const fn set_report_protocol(interface: u8) -> Setup {
    Setup::class_interface(false, SET_PROTOCOL, 1, interface, 0)
}

/// The request that tells an interface to report only when something
/// changes, instead of repeating its report at a fixed rate.
pub const fn set_idle(interface: u8) -> Setup {
    Setup::class_interface(false, SET_IDLE, 0, interface, 0)
}

/// The request that sends a keyboard the report with the state of its LEDs:
/// the one with this number, or number 0 if its reports have none. In the boot
/// protocol it is one byte (see [`led_report`]).
pub const fn set_leds(interface: u8, report: u8, bytes: u16) -> Setup {
    // Report type 2 (output).
    Setup::class_interface(false, SET_REPORT, 0x0200 | report as u16, interface, bytes)
}

/// The request for a feature report: something that a device can say about itself or be told, and
/// does not report by itself. `report` is its number, zero if its reports have none.
pub const fn get_feature(interface: u8, report: u8, bytes: u16) -> Setup {
    // Report type 3 (feature).
    Setup::class_interface(true, GET_REPORT, 0x0300 | report as u16, interface, bytes)
}

/// The request that sends one.
pub const fn set_feature(interface: u8, report: u8, bytes: u16) -> Setup {
    Setup::class_interface(false, SET_REPORT, 0x0300 | report as u16, interface, bytes)
}

/// The LED byte of a USB keyboard for a combination of [`led`] bits.
pub fn led_report(leds: u8) -> u8 {
    (if leds & led::NUM_LOCK != 0 { 1 << 0 } else { 0 })
        | (if leds & led::CAPS_LOCK != 0 { 1 << 1 } else { 0 })
        | (if leds & led::SCROLL_LOCK != 0 { 1 << 2 } else { 0 })
}

/// Usage of the first modifier key (left Ctrl); the eight modifier keys
/// follow each other in the order of the bits of the first report byte.
const FIRST_MODIFIER: u8 = 0xE0;
/// Number of keys a report can name besides the modifiers.
const REPORT_KEYS: usize = 6;
/// The usage that says that more keys are down than the keyboard can tell apart, and the
/// highest one that reports an error instead of a key.
const TOO_MANY_KEYS: u8 = 0x01;
const LAST_ERROR_USAGE: u8 = 0x03;

/// A key that went down or up, named by its usage (see
/// [`crate::keyboard::Keyboard::key_by_usage`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyChange {
    pub usage: u8,
    pub pressed: bool,
}

/// Most changes one report can cause: every modifier, six keys released
/// and six others pressed.
const MAX_CHANGES: usize = 8 + 2 * REPORT_KEYS;

/// The key changes of one report, in the order they are to be handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChanges {
    items: [KeyChange; MAX_CHANGES],
    len: usize,
}

impl KeyChanges {
    const fn new() -> Self {
        Self {
            items: [KeyChange { usage: 0, pressed: false }; MAX_CHANGES],
            len: 0,
        }
    }

    fn push(&mut self, usage: u8, pressed: bool) {
        self.items[self.len] = KeyChange { usage, pressed };
        self.len += 1;
    }

    pub fn as_slice(&self) -> &[KeyChange] {
        &self.items[..self.len]
    }
}

/// A keyboard in the boot protocol. Its reports say which keys are down;
/// this turns them into presses and releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootKeyboard {
    modifiers: u8,
    keys: [u8; REPORT_KEYS],
}

impl Default for BootKeyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl BootKeyboard {
    /// A keyboard with no key down.
    pub const fn new() -> Self {
        Self {
            modifiers: 0,
            keys: [0; REPORT_KEYS],
        }
    }

    /// Takes a report and says what changed since the one before: first
    /// the modifier keys, then the keys that were released, then the ones
    /// that were pressed. A key typed together with Shift therefore finds
    /// Shift already down.
    ///
    /// A report that is too short changes nothing. One that says that more keys are
    /// down than it can name does so for the modifier keys alone: they have their own
    /// byte, and what is said there is true.
    pub fn report(&mut self, report: &[u8]) -> KeyChanges {
        let mut changes = KeyChanges::new();
        if report.len() < KEYBOARD_REPORT_BYTES {
            return changes;
        }
        let mut keys = [0; REPORT_KEYS];
        keys.copy_from_slice(&report[2..KEYBOARD_REPORT_BYTES]);
        match keys.iter().filter(|usage| (1..=LAST_ERROR_USAGE).contains(usage)).max() {
            None => {}
            Some(&TOO_MANY_KEYS) => {
                self.apply(report[0], self.keys, &mut changes);
                return changes;
            }
            Some(_) => return changes,
        }
        // A usage named twice counts once.
        for index in 1..REPORT_KEYS {
            if keys[..index].contains(&keys[index]) {
                keys[index] = 0;
            }
        }
        self.apply(report[0], keys, &mut changes);
        changes
    }

    /// Releases every key that is down, for a keyboard that went away.
    pub fn release_all(&mut self) -> KeyChanges {
        let mut changes = KeyChanges::new();
        self.apply(0, [0; REPORT_KEYS], &mut changes);
        changes
    }

    fn apply(&mut self, modifiers: u8, keys: [u8; REPORT_KEYS], changes: &mut KeyChanges) {
        for bit in 0..8 {
            let mask = 1 << bit;
            if (self.modifiers ^ modifiers) & mask != 0 {
                changes.push(FIRST_MODIFIER + bit, modifiers & mask != 0);
            }
        }
        for &usage in &self.keys {
            if usage != 0 && !keys.contains(&usage) {
                changes.push(usage, false);
            }
        }
        for &usage in &keys {
            if usage != 0 && !self.keys.contains(&usage) {
                changes.push(usage, true);
            }
        }
        self.modifiers = modifiers;
        self.keys = keys;
    }
}

/// The automatic repeat of a key that is held down. A PS/2 keyboard does
/// this by itself; for a USB keyboard it is the task of the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typematic {
    /// The key that repeats; zero for none.
    usage: u8,
    /// When it repeats next, in milliseconds.
    next_ms: u64,
}

impl Default for Typematic {
    fn default() -> Self {
        Self::new()
    }
}

impl Typematic {
    /// Time a key is held before it starts to repeat, in milliseconds: the
    /// value PS/2 keyboards start with.
    pub const DELAY_MS: u64 = 500;
    /// Time between two repeats, in milliseconds: about eleven a second,
    /// also as PS/2 keyboards start.
    pub const PERIOD_MS: u64 = 90;

    pub const fn new() -> Self {
        Self { usage: 0, next_ms: 0 }
    }

    /// Takes note of a key change at the time `now_ms`: the key pressed
    /// last is the one that repeats, until it or the modifier state
    /// changes hands. Modifier keys do not repeat.
    pub fn change(&mut self, change: KeyChange, now_ms: u64) {
        if change.usage >= FIRST_MODIFIER {
            return;
        }
        if change.pressed {
            self.usage = change.usage;
            self.next_ms = now_ms + Self::DELAY_MS;
        } else if change.usage == self.usage {
            self.usage = 0;
        }
    }

    /// Stops the repeat.
    pub fn stop(&mut self) {
        self.usage = 0;
    }

    /// Whether there is a key that repeats, so that somebody has to ask when it is due.
    pub const fn is_held(&self) -> bool {
        self.usage != 0
    }

    /// The key to press once more, if a repeat is due at the time `now_ms`.
    /// Called less often than the repeat period, it does not catch up.
    pub fn due(&mut self, now_ms: u64) -> Option<u8> {
        if self.usage == 0 || now_ms < self.next_ms {
            return None;
        }
        self.next_ms = (self.next_ms + Self::PERIOD_MS).max(now_ms + 1);
        Some(self.usage)
    }
}

/// Reads a mouse report in the boot protocol: buttons, movement to the
/// right and movement down. Many mice add a fourth byte for the wheel,
/// which counts turning away from the user as positive.
pub fn parse_boot_mouse(report: &[u8]) -> Option<MousePacket> {
    if report.len() < MOUSE_REPORT_BYTES {
        return None;
    }
    let wheel = report.get(3).map_or(0, |&byte| (byte as i8).saturating_neg());
    Some(MousePacket {
        dx: report[1] as i8 as i16,
        dy: report[2] as i8 as i16,
        wheel,
        // What the other bits mean is up to the mouse.
        buttons: Buttons::from_bits(report[0] & 0b111),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::{Key, Keyboard};
    use crate::usb::configuration::settings;

    fn changes(keyboard: &mut BootKeyboard, report: [u8; 8]) -> Vec<(u8, bool)> {
        keyboard.report(&report).as_slice().iter().map(|change| (change.usage, change.pressed)).collect()
    }

    #[test]
    fn requests() {
        assert_eq!(set_boot_protocol(1).to_u64().to_le_bytes(), [0x21, 0x0B, 0, 0, 1, 0, 0, 0]);
        assert_eq!(set_idle(2).to_u64().to_le_bytes(), [0x21, 0x0A, 0, 0, 2, 0, 0, 0]);
        assert_eq!(set_leds(0, 0, 1).to_u64().to_le_bytes(), [0x21, 0x09, 0x00, 0x02, 0, 0, 1, 0]);
        assert_eq!(set_leds(1, 3, 2).to_u64().to_le_bytes(), [0x21, 0x09, 0x03, 0x02, 1, 0, 2, 0]);
        assert_eq!(get_feature(1, 8, 257).to_u64().to_le_bytes(), [0xA1, 0x01, 0x08, 0x03, 1, 0, 1, 1]);
        assert_eq!(set_feature(2, 3, 2).to_u64().to_le_bytes(), [0x21, 0x09, 0x03, 0x03, 2, 0, 2, 0]);
        assert_eq!(set_report_protocol(1).to_u64().to_le_bytes(), [0x21, 0x0B, 1, 0, 1, 0, 0, 0]);
        assert_eq!(get_report_descriptor(2, 0x0134).to_u64().to_le_bytes(), [0x81, 0x06, 0x00, 0x22, 2, 0, 0x34, 0x01]);
        assert_eq!(led_report(0), 0);
        assert_eq!(led_report(led::NUM_LOCK), 1);
        assert_eq!(led_report(led::CAPS_LOCK), 2);
        assert_eq!(led_report(led::SCROLL_LOCK), 4);
        assert_eq!(led_report(led::NUM_LOCK | led::CAPS_LOCK | led::SCROLL_LOCK), 7);
    }

    #[test]
    fn the_length_of_the_report_descriptor() {
        let length = |descriptors: &[u8]| {
            let interface = [&[9, 4, 0, 0, 1, 3, 0, 0, 0], descriptors].concat();
            report_descriptor_bytes(&settings(&interface).next().unwrap())
        };
        let endpoint = [7, 5, 0x81, 3, 8, 0, 10];
        // As QEMU's tablet has it, and behind the endpoint, as some old ones do.
        let hid = [9, 0x21, 0x01, 0, 0, 1, 0x22, 74, 0];
        assert_eq!(length(&[&hid[..], &endpoint].concat()), Some(74));
        assert_eq!(length(&[&endpoint[..], &hid].concat()), Some(74));
        // One of another kind comes first.
        assert_eq!(length(&[12, 0x21, 0x11, 1, 0, 2, 0x23, 9, 0, 0x22, 0x34, 0x01]), Some(0x134));
        // None, none said, and one that is cut off.
        assert_eq!(length(&endpoint), None);
        assert_eq!(length(&[9, 0x21, 0x11, 1, 0, 1, 0x23, 9, 0]), None);
        assert_eq!(length(&[8, 0x21, 0x11, 1, 0, 1, 0x22, 74]), None);
        assert_eq!(length(&[2, 0x21]), None);
    }

    /// Appendix E of the standard: a keyboard and a mouse in one device. How long the report descriptors are is
    /// in the third kind of descriptor, and all of it has 0x3B bytes with the nine of the configuration.
    #[test]
    fn the_device_of_the_standard() {
        #[rustfmt::skip]
        let interfaces = [
            9, 4, 0, 0, 1, 3, 1, 1, 0, 9, 0x21, 0x01, 0x01, 0, 1, 0x22, 0x3F, 0, 7, 5, 0x81, 3, 8, 0, 10,
            9, 4, 1, 0, 1, 3, 1, 2, 0, 9, 0x21, 0x01, 0x01, 0, 1, 0x22, 0x32, 0, 7, 5, 0x82, 3, 8, 0, 10,
        ];
        assert_eq!(9 + interfaces.len(), 0x3B);
        let found: Vec<(crate::usb::Kind, Option<u16>)> =
            settings(&interfaces).map(|interface| (interface.header.code.kind(), report_descriptor_bytes(&interface))).collect();
        assert_eq!(found, [(crate::usb::Kind::Keyboard, Some(63)), (crate::usb::Kind::Mouse, Some(50))]);
    }

    /// Appendix C and appendix F.5 of the standard, in the boot protocol.
    #[test]
    fn the_reports_of_the_standard() {
        let mut keyboard = BootKeyboard::new();
        for (report, expected) in [
            ([0x40, 0, 0, 0, 0, 0, 0, 0], &[(0xE6, true)][..]),
            ([0x40, 0, 0x04, 0x1B, 0, 0, 0, 0], &[(0x04, true), (0x1B, true)]),
            ([0x40, 0, 1, 1, 1, 1, 1, 1], &[]),
            ([0x00, 0, 1, 1, 1, 1, 1, 1], &[(0xE6, false)]),
            ([0x00, 0, 0x1B, 0, 0, 0, 0, 0], &[(0x04, false)]),
            ([0; 8], &[(0x1B, false)]),
            // A, F1 and the five of the number pad.
            ([0, 0, 0x04, 0x3A, 0x5D, 0, 0, 0], &[(0x04, true), (0x3A, true), (0x5D, true)]),
        ] {
            assert_eq!(changes(&mut keyboard, report), expected);
        }
    }

    #[test]
    fn reports_become_presses_and_releases() {
        let mut keyboard = BootKeyboard::new();
        assert_eq!(changes(&mut keyboard, [0, 0, 0x04, 0, 0, 0, 0, 0]), [(0x04, true)]);
        // The same report again: nothing changed.
        assert_eq!(changes(&mut keyboard, [0, 0, 0x04, 0, 0, 0, 0, 0]), []);
        // A second key; the first one moves to another place in the report.
        assert_eq!(changes(&mut keyboard, [0, 0, 0x05, 0x04, 0, 0, 0, 0]), [(0x05, true)]);
        assert_eq!(changes(&mut keyboard, [0, 0, 0x05, 0, 0, 0, 0, 0]), [(0x04, false)]);
        assert_eq!(changes(&mut keyboard, [0; 8]), [(0x05, false)]);
    }

    #[test]
    fn modifiers_come_first() {
        let mut keyboard = BootKeyboard::new();
        // Left Shift and a key in the same report.
        assert_eq!(changes(&mut keyboard, [0x02, 0, 0x04, 0, 0, 0, 0, 0]), [(0xE1, true), (0x04, true)]);
        // Shift goes, the key goes and another one comes, all at once.
        assert_eq!(
            changes(&mut keyboard, [0x00, 0, 0x05, 0, 0, 0, 0, 0]),
            [(0xE1, false), (0x04, false), (0x05, true)]
        );
        // Every modifier bit has its usage.
        assert_eq!(
            changes(&mut keyboard, [0xFF, 0, 0x05, 0, 0, 0, 0, 0]),
            [(0xE0, true), (0xE1, true), (0xE2, true), (0xE3, true), (0xE4, true), (0xE5, true), (0xE6, true), (0xE7, true)]
        );
        assert_eq!(changes(&mut keyboard, [0x10, 0, 0x05, 0, 0, 0, 0, 0]).len(), 7);
    }

    #[test]
    fn the_most_changes_fit() {
        let mut keyboard = BootKeyboard::new();
        assert_eq!(changes(&mut keyboard, [0x00, 0, 4, 5, 6, 7, 8, 9]).len(), 6);
        let all = changes(&mut keyboard, [0xFF, 0, 10, 11, 12, 13, 14, 15]);
        assert_eq!(all.len(), 20);
        assert!(all[..8].iter().all(|&(usage, pressed)| usage >= 0xE0 && pressed));
        assert!(all[8..14].iter().all(|&(_, pressed)| !pressed));
        assert!(all[14..].iter().all(|&(_, pressed)| pressed));
        let released: Vec<(u8, bool)> = keyboard.release_all().as_slice().iter().map(|change| (change.usage, change.pressed)).collect();
        assert_eq!(released.len(), 14);
        assert!(released.iter().all(|&(_, pressed)| !pressed));
        assert_eq!(keyboard, BootKeyboard::new());
    }

    #[test]
    fn damaged_reports_change_nothing() {
        let mut keyboard = BootKeyboard::new();
        assert_eq!(changes(&mut keyboard, [0, 0, 0x04, 0x05, 0, 0, 0, 0]).len(), 2);
        // The keyboard is broken.
        assert_eq!(changes(&mut keyboard, [0x02, 0, 2, 2, 2, 2, 2, 2]), []);
        assert_eq!(changes(&mut keyboard, [0x02, 0, 3, 3, 3, 3, 3, 3]), []);
        // Too many keys at once: the keyboard reports an error in every
        // place. The keys that were down stay down, and Shift is held.
        assert_eq!(changes(&mut keyboard, [0x02, 0, 1, 1, 1, 1, 1, 1]), [(0xE1, true)]);
        assert_eq!(changes(&mut keyboard, [0, 0, 0x04, 0x05, 0, 0, 0, 0]), [(0xE1, false)]);
        // A short report.
        assert_eq!(keyboard.report(&[0, 0, 0x06]).as_slice(), []);
        assert_eq!(keyboard.report(&[]).as_slice(), []);
        // A key named twice is pressed once.
        assert_eq!(changes(&mut keyboard, [0, 0, 0x04, 0x05, 0x07, 0x07, 0, 0]), [(0x07, true)]);
        // A longer report: the first eight bytes count.
        assert_eq!(keyboard.report(&[0, 0, 0x04, 0x05, 0, 0, 0, 0, 0x09, 0x0A]).as_slice().len(), 1);
    }

    #[test]
    fn reports_type_text() {
        // "Hi!" as a keyboard would report it.
        let reports: [[u8; 8]; 7] = [
            [0x02, 0, 0, 0, 0, 0, 0, 0],
            [0x02, 0, 0x0B, 0, 0, 0, 0, 0],
            [0x00, 0, 0, 0, 0, 0, 0, 0],
            [0x00, 0, 0x0C, 0, 0, 0, 0, 0],
            [0x20, 0, 0x0C, 0x1E, 0, 0, 0, 0],
            [0x20, 0, 0, 0, 0, 0, 0, 0],
            [0x00, 0, 0, 0, 0, 0, 0, 0],
        ];
        let mut boot = BootKeyboard::new();
        let mut keyboard = Keyboard::new();
        let mut text = String::new();
        for report in reports {
            for change in boot.report(&report).as_slice() {
                let events = keyboard.key_by_usage(change.usage, change.pressed);
                text.extend(events.filter(|event| event.pressed).filter_map(|event| event.character));
            }
        }
        assert_eq!(text, "Hi!");
        assert_eq!(keyboard.key_by_usage(0x28, true).next().unwrap().key, Key::Enter);
    }

    #[test]
    fn held_keys_repeat() {
        let mut typematic = Typematic::new();
        assert_eq!(typematic.due(10_000), None);
        typematic.change(KeyChange { usage: 0x04, pressed: true }, 1000);
        assert_eq!(typematic.due(1000), None);
        assert_eq!(typematic.due(1499), None);
        assert_eq!(typematic.due(1500), Some(0x04));
        assert_eq!(typematic.due(1500), None);
        assert_eq!(typematic.due(1589), None);
        assert_eq!(typematic.due(1590), Some(0x04));
        // Asked late, it repeats once and goes on from there.
        assert_eq!(typematic.due(5000), Some(0x04));
        assert_eq!(typematic.due(5000), None);
        assert_eq!(typematic.due(5001), Some(0x04));
        assert_eq!(typematic.due(5090), None);
        assert_eq!(typematic.due(5091), Some(0x04));

        // Another key takes over; releasing the first one changes nothing.
        typematic.change(KeyChange { usage: 0x05, pressed: true }, 6000);
        typematic.change(KeyChange { usage: 0x04, pressed: false }, 6010);
        assert_eq!(typematic.due(6400), None);
        assert_eq!(typematic.due(6500), Some(0x05));
        // Modifiers neither repeat nor stop the repeat.
        typematic.change(KeyChange { usage: 0xE1, pressed: true }, 6510);
        assert_eq!(typematic.due(6590), Some(0x05));
        typematic.change(KeyChange { usage: 0x05, pressed: false }, 6600);
        assert_eq!(typematic.due(9000), None);

        typematic.change(KeyChange { usage: 0x06, pressed: true }, 9000);
        typematic.stop();
        assert_eq!(typematic.due(20_000), None);
    }

    #[test]
    fn mouse_reports() {
        // Left button, right 5, up 3.
        let packet = parse_boot_mouse(&[0x01, 5, 0xFD]).unwrap();
        assert_eq!((packet.dx, packet.dy, packet.wheel), (5, -3, 0));
        assert_eq!(packet.buttons, Buttons::from_bits(1));
        // Right and middle button, left 128, down 127, wheel towards the
        // user, which the report counts as negative.
        let packet = parse_boot_mouse(&[0x06, 0x80, 0x7F, 0xFF]).unwrap();
        assert_eq!((packet.dx, packet.dy, packet.wheel), (-128, 127, 1));
        assert_eq!(packet.buttons, Buttons { right: true, middle: true, ..Buttons::NONE });
        assert_eq!(parse_boot_mouse(&[0, 0, 0, 0x01]).unwrap().wheel, -1);
        assert_eq!(parse_boot_mouse(&[0, 0, 0, 0x80]).unwrap().wheel, 127);
        // More bytes than a wheel mouse sends are ignored; fewer than three
        // are not a report.
        assert_eq!(parse_boot_mouse(&[0, 1, 2, 0, 9, 9, 9, 9]).unwrap().dx, 1);
        assert_eq!(parse_boot_mouse(&[0, 1]), None);
        assert_eq!(parse_boot_mouse(&[]), None);
    }
}
