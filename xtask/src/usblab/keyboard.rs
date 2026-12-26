//! A keyboard with a bit for every key, as keyboards for games have: any number
//! of keys can be down at once. It has no boot protocol, so what its reports
//! mean stands in its report descriptor only. On the same interface it has keys
//! for the volume and the music, in reports of their own, and it has lights for
//! the lock keys.
//!
//! `usb-lab plug pipe` plugs one in that has an interrupt endpoint for what it is sent, as the
//! standard allows. Such reports belong there then, and the request for them it does not know.
//!
//! Its reports are like those of the firmware QMK, which many such keyboards
//! have.

use std::time::Instant;

use crate::Result;

use super::descriptors::{Answer, Descriptors, INTERRUPT, REPORTS as REPORT_PIPE, Setup, configuration, endpoint, hid, interface};
use super::{Device, Timetable};

pub const NAME: &str = "nkro-keyboard";
const PRODUCT: u16 = 1;

/// The numbers of its two kinds of reports.
const KEYS: u8 = 1;
const MEDIA: u8 = 2;
/// The keys with a bit each, from the number zero on, besides the modifiers.
const KEYS_WITH_A_BIT: usize = 160;
/// The first of the eight modifiers, left Ctrl.
pub const FIRST_MODIFIER: u8 = 0xE0;
/// Where it is told its lights, if it has an endpoint for that.
const LIGHT_PIPE: u8 = 0x02;

/// How long a key is held that is pressed and let go, and how long after that
/// nothing is done.
pub const HOLD_MS: u64 = 30;
pub const REST_MS: u64 = 15;

/// What its reports mean.
#[rustfmt::skip]
pub const REPORTS: &[u8] = &[
    0x05, 0x01,       // Usage Page (Generic Desktop)
    0x09, 0x06,       // Usage (Keyboard)
    0xA1, 0x01,       // Collection (Application)
    0x85, KEYS,       //   Report ID
    0x05, 0x07,       //   Usage Page (Keyboard)
    0x15, 0x00,       //   Logical Minimum (0)
    0x25, 0x01,       //   Logical Maximum (1)
    0x75, 0x01,       //   Report Size (1)
    0x19, 0xE0,       //   Usage Minimum (left Ctrl)
    0x29, 0xE7,       //   Usage Maximum (right System)
    0x95, 0x08,       //   Report Count (8)
    0x81, 0x02,       //   Input (Data, Variable, Absolute)
    0x19, 0x00,       //   Usage Minimum (0)
    0x29, 0x9F,       //   Usage Maximum (159)
    0x95, 0xA0,       //   Report Count (160)
    0x81, 0x02,       //   Input (Data, Variable, Absolute)
    0x05, 0x08,       //   Usage Page (LEDs)
    0x19, 0x01,       //   Usage Minimum (Num Lock)
    0x29, 0x05,       //   Usage Maximum (Kana)
    0x95, 0x05,       //   Report Count (5)
    0x91, 0x02,       //   Output (Data, Variable, Absolute)
    0x95, 0x03,       //   Report Count (3)
    0x91, 0x03,       //   Output (Constant, Variable, Absolute)
    0xC0,             // End Collection
    0x05, 0x0C,       // Usage Page (Consumer)
    0x09, 0x01,       // Usage (Consumer Control)
    0xA1, 0x01,       // Collection (Application)
    0x85, MEDIA,      //   Report ID
    0x15, 0x00,       //   Logical Minimum (0)
    0x26, 0xFF, 0x03, //   Logical Maximum (1023)
    0x19, 0x00,       //   Usage Minimum (0)
    0x2A, 0xFF, 0x03, //   Usage Maximum (1023)
    0x75, 0x10,       //   Report Size (16)
    0x95, 0x01,       //   Report Count (1)
    0x81, 0x00,       //   Input (Data, Array, Absolute)
    0xC0,             // End Collection
];

