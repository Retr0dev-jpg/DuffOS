//! A touchpad of the precision kind, as laptops have them since about 2015: it
//! says where up to five fingers are and leaves it to the system what that
//! means. It is a surface of 105 by 65 mm that gives way as a whole when it is
//! pressed. How such a pad describes itself and how it is set up stands in
//! Microsoft's description of them ("Windows Precision Touchpad Device").
//!
//! Until it is told otherwise it plays a mouse, for systems that know nothing
//! of touchpads: the first finger moves the pointer, and pressing the pad is the
//! left button. That is all the mouse can do.
//!
//! **It is a strict one.** Makers do not agree on what a pad does before all of
//! it was set up, so this one does the least: it stays a mouse if it is told to
//! be a touchpad before its certificate was read, and it reports neither
//! fingers nor the button before each of the two was switched on. A driver that
//! leaves something out does not get away with it here.

use std::time::Instant;

use crate::Result;

use super::descriptors::{Answer, Descriptors, Setup};
use super::{Device, Timetable};

pub const NAME: &str = "touchpad";
const PRODUCT: u16 = 2;

/// The numbers of its reports: the fingers, what kind of pad it is, whether it is
/// a mouse or a touchpad, the two switches, the certificate, and the mouse.
const FINGERS: u8 = 1;
const KIND: u8 = 2;
const MODE: u8 = 3;
const SWITCHES: u8 = 4;
const CERTIFICATE: u8 = 5;
const MOUSE: u8 = 6;

/// So many fingers it can follow.
const MOST_FINGERS: usize = 5;
/// The size of the surface in millimetres, and how many steps a millimetre has.
const SIZE: (f64, f64) = (105.0, 65.0);
const STEPS: f64 = 40.0;
/// As a mouse it moves the pointer by ten for each millimetre.
const STEPS_OF_MOUSE: i32 = 4;

/// The mode of a touchpad. It begins as a mouse, which is zero.
const MODE_TOUCHPAD: u8 = 3;
/// The bits of the two switches.
const REPORTS_FINGERS: u8 = 1 << 0;
const REPORTS_BUTTON: u8 = 1 << 1;
/// How long the certificate is.
const CERTIFICATE_BYTES: usize = 256;

/// So often the pad looks where the fingers are, in milliseconds.
const FRAME_MS: u64 = 8;
/// How long a finger touches that taps, and how far the fingers of a hand are
/// apart, in millimetres.
const TAP_MS: u64 = 64;
const APART: f64 = 18.0;
/// A finger stays for this long at most: the machine has ten seconds to take the
/// reports of a step.
const LONGEST_MS: u64 = 5000;

/// One finger in the report. Before it stands that the page is that of the
/// digitizers.
#[rustfmt::skip]
const FINGER: &[u8] = &[
    0x05, 0x0D,       //   Usage Page (Digitizer)
    0x09, 0x22,       //   Usage (Finger)
    0xA1, 0x02,       //   Collection (Logical)
    0x15, 0x00,       //     Logical Minimum (0)
    0x25, 0x01,       //     Logical Maximum (1)
    0x09, 0x47,       //     Usage (Confidence)
    0x09, 0x42,       //     Usage (Tip Switch)
    0x75, 0x01,       //     Report Size (1)
    0x95, 0x02,       //     Report Count (2)
    0x81, 0x02,       //     Input (Data, Variable, Absolute)
    0x25, 0x07,       //     Logical Maximum (7)
    0x09, 0x51,       //     Usage (Contact Identifier)
    0x75, 0x03,       //     Report Size (3)
    0x95, 0x01,       //     Report Count (1)
    0x81, 0x02,       //     Input (Data, Variable, Absolute)
    0x81, 0x03,       //     Input (Constant, Variable, Absolute)
    0x05, 0x01,       //     Usage Page (Generic Desktop)
    0x75, 0x10,       //     Report Size (16)
    0x55, 0x0E,       //     Unit Exponent (-2)
    0x65, 0x11,       //     Unit (Centimetre)
    0x35, 0x00,       //     Physical Minimum (0)
    0x26, 0x68, 0x10, //     Logical Maximum (4200)
    0x46, 0x1A, 0x04, //     Physical Maximum (1050)
    0x09, 0x30,       //     Usage (X)
    0x81, 0x02,       //     Input (Data, Variable, Absolute)
    0x26, 0x28, 0x0A, //     Logical Maximum (2600)
    0x46, 0x8A, 0x02, //     Physical Maximum (650)
    0x09, 0x31,       //     Usage (Y)
    0x81, 0x02,       //     Input (Data, Variable, Absolute)
    0x45, 0x00,       //     Physical Maximum (0)
    0x65, 0x00,       //     Unit (None)
    0x55, 0x00,       //     Unit Exponent (0)
    0xC0,             //   End Collection
];

