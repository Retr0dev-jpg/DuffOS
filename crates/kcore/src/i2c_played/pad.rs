//! The device of [`super::Played`] behind HID over I2C: a touchpad of the precision kind, or a
//! keyboard ([`Pad::keyboard`]).
//!
//! What it reports is as the sample descriptor of such pads in `duffos-hid` says
//! (`samples::TOUCHPAD`): room for three fingers, a surface of 101.6 by 69.85 mm. Until it is told
//! to be a touchpad it plays a mouse, and it does not listen to that before somebody has read its
//! certificate. Nor does it report fingers or the button before each of the two was switched on.
//!
//! The keyboard has the report descriptor that it is given: a byte for the modifier keys, one with nothing
//! in it and six keys, without a number, and a byte for its lights, which has a register of its own.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// Its registers. Only the first is known to the tables of the firmware.
const DESCRIPTOR: u16 = 0x20;
const REPORT_DESCRIPTOR: u16 = 0x21;
const COMMAND: u16 = 0x22;
const DATA: u16 = 0x23;
const INPUT: u16 = 0x24;
/// Where the lights of a keyboard are written to.
const OUTPUT: u16 = 0x25;

/// The numbers of its reports: the fingers, what kind of pad it is, whether it is a mouse or a
/// touchpad, the two switches, the mouse, and the certificate.
const FINGERS: u8 = 1;
const KIND: u8 = 2;
const MODE: u8 = 3;
const SWITCHES: u8 = 4;
const MOUSE: u8 = 5;
const CERTIFICATE: u8 = 8;
/// The two switches.
const REPORTS_FINGERS: u8 = 1 << 0;
const REPORTS_BUTTON: u8 = 1 << 1;

/// So many fingers fit in one of its reports.
const MOST_FINGERS: usize = 3;
/// The longest of its reports, with its length, and that of a keyboard.
const LONGEST: u16 = 22;
const LONGEST_OF_KEYS: u16 = 10;
/// What a keyboard is sent, with its length.
const LIGHTS_BYTES: u16 = 3;
/// The size of the surface in hundredths of a millimetre, and the highest number for a place on it.
const SIZE: (u32, u32) = (10_160, 6_985);
const MOST: u32 = 4_095;
const MODE_TOUCHPAD: u8 = 3;
/// So many reports wait in it. When there are more the oldest are lost.
const MOST_WAITING: usize = 8;

/// What a device does that it should not, or need not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Habits {
    /// It is not there.
    pub is_missing: bool,
    /// So many times it does not answer to its address, because it has slept.
    pub sleeps: usize,
    /// The same each time it was reset.
    pub is_busy: usize,
    /// It does not take the byte with this number, whatever is written.
    pub refuses: Option<usize>,
    /// The version of the protocol that it says it knows.
    pub version: u16,
    /// How long it says that its descriptor is, and its report descriptor.
    pub descriptor_bytes: u16,
    pub report_descriptor_bytes: Option<u16>,
    /// What it answers when there is no news.
    pub no_news: u8,
    /// It does not say that it has begun anew.
    pub forgets_reset: bool,
    /// So many times after it was reset it answers that there is no news, because it is still at it. It does
    /// not know its report descriptor then.
    pub is_slow: usize,
    /// So many times its report descriptor comes with a byte that is another one.
    pub garbles: usize,
    /// It does not listen to its address when it is asked for a report and has none.
    pub is_deaf: bool,
    /// So many times it answers with bytes that make no sense when it is asked for a report.
    pub rubbish: usize,
}

impl Default for Habits {
    fn default() -> Self {
        Self {
            is_missing: false,
            sleeps: 0,
            is_busy: 0,
            refuses: None,
            version: 0x0100,
            descriptor_bytes: 30,
            report_descriptor_bytes: None,
            no_news: 0,
            forgets_reset: false,
            is_slow: 0,
            garbles: 0,
            is_deaf: false,
            rubbish: 0,
        }
    }
}