/// A key by its number in the HID Usage Tables: one of the page of the
/// keyboards, or one of those for the volume and the like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Ordinary(u8),
    Media(u16),
}

/// The keys that are no letters, digits or function keys, by the names QEMU has
/// for them in `sendkey`.
const NAMED: &[(&str, Key)] = &[
    ("ret", Key::Ordinary(0x28)),
    ("esc", Key::Ordinary(0x29)),
    ("backspace", Key::Ordinary(0x2A)),
    ("tab", Key::Ordinary(0x2B)),
    ("spc", Key::Ordinary(0x2C)),
    ("minus", Key::Ordinary(0x2D)),
    ("equal", Key::Ordinary(0x2E)),
    ("bracket_left", Key::Ordinary(0x2F)),
    ("bracket_right", Key::Ordinary(0x30)),
    ("backslash", Key::Ordinary(0x31)),
    ("semicolon", Key::Ordinary(0x33)),
    ("apostrophe", Key::Ordinary(0x34)),
    ("grave_accent", Key::Ordinary(0x35)),
    ("comma", Key::Ordinary(0x36)),
    ("dot", Key::Ordinary(0x37)),
    ("slash", Key::Ordinary(0x38)),
    ("caps_lock", Key::Ordinary(0x39)),
    ("scroll_lock", Key::Ordinary(0x47)),
    ("insert", Key::Ordinary(0x49)),
    ("home", Key::Ordinary(0x4A)),
    ("pgup", Key::Ordinary(0x4B)),
    ("delete", Key::Ordinary(0x4C)),
    ("end", Key::Ordinary(0x4D)),
    ("pgdn", Key::Ordinary(0x4E)),
    ("right", Key::Ordinary(0x4F)),
    ("left", Key::Ordinary(0x50)),
    ("down", Key::Ordinary(0x51)),
    ("up", Key::Ordinary(0x52)),
    ("num_lock", Key::Ordinary(0x53)),
    ("less", Key::Ordinary(0x64)),
    ("ctrl", Key::Ordinary(0xE0)),
    ("shift", Key::Ordinary(0xE1)),
    ("alt", Key::Ordinary(0xE2)),
    ("meta_l", Key::Ordinary(0xE3)),
    ("ctrl_r", Key::Ordinary(0xE4)),
    ("shift_r", Key::Ordinary(0xE5)),
    ("alt_r", Key::Ordinary(0xE6)),
    ("meta_r", Key::Ordinary(0xE7)),
    ("audionext", Key::Media(0xB5)),
    ("audioprev", Key::Media(0xB6)),
    ("audiostop", Key::Media(0xB7)),
    ("audioplay", Key::Media(0xCD)),
    ("audiomute", Key::Media(0xE2)),
    ("volumeup", Key::Media(0xE9)),
    ("volumedown", Key::Media(0xEA)),
    ("brightnessup", Key::Media(0x6F)),
    ("brightnessdown", Key::Media(0x70)),
];

/// The lights, in the order of their bits.
pub const LIGHTS: [&str; 5] = ["Num Lock", "Caps Lock", "Scroll Lock", "Compose", "Kana"];

impl Key {
    fn by_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if let Some(&(_, key)) = NAMED.iter().find(|(known, _)| *known == name) {
            return Some(key);
        }
        if let Some(Ok(number)) = name.strip_prefix('f').map(str::parse::<u8>) {
            return match number {
                1..=12 => Some(Key::Ordinary(0x3A + number - 1)),
                13..=24 => Some(Key::Ordinary(0x68 + number - 13)),
                _ => None,
            };
        }
        match name.as_bytes() {
            &[letter @ b'a'..=b'z'] => Some(Key::Ordinary(0x04 + letter - b'a')),
            &[digit @ b'1'..=b'9'] => Some(Key::Ordinary(0x1E + digit - b'1')),
            b"0" => Some(Key::Ordinary(0x27)),
            _ => None,
        }
    }
}