/// What stands before the fingers and behind them.
#[rustfmt::skip]
const BEFORE_THE_FINGERS: &[u8] = &[
    0x05, 0x0D,       // Usage Page (Digitizer)
    0x09, 0x05,       // Usage (Touch Pad)
    0xA1, 0x01,       // Collection (Application)
    0x85, FINGERS,    //   Report ID
];
#[rustfmt::skip]
const BEHIND_THE_FINGERS: &[u8] = &[
    0x05, 0x0D,       //   Usage Page (Digitizer)
    0x09, 0x56,       //   Usage (Scan Time)
    0x27, 0xFF, 0xFF, 0x00, 0x00, // Logical Maximum (65535)
    0x47, 0xFF, 0xFF, 0x00, 0x00, // Physical Maximum (65535)
    0x55, 0x0C,       //   Unit Exponent (-4)
    0x66, 0x01, 0x10, //   Unit (Second)
    0x75, 0x10,       //   Report Size (16)
    0x95, 0x01,       //   Report Count (1)
    0x81, 0x02,       //   Input (Data, Variable, Absolute)
    0x45, 0x00,       //   Physical Maximum (0)
    0x65, 0x00,       //   Unit (None)
    0x55, 0x00,       //   Unit Exponent (0)
    0x09, 0x54,       //   Usage (Contact Count)
    0x25, 0x05,       //   Logical Maximum (5)
    0x75, 0x08,       //   Report Size (8)
    0x81, 0x02,       //   Input (Data, Variable, Absolute)
    0x05, 0x09,       //   Usage Page (Button)
    0x09, 0x01,       //   Usage (Button 1)
    0x25, 0x01,       //   Logical Maximum (1)
    0x75, 0x01,       //   Report Size (1)
    0x81, 0x02,       //   Input (Data, Variable, Absolute)
    0x95, 0x07,       //   Report Count (7)
    0x81, 0x03,       //   Input (Constant, Variable, Absolute)
    0x05, 0x0D,       //   Usage Page (Digitizer)
    0x85, KIND,       //   Report ID
    0x09, 0x55,       //   Usage (Contact Count Maximum)
    0x09, 0x59,       //   Usage (Pad Type)
    0x25, 0x0F,       //   Logical Maximum (15)
    0x75, 0x04,       //   Report Size (4)
    0x95, 0x02,       //   Report Count (2)
    0xB1, 0x02,       //   Feature (Data, Variable, Absolute)
    0x06, 0x00, 0xFF, //   Usage Page (0xFF00)
    0x85, CERTIFICATE, //  Report ID
    0x09, 0xC5,       //   Usage (0xC5)
    0x26, 0xFF, 0x00, //   Logical Maximum (255)
    0x75, 0x08,       //   Report Size (8)
    0x96, 0x00, 0x01, //   Report Count (256)
    0xB1, 0x02,       //   Feature (Data, Variable, Absolute)
    0xC0,             // End Collection
    0x05, 0x0D,       // Usage Page (Digitizer)
    0x09, 0x0E,       // Usage (Device Configuration)
    0xA1, 0x01,       // Collection (Application)
    0x85, MODE,       //   Report ID
    0x09, 0x22,       //   Usage (Finger)
    0xA1, 0x02,       //   Collection (Logical)
    0x09, 0x52,       //     Usage (Input Mode)
    0x25, 0x0A,       //     Logical Maximum (10)
    0x75, 0x08,       //     Report Size (8)
    0x95, 0x01,       //     Report Count (1)
    0xB1, 0x02,       //     Feature (Data, Variable, Absolute)
    0xC0,             //   End Collection
    0x85, SWITCHES,   //   Report ID
    0x09, 0x22,       //   Usage (Finger)
    0xA1, 0x00,       //   Collection (Physical)
    0x09, 0x57,       //     Usage (Surface Switch)
    0x09, 0x58,       //     Usage (Button Switch)
    0x25, 0x01,       //     Logical Maximum (1)
    0x75, 0x01,       //     Report Size (1)
    0x95, 0x02,       //     Report Count (2)
    0xB1, 0x02,       //     Feature (Data, Variable, Absolute)
    0x95, 0x06,       //     Report Count (6)
    0xB1, 0x03,       //     Feature (Constant, Variable, Absolute)
    0xC0,             //   End Collection
    0xC0,             // End Collection
    0x05, 0x01,       // Usage Page (Generic Desktop)
    0x09, 0x02,       // Usage (Mouse)
    0xA1, 0x01,       // Collection (Application)
    0x85, MOUSE,      //   Report ID
    0x09, 0x01,       //   Usage (Pointer)
    0xA1, 0x00,       //   Collection (Physical)
    0x05, 0x09,       //     Usage Page (Button)
    0x19, 0x01,       //     Usage Minimum (1)
    0x29, 0x02,       //     Usage Maximum (2)
    0x25, 0x01,       //     Logical Maximum (1)
    0x75, 0x01,       //     Report Size (1)
    0x95, 0x02,       //     Report Count (2)
    0x81, 0x02,       //     Input (Data, Variable, Absolute)
    0x95, 0x06,       //     Report Count (6)
    0x81, 0x03,       //     Input (Constant, Variable, Absolute)
    0x05, 0x01,       //     Usage Page (Generic Desktop)
    0x09, 0x30,       //     Usage (X)
    0x09, 0x31,       //     Usage (Y)
    0x16, 0x01, 0x80, //     Logical Minimum (-32767)
    0x26, 0xFF, 0x7F, //     Logical Maximum (32767)
    0x75, 0x10,       //     Report Size (16)
    0x95, 0x02,       //     Report Count (2)
    0x81, 0x06,       //     Input (Data, Variable, Relative)
    0xC0,             //   End Collection
    0xC0,             // End Collection
];