/// The hand on the pad: fingers side by side, where the first of them is in hundredths of a
/// millimetre, and whether they press the pad down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hand {
    pub fingers: usize,
    pub at: (u32, u32),
    pub is_pressed: bool,
}

impl Hand {
    /// How far the fingers are apart.
    const APART: u32 = 1_500;

    fn finger(&self, number: usize) -> (u32, u32) {
        (self.at.0 + Self::APART * number as u32, self.at.1)
    }
}

/// What is kept about the keys of a keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Keys {
    modifiers: u8,
    /// The only key that can be down beside them; zero if none is.
    key: u8,
    /// What it was told to show.
    lights: Option<u8>,
}

pub struct Pad {
    address: u16,
    report_descriptor: &'static [u8],
    /// It is a keyboard, and no touchpad.
    keys: Option<Keys>,
    pub habits: Habits,
    /// It has no power at the moment.
    pub is_dark: bool,
    is_on: bool,
    mode: u8,
    switches: u8,
    has_shown_certificate: bool,
    /// What it has to say, with the lengths.
    waiting: VecDeque<Vec<u8>>,
    /// The transfer that is under way: what was written, and what it answers.
    written: Vec<u8>,
    answer: Option<vec::IntoIter<u8>>,
    /// The hand as it was when the pad looked last.
    hand: Hand,
    /// What was written to it and makes no sense.
    pub confused: usize,
    /// It is still beginning anew, for so many questions.
    begins: usize,
}

impl Pad {
    pub fn new(address: u16, report_descriptor: &'static [u8]) -> Self {
        Self {
            address,
            report_descriptor,
            keys: None,
            habits: Habits::default(),
            is_dark: false,
            is_on: false,
            mode: 0,
            switches: 0,
            has_shown_certificate: false,
            waiting: VecDeque::new(),
            written: Vec::new(),
            answer: None,
            hand: Hand::default(),
            confused: 0,
            begins: 0,
        }
    }

    /// A keyboard.
    pub fn keyboard(address: u16, report_descriptor: &'static [u8]) -> Self {
        Self { keys: Some(Keys::default()), ..Self::new(address, report_descriptor) }
    }

    pub fn with(mut self, habits: Habits) -> Self {
        self.habits = habits;
        self
    }

    /// The lights that a keyboard was told to show.
    pub fn lights(&self) -> Option<u8> {
        self.keys?.lights
    }

    /// Somebody holds these modifier keys of a keyboard down and this key, or none if it is zero.
    pub fn press(&mut self, modifiers: u8, key: u8) {
        let Some(keys) = &mut self.keys else {
            return;
        };
        if (keys.modifiers, keys.key) != (modifiers, key) && self.is_on {
            (keys.modifiers, keys.key) = (modifiers, key);
            self.say(&[modifiers, 0, key, 0, 0, 0, 0, 0]);
        }
    }