pub struct Keyboard {
    descriptors: Descriptors,
    has_pipe: bool,
    /// The keys that are down when everything in `reports` was sent.
    down: Vec<Key>,
    /// The reports to send, and pauses.
    reports: Timetable<Option<Vec<u8>>>,
}

impl Keyboard {
    pub fn new() -> Self {
        Self {
            descriptors: Descriptors::of_input_device(PRODUCT, "Lab Keyboard", REPORTS.to_vec()),
            has_pipe: false,
            down: Vec::new(),
            reports: Timetable::new(),
        }
    }

    /// Presses the keys or lets them go, all at once: `after_ms` after what was
    /// done last.
    fn change(&mut self, keys: &[Key], down: bool, after_ms: u64) {
        self.down.retain(|key| !keys.contains(key));
        if down {
            self.down.extend(keys);
        }
        let mut after_ms = after_ms;
        // One report for each of the two parts of the keyboard, if it has
        // changed.
        if keys.iter().any(|key| matches!(key, Key::Ordinary(_))) {
            self.reports.push(after_ms, Some(self.keys_down()));
            after_ms = 0;
        }
        if keys.iter().any(|key| matches!(key, Key::Media(_))) {
            self.reports.push(after_ms, Some(self.media_key_down()));
        }
    }

    fn keys_down(&self) -> Vec<u8> {
        let mut report = vec![0; 2 + KEYS_WITH_A_BIT / 8];
        report[0] = KEYS;
        for key in &self.down {
            match *key {
                Key::Ordinary(key @ FIRST_MODIFIER..) => report[1] |= 1 << (key - FIRST_MODIFIER),
                Key::Ordinary(key) => report[2 + usize::from(key / 8)] |= 1 << (key % 8),
                Key::Media(_) => {}
            }
        }
        report
    }

    /// There is room for one of those keys; the one that was pressed last counts.
    fn media_key_down(&self) -> Vec<u8> {
        let last = self.down.iter().rev().find_map(|key| if let Key::Media(key) = key { Some(*key) } else { None });
        let [low, high] = last.unwrap_or(0).to_le_bytes();
        vec![MEDIA, low, high]
    }
}

/// The names of the lights that are on in a report about them.
fn lights_in(report: &[u8]) -> Option<String> {
    let &[KEYS, lights] = report else {
        return None;
    };
    let on: Vec<&str> = (0..).zip(LIGHTS).filter(|(bit, _)| lights & 1 << bit != 0).map(|(_, name)| name).collect();
    Some(if on.is_empty() { "none".into() } else { on.join(", ") })
}

/// Reads the keys of a step, joined as `sendkey` of QEMU has them: `ctrl-c`.
pub fn keys(names: &str) -> Result<Vec<Key>> {
    names.split('-').map(|name| Key::by_name(name).ok_or_else(|| format!("there is no key {name:?}").into())).collect()
}