/// A finger where the pad sees it, in its steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Finger {
    at: (u16, u16),
    /// Whether it touches. A finger that was lifted is there once more, at the
    /// place it left.
    touches: bool,
}

/// What the pad sees when it looks.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Frame {
    fingers: Vec<Finger>,
    /// Whether the pad is pressed.
    pressed: bool,
}

/// The way of a finger, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Way {
    from: (f64, f64),
    to: (f64, f64),
}

/// What a hand does on the pad: some fingers come down together, move, and go.
#[derive(Debug, Clone, PartialEq)]
struct Gesture {
    ways: Vec<Way>,
    ms: u64,
    pressed: bool,
}

impl Gesture {
    /// Reads `touch <x>,<y> [to <x>,<y>] [and ...] in <ms> [pressed]` and
    /// `tap [<fingers>]`.
    fn parse(words: &[String]) -> Result<Self> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words[..] {
            ["tap"] => Self::tap(1),
            ["tap", fingers] => Self::tap(fingers.parse().map_err(|_| format!("tap: {fingers:?} is no number of fingers"))?),
            ["touch", ref ways @ .., "in", ms] => Self::touch(ways, ms, false),
            ["touch", ref ways @ .., "in", ms, "pressed"] => Self::touch(ways, ms, true),
            _ => Err(format!("a {NAME} does not know what to do with: {}", words.join(" ")).into()),
        }
    }

    /// Fingers side by side in the middle of the pad.
    fn tap(fingers: usize) -> Result<Self> {
        check_number(fingers)?;
        let left = (SIZE.0 - APART * (fingers - 1) as f64) / 2.0;
        let place = |finger| (left + APART * finger as f64, SIZE.1 / 2.0);
        let ways = (0..fingers).map(|finger| Way { from: place(finger), to: place(finger) }).collect();
        Ok(Self { ways, ms: TAP_MS, pressed: false })
    }

    fn touch(ways: &[&str], ms: &str, pressed: bool) -> Result<Self> {
        let ways: Vec<Way> = ways
            .split(|word| *word == "and")
            .map(|way| match *way {
                [from] => Ok(Way { from: place(from)?, to: place(from)? }),
                [from, "to", to] => Ok(Way { from: place(from)?, to: place(to)? }),
                _ => Err(format!("touch: {:?} is not the way of a finger (20,30 to 40,30)", way.join(" ")).into()),
            })
            .collect::<Result<_>>()?;
        check_number(ways.len())?;
        let ms = ms.parse().ok().filter(|ms| *ms <= LONGEST_MS);
        let ms = ms.ok_or_else(|| format!("touch: a finger stays for 0 to {LONGEST_MS} milliseconds"))?;
        Ok(Self { ways, ms, pressed })
    }

    /// What the pad sees of it, one look after the other. A finger is there
    /// before it presses, and presses before it moves; and the last look has the
    /// fingers lifted.
    fn frames(&self) -> Vec<Frame> {
        let steps = (self.ms / FRAME_MS).max(1);
        let look = |step: u64, touches: bool, pressed: bool| {
            let share = step as f64 / steps as f64;
            let at = |from: f64, to: f64| ((from + (to - from) * share) * STEPS).round() as u16;
            let finger = |way: &Way| Finger { at: (at(way.from.0, way.to.0), at(way.from.1, way.to.1)), touches };
            Frame { fingers: self.ways.iter().map(finger).collect(), pressed }
        };
        let mut frames = vec![look(0, true, false)];
        if self.pressed {
            frames.push(look(0, true, true));
        }
        frames.extend((1..=steps).map(|step| look(step, true, self.pressed)));
        if self.pressed {
            frames.push(look(steps, true, false));
        }
        frames.push(look(steps, false, false));
        frames
    }
}