    /// Whether it pulls its line, because it has something to say.
    pub fn pulls(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Whether it says where the fingers are.
    pub fn is_touchpad(&self) -> bool {
        self.mode == MODE_TOUCHPAD
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// The pad looks where the fingers are, which it does about a hundred times a second.
    /// `scan` is its own clock, in tenths of a millisecond.
    pub fn look(&mut self, hand: Hand, scan: u16) {
        let before = core::mem::replace(&mut self.hand, hand);
        if !self.is_on || self.keys.is_some() || (hand.fingers == 0 && before == hand) {
            return;
        }
        let report = if self.is_touchpad() { self.fingers(before, hand, scan) } else { mouse(before, hand) };
        self.say(&report);
    }

    fn fingers(&self, before: Hand, now: Hand, scan: u16) -> Vec<u8> {
        let mut report = vec![FINGERS];
        let most = if self.switches & REPORTS_FINGERS != 0 { MOST_FINGERS } else { 0 };
        let count = before.fingers.max(now.fingers).min(most);
        for number in 0..MOST_FINGERS {
            // One that is lifted is said once more, where it was.
            let (is_down, (x, y)) = if number < now.fingers { (true, now.finger(number)) } else { (false, before.finger(number)) };
            if number >= count {
                report.extend([0; 5]);
                continue;
            }
            let steps = |at: u32, size: u32| (at.min(size) * MOST / size) as u16;
            report.push(1 | u8::from(is_down) << 1 | (number as u8) << 2);
            report.extend(steps(x, SIZE.0).to_le_bytes());
            report.extend(steps(y, SIZE.1).to_le_bytes());
        }
        report.extend(scan.to_le_bytes());
        report.push(count as u8);
        report.push((now.is_pressed && self.switches & REPORTS_BUTTON != 0).into());
        report
    }

    fn say(&mut self, report: &[u8]) {
        if self.waiting.len() == MOST_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(with_length(report));
    }

    /// Somebody says this address, at the beginning of a transfer or in the middle of one.
    /// Returns whether the device answers to it.
    pub(super) fn is_called(&mut self, address: u16, is_read: bool, is_new: bool) -> bool {
        if address != self.address || self.habits.is_missing || self.is_dark {
            return false;
        }
        if is_new {
            // The last transfer may never have come to its end.
            self.written.clear();
            self.answer = None;
            if self.habits.sleeps > 0 {
                self.habits.sleeps -= 1;
                return false;
            }
        }
        // Whoever has written nothing wants a report. One that talks nonsense has something to say.
        if self.habits.is_deaf && is_read && self.written.is_empty() && self.waiting.is_empty() && self.habits.rubbish == 0 {
            return false;
        }
        if is_read {
            self.answer = Some(self.answer().into_iter());
        }
        true
    }

    /// Takes a byte. Returns whether it does.
    pub(super) fn write(&mut self, byte: u8) -> bool {
        self.written.push(byte);
        self.habits.refuses.is_none_or(|refused| self.written.len() <= refused)
    }

    /// Says a byte. Behind the end of what it has to say there are zeros.
    pub(super) fn read(&mut self) -> u8 {
        self.answer.as_mut().and_then(Iterator::next).unwrap_or(0)
    }

    /// The bus is free again. What was written counts from now on.
    pub(super) fn end(&mut self) {
        let written = core::mem::take(&mut self.written);
        if self.answer.take().is_none() && self.habits.refuses.is_none_or(|refused| written.len() <= refused) && !self.obey(&written) {
            self.confused += 1;
        }
    }

    fn answer(&mut self) -> Vec<u8> {
        const COMMAND_BYTES: [u8; 2] = COMMAND.to_le_bytes();
        const DATA_BYTES: [u8; 2] = DATA.to_le_bytes();
        let no_news = vec![self.habits.no_news; self.longest().into()];
        if self.begins > 0 {
            self.begins -= 1;
            return vec![0];
        }
        match *self.written {
            [] if self.habits.rubbish > 0 => {
                self.habits.rubbish -= 1;
                vec![0x5A; LONGEST.into()]
            }
            [] => self.waiting.pop_front().unwrap_or(no_news),
            [low, high] if u16::from_le_bytes([low, high]) == DESCRIPTOR => self.descriptor(),
            [low, high] if u16::from_le_bytes([low, high]) == REPORT_DESCRIPTOR => {
                let mut descriptor = self.report_descriptor.to_vec();
                if self.habits.garbles > 0
                    && let Some(last) = descriptor.last_mut()
                {
                    self.habits.garbles -= 1;
                    // It is the beginning of an item that has data now.
                    *last |= 1;
                }
                descriptor
            }
            // For a feature report the command has a three, and for asking a two.
            [a, b, about, 2, c, d] if [a, b] == COMMAND_BYTES && [c, d] == DATA_BYTES && about >> 4 == 3 => match self.feature(about & 0x0F) {
                Some(report) => with_length(&report),
                None => no_news,
            },
            _ => {
                self.confused += 1;
                no_news
            }
        }
    }

    /// The longest of its reports, with its length.
    fn longest(&self) -> u16 {
        if self.keys.is_some() { LONGEST_OF_KEYS } else { LONGEST }
    }

    fn descriptor(&self) -> Vec<u8> {
        let length = self.report_descriptor.len() as u16;
        // A touchpad has nothing that it could be sent but features.
        let (output, output_bytes) = if self.keys.is_some() { (OUTPUT, LIGHTS_BYTES) } else { (0, 0) };
        let words = [
            self.habits.descriptor_bytes,
            self.habits.version,
            self.habits.report_descriptor_bytes.unwrap_or(length),
            REPORT_DESCRIPTOR,
            INPUT,
            self.longest(),
            output,
            output_bytes,
            COMMAND,
            DATA,
            // The maker, the product and its version: of nobody.
            0xFFF1,
            0x0001,
            0x0100,
            0,
            0,
        ];
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    fn feature(&mut self, number: u8) -> Option<Vec<u8>> {
        if self.keys.is_some() {
            return None;
        }
        Some(match number {
            // Three fingers, and the whole pad gives way.
            KIND => vec![KIND, MOST_FINGERS as u8],
            MODE => vec![MODE, self.mode],
            SWITCHES => vec![SWITCHES, self.switches],
            CERTIFICATE => {
                self.has_shown_certificate = true;
                let mut report = vec![0xC5; 257];
                report[0] = CERTIFICATE;
                report
            }
            _ => return None,
        })
    }

    /// Does what was written. Returns whether it made sense.
    fn obey(&mut self, written: &[u8]) -> bool {
        let Some((register, rest)) = written.split_first_chunk() else {
            return false;
        };
        if let (OUTPUT, Some(keys), &[length, 0, lights]) = (u16::from_le_bytes(*register), &mut self.keys, rest)
            && u16::from(length) == LIGHTS_BYTES
        {
            keys.lights = Some(lights);
            return true;
        }
        if u16::from_le_bytes(*register) != COMMAND {
            return false;
        }
        match *rest {
            [0, 1] => self.reset(),
            [power @ (0 | 1), 8] => self.is_on = power == 0,
            [about, 3, a, b, c, d, ref report @ ..] => {
                let length = usize::from(u16::from_le_bytes([c, d]));
                let is_right = u16::from_le_bytes([a, b]) == DATA && length == report.len() + 2;
                return match *report {
                    [number, value] if is_right && about == 0x30 | number => self.set(number, value),
                    _ => false,
                };
            }
            _ => return false,
        }
        true
    }

    fn set(&mut self, number: u8, value: u8) -> bool {
        match number {
            _ if self.keys.is_some() => return false,
            MODE if self.has_shown_certificate => self.mode = value,
            MODE => {}
            SWITCHES => self.switches = value,
            _ => return false,
        }
        true
    }

    /// Begins anew, because it was told to or by itself.
    pub fn reset(&mut self) {
        let fresh = Self::new(self.address, self.report_descriptor);
        let habits = Habits { sleeps: self.habits.is_busy, ..self.habits };
        let keys = self.keys.map(|_| Keys::default());
        *self = Self { habits, keys, is_on: true, is_dark: self.is_dark, confused: self.confused, begins: habits.is_slow, ..fresh };
        if !habits.forgets_reset {
            // An empty report: not even the two bytes of its length are counted.
            self.waiting.push_back(vec![0; 2]);
        }
    }
}

/// The report of the mouse that the pad plays: ten steps for each millimetre.
fn mouse(before: Hand, now: Hand) -> Vec<u8> {
    let is_moved = before.fingers > 0 && now.fingers > 0;
    let moved = |before: u32, now: u32| if is_moved { (now as i32 - before as i32) / 10 } else { 0 };
    let mut report = vec![MOUSE, now.is_pressed.into()];
    report.extend((moved(before.at.0, now.at.0) as i16).to_le_bytes());
    report.extend((moved(before.at.1, now.at.1) as i16).to_le_bytes());
    report
}

fn with_length(report: &[u8]) -> Vec<u8> {
    let mut whole = (report.len() as u16 + 2).to_le_bytes().to_vec();
    whole.extend(report);
    whole
}