impl Device for Keyboard {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        self.has_pipe = match words {
            [] => false,
            [word] if word == "pipe" => true,
            _ => return Err(format!("{NAME} is plugged in as it is, or with a \"pipe\", not {:?}", words.join(" ")).into()),
        };
        let mut body = [interface(0, 0, 0, 1), hid(REPORTS.len() as u16), endpoint(REPORT_PIPE, INTERRUPT, 64, 4)].concat();
        if self.has_pipe {
            body[4] = 2;
            body.extend(endpoint(LIGHT_PIPE, INTERRUPT, 8, 4));
        }
        self.descriptors.configurations = vec![configuration(1, 1, &body)];
        self.down.clear();
        self.reports.clear();
        Ok(())
    }

    fn reset(&mut self) {}

    fn control(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Answer {
        match (setup.what(), setup.value, lights_in(data)) {
            // SET_REPORT: the lights.
            ((0x21, 0x09), 0x0201, Some(lights)) if !self.has_pipe => {
                said.push(format!("lights: {lights}"));
                Answer::DONE
            }
            // SET_IDLE: it only reports what has changed anyway.
            ((0x21, 0x0A), _, _) => Answer::DONE,
            // Among them SET_PROTOCOL, since it has only one.
            _ => Answer::Stall,
        }
    }

    fn be_told(&mut self, endpoint: u8, report: &[u8], said: &mut Vec<String>) {
        said.push(match lights_in(report) {
            Some(lights) if endpoint == LIGHT_PIPE => format!("lights over the pipe: {lights}"),
            _ => format!("was told something over endpoint {endpoint:02x} that makes no sense: {report:02x?}"),
        });
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words[..] {
            ["key", names] => {
                let keys = keys(names)?;
                self.change(&keys, true, 0);
                self.change(&keys, false, HOLD_MS);
            }
            ["key", names, "down"] => self.change(&keys(names)?, true, 0),
            ["key", names, "up"] => self.change(&keys(names)?, false, 0),
            _ => return Err(format!("{NAME} does not know what to do with: {}", words.join(" ")).into()),
        }
        self.reports.push(REST_MS, None);
        Ok(())
    }

    fn report(&mut self, now: Instant) -> Option<Vec<u8>> {
        while let Some(next) = self.reports.next(now) {
            // Nothing is sent at the end of a pause.
            if next.is_some() {
                return next;
            }
        }
        None
    }

    fn is_at_rest(&self) -> bool {
        self.reports.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use duffos_hid::{Control, ControlReader, KeyReader, Role, parse, roles};

    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// The reports that a step makes, with the milliseconds after which they go.
    fn reports(keyboard: &mut Keyboard, step: &str) -> Vec<(u64, Vec<u8>)> {
        keyboard.order(&words(step)).unwrap();
        let start = Instant::now();
        let mut sent = Vec::new();
        for ms in 0.. {
            while let Some(report) = keyboard.report(start + Duration::from_millis(ms)) {
                sent.push((ms, report));
            }
            if keyboard.is_at_rest() {
                break;
            }
        }
        sent
    }

    /// What DuffOS reads out of the descriptor: a keyboard, and media keys.
    fn readers() -> (KeyReader, ControlReader) {
        let descriptor = parse(REPORTS).unwrap();
        let Ok([Role::Keyboard(keys), Role::Controls(controls)]) = <[Role; 2]>::try_from(roles(&descriptor)) else {
            panic!("it is something else");
        };
        assert_eq!(keys.most_keys(), None);
        (KeyReader::new(keys), ControlReader::new(controls))
    }

    #[test]
    fn the_system_reads_what_the_keyboard_sends() {
        let mut keyboard = Keyboard::new();
        let (mut keys, mut controls) = readers();
        let mut heard = |keyboard: &mut Keyboard, step: &str| {
            let (mut typed, mut pressed) = (Vec::new(), Vec::new());
            for (_, report) in reports(keyboard, step) {
                keys.report(&report, &mut |change| typed.push((change.usage, change.pressed)));
                controls.report(&report, &mut |control| pressed.push(control));
            }
            (typed, pressed)
        };
        assert_eq!(heard(&mut keyboard, "key a").0, [(0x04, true), (0x04, false)]);
        assert_eq!(heard(&mut keyboard, "key shift-9").0, [(0xE1, true), (0x26, true), (0xE1, false), (0x26, false)]);
        assert_eq!(heard(&mut keyboard, "key F13 down").0, [(0x68, true)]);
        // Eight more at once, and the first one is still down.
        let eight = heard(&mut keyboard, "key a-s-d-f-g-h-j-k down").0;
        assert_eq!(eight, [0x04, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x16].map(|key| (key, true)));
        assert_eq!(heard(&mut keyboard, "key volumeup"), (vec![], vec![Control::VolumeUp]));
        assert_eq!(heard(&mut keyboard, "key f13-a up").0, [(0x04, false), (0x68, false)]);
        assert_eq!(heard(&mut keyboard, "key audiomute-f24").0, [(0x73, true), (0x73, false)]);
        // Nobody holds the keys of a keyboard that was just plugged in.
        keyboard.plug(&[]).unwrap();
        assert_eq!(keyboard.keys_down(), [&[KEYS][..], &[0; 21]].concat());
    }

    #[test]
    fn a_key_is_held_for_a_moment() {
        let mut keyboard = Keyboard::new();
        let times: Vec<u64> = reports(&mut keyboard, "key ctrl-c").iter().map(|(ms, _)| *ms).collect();
        assert_eq!(times, [0, HOLD_MS]);
        // Two in a row: the second one waits a little.
        let mut keyboard = Keyboard::new();
        keyboard.order(&words("key a")).unwrap();
        let times: Vec<u64> = reports(&mut keyboard, "key b").iter().map(|(ms, _)| *ms).collect();
        assert_eq!(times, [0, HOLD_MS, HOLD_MS + REST_MS, 2 * HOLD_MS + REST_MS]);
    }

    #[test]
    fn the_lights_are_told_by_name() {
        let mut keyboard = Keyboard::new();
        let mut said = Vec::new();
        let setup = |request, value| Setup { request_type: 0x21, request, value, index: 0, length: 2 };
        for lights in [0b10, 0b111, 0] {
            assert_eq!(keyboard.control(setup(9, 0x0201), &[1, lights], &mut said), Answer::DONE);
        }
        assert_eq!(said, ["lights: Caps Lock", "lights: Num Lock, Caps Lock, Scroll Lock", "lights: none"]);
        // Lights without the number of the report, and the boot protocol.
        assert_eq!(keyboard.control(setup(9, 0x0200), &[2], &mut said), Answer::Stall);
        assert_eq!(keyboard.control(setup(0x0B, 0), &[], &mut said), Answer::Stall);
    }

    #[test]
    fn one_with_a_pipe_is_told_its_lights_there() {
        use super::super::descriptors::Tables;

        let mut keyboard = Keyboard::new();
        let endpoints = |keyboard: &Keyboard| {
            let tables = Tables::of(&keyboard.descriptors.configurations[0], &[]);
            tables.endpoints.iter().filter(|endpoint| endpoint.kind == INTERRUPT).count()
        };
        keyboard.plug(&words("pipe")).unwrap();
        assert_eq!((endpoints(&keyboard), keyboard.descriptors.configurations[0][13]), (2, 2));
        let mut said = Vec::new();
        keyboard.be_told(LIGHT_PIPE, &[1, 0b11], &mut said);
        assert_eq!(said, ["lights over the pipe: Num Lock, Caps Lock"]);
        let setup = Setup { request_type: 0x21, request: 9, value: 0x0201, index: 0, length: 2 };
        assert_eq!(keyboard.control(setup, &[1, 1], &mut said), Answer::Stall);
        // Without the number of the report, and where nobody listens.
        keyboard.be_told(LIGHT_PIPE, &[0b11], &mut said);
        keyboard.be_told(0x03, &[1, 0b11], &mut said);
        assert!(said[1..].iter().all(|line| line.contains("makes no sense")));
        // It is plugged in once more, without it.
        keyboard.plug(&[]).unwrap();
        assert_eq!(endpoints(&keyboard), 1);
    }

    #[test]
    fn what_a_keyboard_cannot_do_is_said() {
        let mut keyboard = Keyboard::new();
        for wrong in ["key", "key ctrl-", "key f25", "key f0", "key ä", "key a sideways", "key a down up", "tap"] {
            assert!(keyboard.order(&words(wrong)).is_err(), "{wrong:?}");
        }
        assert!(keyboard.is_at_rest());
        assert!(keyboard.plug(&words("twice")).is_err());
    }
}