fn check_number(fingers: usize) -> Result<()> {
    if (1..=MOST_FINGERS).contains(&fingers) {
        Ok(())
    } else {
        Err(format!("the {NAME} can follow 1 to {MOST_FINGERS} fingers, not {fingers}").into())
    }
}

/// Reads a place on the pad in millimetres, `40.5,30`, counted from its upper
/// left corner.
fn place(text: &str) -> Result<(f64, f64)> {
    let numbers = text.split_once(',').and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)));
    numbers
        .filter(|(x, y)| (0.0..=SIZE.0).contains(x) && (0.0..=SIZE.1).contains(y))
        .ok_or_else(|| format!("{text:?} is no place on a {NAME} of {} by {} mm (40.5,30)", SIZE.0, SIZE.1).into())
}

pub struct Touchpad {
    descriptors: Descriptors,
    mode: u8,
    switches: u8,
    /// Whether the certificate was read since the pad was reset.
    certified: bool,
    /// What the pad is going to see.
    frames: Timetable<Frame>,
    /// Since when it counts the time.
    started: Instant,
    /// For the mouse: where the first finger was, and whether the button was
    /// down.
    before: (Option<(u16, u16)>, bool),
}

impl Touchpad {
    pub fn new() -> Self {
        let report = [BEFORE_THE_FINGERS, &FINGER.repeat(MOST_FINGERS), BEHIND_THE_FINGERS].concat();
        Self {
            descriptors: Descriptors::of_input_device(PRODUCT, "Lab Touchpad", report),
            mode: 0,
            switches: 0,
            certified: false,
            frames: Timetable::new(),
            started: Instant::now(),
            before: (None, false),
        }
    }

    /// The report with the fingers, as far as it is switched on.
    fn as_touchpad(&self, frame: &Frame, now: Instant) -> Option<Vec<u8>> {
        if self.switches & (REPORTS_FINGERS | REPORTS_BUTTON) == 0 {
            return None;
        }
        let fingers = if self.switches & REPORTS_FINGERS != 0 { frame.fingers.as_slice() } else { &[] };
        let mut report = vec![FINGERS];
        for index in 0..MOST_FINGERS {
            let Some(finger) = fingers.get(index) else {
                report.extend([0; 5]);
                continue;
            };
            // The pad is sure that it is a finger and no palm.
            report.push(1 | u8::from(finger.touches) << 1 | (index as u8) << 2);
            report.extend(finger.at.0.to_le_bytes());
            report.extend(finger.at.1.to_le_bytes());
        }
        // The time in tenths of a millisecond, which begins again every 6.5 s.
        let time = (now.saturating_duration_since(self.started).as_micros() / 100) as u16;
        report.extend(time.to_le_bytes());
        report.push(fingers.len() as u8);
        report.push(u8::from(frame.pressed && self.switches & REPORTS_BUTTON != 0));
        Some(report)
    }

    /// The report of the mouse, if there is something to say.
    fn as_mouse(&mut self, frame: &Frame) -> Option<Vec<u8>> {
        let at = frame.fingers.first().filter(|finger| finger.touches).map(|finger| finger.at);
        let (before, was_pressed) = std::mem::replace(&mut self.before, (at, frame.pressed));
        let step = |at: u16| i32::from(at) / STEPS_OF_MOUSE;
        // Both places are on the pad, so the way is a few hundred steps at most.
        let way = |from: u16, to: u16| (step(to) - step(from)) as i16;
        let (dx, dy) = match (before, at) {
            (Some(before), Some(at)) => (way(before.0, at.0), way(before.1, at.1)),
            _ => (0, 0),
        };
        if (dx, dy) == (0, 0) && was_pressed == frame.pressed {
            return None;
        }
        let ([x0, x1], [y0, y1]) = (dx.to_le_bytes(), dy.to_le_bytes());
        Some(vec![MOUSE, u8::from(frame.pressed), x0, x1, y0, y1])
    }
}

/// The certificate a maker gets from Microsoft for a pad that was tested. This
/// one was not, and the bytes prove nothing.
fn certificate() -> Vec<u8> {
    (0..=u8::MAX).map(|byte| byte ^ 0x5A).take(CERTIFICATE_BYTES).collect()
}

impl Device for Touchpad {
    fn descriptors(&self) -> &Descriptors {
        &self.descriptors
    }

    fn plug(&mut self, words: &[String]) -> Result<()> {
        if let Some(word) = words.first() {
            return Err(format!("{NAME} is plugged in as it is, not {word:?}").into());
        }
        self.frames.clear();
        self.before = (None, false);
        self.reset();
        Ok(())
    }

    fn reset(&mut self) {
        (self.mode, self.switches, self.certified) = (0, 0, false);
    }

    fn control(&mut self, setup: Setup, data: &[u8], said: &mut Vec<String>) -> Answer {
        // The third part of the number is what kind of report it is: a feature.
        let [report, kind] = setup.value.to_le_bytes();
        if kind != 3 {
            return Answer::Stall;
        }
        match (setup.what(), report, data) {
            // GET_REPORT.
            ((0xA1, 0x01), _, _) => {
                let mut bytes = vec![report];
                match report {
                    // Five fingers, and a pad that gives way as a whole.
                    KIND => bytes.push(MOST_FINGERS as u8),
                    MODE => bytes.push(self.mode),
                    SWITCHES => bytes.push(self.switches),
                    CERTIFICATE => {
                        self.certified = true;
                        said.push("its certificate was read".into());
                        bytes.extend(certificate());
                    }
                    _ => return Answer::Stall,
                }
                bytes.truncate(setup.length.into());
                Answer::Data(bytes)
            }
            // SET_REPORT.
            ((0x21, 0x09), MODE, &[MODE, MODE_TOUCHPAD]) if !self.certified => {
                said.push("is to be a touchpad, and stays a mouse: its certificate was not read".into());
                Answer::DONE
            }
            ((0x21, 0x09), MODE, &[MODE, mode @ (0 | MODE_TOUCHPAD)]) => {
                self.mode = mode;
                said.push(format!("is a {} from now on", if mode == 0 { "mouse" } else { "touchpad" }));
                Answer::DONE
            }
            ((0x21, 0x09), SWITCHES, &[SWITCHES, switches]) => {
                self.switches = switches;
                let on = |switch| if switches & switch != 0 { "yes" } else { "no" };
                said.push(format!("reports fingers: {}, the button: {}", on(REPORTS_FINGERS), on(REPORTS_BUTTON)));
                Answer::DONE
            }
            _ => Answer::Stall,
        }
    }

    fn order(&mut self, words: &[String]) -> Result<()> {
        for frame in Gesture::parse(words)?.frames() {
            self.frames.push(FRAME_MS, frame);
        }
        Ok(())
    }

    fn report(&mut self, now: Instant) -> Option<Vec<u8>> {
        while let Some(frame) = self.frames.next(now) {
            let report = if self.mode == MODE_TOUCHPAD { self.as_touchpad(&frame, now) } else { self.as_mouse(&frame) };
            if report.is_some() {
                return report;
            }
        }
        None
    }

    fn is_at_rest(&self) -> bool {
        self.frames.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use duffos_hid::{ContactMap, FieldKind, Motion, Place, PointerReader, Role, parse, roles};

    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// The reports of a step, with the milliseconds after which they go.
    fn reports(pad: &mut Touchpad, step: &str) -> Vec<(u64, Vec<u8>)> {
        pad.order(&words(step)).unwrap();
        let start = pad.started;
        pad.frames.last = None;
        let mut sent = Vec::new();
        for ms in 0.. {
            while let Some(report) = pad.report(start + Duration::from_millis(ms)) {
                sent.push((ms, report));
            }
            if pad.is_at_rest() {
                break;
            }
        }
        sent
    }

    fn control(pad: &mut Touchpad, request: (u8, u8), report: u8, data: &[u8]) -> (Answer, Vec<String>) {
        let mut said = Vec::new();
        let setup = Setup { request_type: request.0, request: request.1, value: 0x0300 | u16::from(report), index: 0, length: 257 };
        (pad.control(setup, data, &mut said), said)
    }

    /// Sets the pad up as a driver has to.
    fn set_up(pad: &mut Touchpad) {
        control(pad, (0xA1, 1), CERTIFICATE, &[]);
        control(pad, (0x21, 9), MODE, &[MODE, MODE_TOUCHPAD]);
        control(pad, (0x21, 9), SWITCHES, &[SWITCHES, 0b11]);
    }

    /// What DuffOS makes of its descriptor: the mouse, and the pad.
    fn readers(pad: &Touchpad) -> (PointerReader, ContactMap) {
        let descriptor = parse(pad.descriptors.report.as_ref().unwrap()).unwrap();
        assert_eq!(descriptor.report(FieldKind::Feature, CERTIFICATE).unwrap().bytes(), 1 + CERTIFICATE_BYTES);
        let Ok([Role::Mouse(mouse), Role::Touchpad(contacts)]) = <[Role; 2]>::try_from(roles(&descriptor)) else {
            panic!("it is something else");
        };
        (PointerReader::new(mouse), contacts)
    }

    #[test]
    fn the_system_knows_the_touchpad_by_its_descriptor() {
        let mut pad = Touchpad::new();
        let (_, contacts) = readers(&pad);
        assert_eq!((contacts.report, contacts.contacts.len()), (FINGERS, MOST_FINGERS));
        // In hundredths of a millimetre.
        assert_eq!(contacts.size(), Some((10500, 6500)));
        assert!(contacts.count.is_some() && contacts.scan_time.is_some());
        assert_eq!(contacts.buttons.map(|button| button.is_some()), [true, false, false]);
        let settings = contacts.settings;
        assert_eq!(settings.certificate, Some(CERTIFICATE));
        let (Answer::Data(kind), _) = control(&mut pad, (0xA1, 1), KIND, &[]) else { panic!() };
        let read = |place: Option<Place>| place.unwrap().read(&kind);
        assert_eq!((read(settings.most_contacts), read(settings.kind)), (Some(5), Some(0)));
        // What the system would send to set the pad up is what the pad takes.
        let mut mode = [MODE, 0];
        assert!(settings.input_mode.unwrap().write(&mut mode, 3));
        assert_eq!(mode, [MODE, MODE_TOUCHPAD]);
        let mut switches = [SWITCHES, 0];
        assert!(settings.surface_switch.unwrap().write(&mut switches, 1));
        assert_eq!(switches, [SWITCHES, REPORTS_FINGERS]);
        assert!(settings.button_switch.unwrap().write(&mut switches, 1));
        assert_eq!(switches, [SWITCHES, REPORTS_FINGERS | REPORTS_BUTTON]);
    }

    #[test]
    fn before_it_is_told_it_is_a_mouse() {
        let mut pad = Touchpad::new();
        let (mut mouse, _) = readers(&pad);
        let mut moved = |pad: &mut Touchpad, step: &str| {
            let changes = reports(pad, step).into_iter().map(|(_, report)| mouse.report(&report).unwrap());
            changes.fold((0, 0, Vec::new()), |(x, y, mut buttons), change| {
                let Motion::Relative { dx, dy } = change.motion else { panic!() };
                buttons.push(change.buttons);
                (x + dx, y + dy, buttons)
            })
        };
        let (x, y, buttons) = moved(&mut pad, "touch 40.0,30.0 to 60.0,25.0 in 200");
        assert_eq!((x, y), (200, -50));
        assert!(buttons.iter().all(|&buttons| buttons == 0));
        assert_eq!(moved(&mut pad, "touch 40,30 in 100 pressed"), (0, 0, vec![1, 0]));
        // A second finger changes nothing, nor does a tap.
        assert_eq!(moved(&mut pad, "touch 40,30 and 60,30 to 60,40 in 100"), (0, 0, vec![]));
        assert_eq!(moved(&mut pad, "tap 2"), (0, 0, vec![]));
    }

    #[test]
    fn as_a_touchpad_it_says_where_the_fingers_are() {
        let mut pad = Touchpad::new();
        let (_, contacts) = readers(&pad);
        set_up(&mut pad);
        let sent = reports(&mut pad, "touch 40.0,30.0 to 60.0,30.0 and 10,60 in 200");
        // 26 looks at the fingers, and one that they are gone, 8 ms apart.
        assert_eq!(sent.len(), 27);
        assert_eq!((sent[0].0, sent[26].0), (0, 208));
        let read = |report: &[u8], finger: usize| {
            let place = &contacts.contacts[finger];
            let read = |place: Place| place.read(report).unwrap();
            (read(place.tip), read(place.id.unwrap()), read(place.x), read(place.y))
        };
        for (_, report) in &sent {
            assert!(contacts.is_report(report));
            assert_eq!(contacts.count.unwrap().read(report), Some(2));
        }
        assert_eq!((read(&sent[0].1, 0), read(&sent[0].1, 1)), ((1, 0, 1600, 1200), (1, 1, 400, 2400)));
        assert_eq!(read(&sent[13].1, 0), (1, 0, 2016, 1200));
        assert_eq!(read(&sent[25].1, 0), (1, 0, 2400, 1200));
        assert_eq!((read(&sent[26].1, 0), read(&sent[26].1, 1)), ((0, 0, 2400, 1200), (0, 1, 400, 2400)));
        let time = |report: &[u8]| contacts.scan_time.unwrap().read(report).unwrap();
        assert_eq!(time(&sent[2].1) - time(&sent[1].1), 80);

        // The pad is pressed by a finger that is there already.
        let button = contacts.buttons[0].unwrap();
        let sent = reports(&mut pad, "touch 90,55 in 40 pressed");
        let pressed: Vec<Option<i64>> = sent.iter().map(|(_, report)| button.read(report)).collect();
        assert_eq!(pressed, [0, 1, 1, 1, 1, 1, 1, 0, 0].map(Some));
        // And it does not move before that, nor after letting go.
        let sent = reports(&mut pad, "touch 90,55 to 80,55 in 0 pressed");
        let places: Vec<i64> = sent.iter().map(|(_, report)| read(report, 0).2).collect();
        assert_eq!(places, [3600, 3600, 3200, 3200, 3200]);

        // Three fingers in the middle.
        let sent = reports(&mut pad, "tap 3");
        assert_eq!([0, 1, 2].map(|finger| read(&sent[0].1, finger).2), [1380, 2100, 2820]);
        assert!(sent.last().unwrap().0 < 100);
    }

    #[test]
    fn it_has_to_be_set_up_in_full() {
        let mut pad = Touchpad::new();
        let is_mouse = |pad: &mut Touchpad| reports(pad, "touch 10,10 to 20,20 in 50").iter().all(|(_, report)| report[0] == MOUSE);
        let touchpad = [MODE, MODE_TOUCHPAD];
        let (answer, said) = control(&mut pad, (0x21, 9), MODE, &touchpad);
        assert_eq!((answer, &said[..]), (Answer::DONE, &["is to be a touchpad, and stays a mouse: its certificate was not read".to_string()][..]));
        assert!(is_mouse(&mut pad));
        let (Answer::Data(certificate), said) = control(&mut pad, (0xA1, 1), CERTIFICATE, &[]) else { panic!() };
        assert_eq!((certificate.len(), &said[..]), (257, &["its certificate was read".to_string()][..]));
        assert_eq!(control(&mut pad, (0x21, 9), MODE, &touchpad).1, ["is a touchpad from now on"]);
        // Nothing is switched on yet.
        assert!(reports(&mut pad, "tap").is_empty());
        assert_eq!(control(&mut pad, (0x21, 9), SWITCHES, &[SWITCHES, 0b10]).1, ["reports fingers: no, the button: yes"]);
        let sent = reports(&mut pad, "touch 10,10 in 40 pressed");
        assert!(sent.iter().all(|(_, report)| report[1..26] == [0; 25] && report[28] == 0));
        assert!(sent.iter().any(|(_, report)| report[29] == 1));
        // After a reset of the port it is a mouse again.
        set_up(&mut pad);
        assert!(!is_mouse(&mut pad));
        pad.reset();
        assert!(is_mouse(&mut pad));
        for (request, report, data) in
            [((0x21, 9), MODE, &[MODE, 7][..]), ((0x21, 9), KIND, &[KIND, 1]), ((0xA1, 1), FINGERS, &[]), ((0x21, 0x0B), 0, &[])]
        {
            assert_eq!(control(&mut pad, request, report, data).0, Answer::Stall);
        }
    }

    #[test]
    fn what_a_hand_cannot_do_is_said() {
        for wrong in [
            "touch",
            "touch 10,10",
            "touch 10,10 in",
            "touch 10,10 in soon",
            "touch 10,10 in 5001",
            "touch 10,10 in 18446744073709551615",
            "touch 10 in 100",
            "touch 106,10 in 100",
            "touch 10,-1 in 100",
            "touch 10,10 to in 100",
            "touch 10,10 and in 100",
            "touch 10,10 20,20 in 100",
            "touch 1,1 and 2,2 and 3,3 and 4,4 and 5,5 and 6,6 in 100",
            "tap 0",
            "tap 6",
            "tap two",
            "key a",
        ] {
            assert!(Gesture::parse(&words(wrong)).is_err(), "{wrong:?}");
        }
    }
}
