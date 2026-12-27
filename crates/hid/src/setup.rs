//! How a touchpad is told to be one.
//!
//! Until then it plays a mouse, for systems that know nothing of touchpads. It is
//! told in feature reports, whose places the descriptor names ([`PadSettings`]);
//! what is asked and said in which order is the same on every bus, and how the
//! reports get there is up to the driver ([`Features`]).
//!
//! [`PadSettings`]: crate::PadSettings

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::contacts::ContactMap;
use crate::descriptor::{Descriptor, FieldKind};
use crate::frames::size_of;
use crate::place::Place;

/// The mode in which a touchpad says where the fingers are, and that of a touch screen.
const MODE_TOUCHPAD: u32 = 3;
const MODE_TOUCH_SCREEN: u32 = 2;

/// The way to the feature reports of a device.
pub trait Features {
    type Error;

    /// Asks for the report with this number, which is zero if the reports have
    /// none. Returns how many bytes of `report` were filled; the first is the number,
    /// if there is one.
    fn get(&mut self, number: u8, report: &mut [u8]) -> Result<usize, Self::Error>;

    /// Sends the report with this number.
    fn set(&mut self, number: u8, report: &[u8]) -> Result<(), Self::Error>;
}

/// What gives way when a touchpad is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadKind {
    /// The whole pad, or it feels how hard somebody presses. Where the fingers are
    /// says which button is meant.
    Whole,
    /// Buttons beside it.
    Buttons,
}

/// What a touchpad has said about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadFacts {
    /// How many fingers it can follow. `None` if it does not say it.
    pub most_fingers: Option<u32>,
    pub kind: PadKind,
}

impl PadFacts {
    /// What the log says about the pad: "5 fingers, 105 x 65 mm, one button". A size that no pad
    /// has is left out.
    pub fn abilities(&self, map: &ContactMap) -> String {
        let fingers = match self.most_fingers.unwrap_or(map.contacts.len() as u32) {
            1 => String::from("1 finger"),
            fingers => format!("{fingers} fingers"),
        };
        let millimetres = |hundredths: u32| (hundredths + 50) / 100;
        let size = size_of(map).map_or(String::new(), |(width, height)| format!(", {} x {} mm", millimetres(width), millimetres(height)));
        // Those beside a pad that gives way are not spoken of: many a maker has taken them over from
        // Microsoft's sample, and has none.
        let buttons = match (self.kind, map.buttons.map(|button| button.is_some())) {
            (PadKind::Whole, _) => "one button",
            (PadKind::Buttons, [_, true, true]) => "two buttons",
            (PadKind::Buttons, [false, false, false]) => "no buttons",
            (PadKind::Buttons, _) => "one button",
        };
        format!("{fingers}{size}, {buttons}")
    }
}

/// Asks a touchpad what it is, and tells it to say where the fingers are. An error
/// means that it did not take that and goes on as a mouse, if it is one.
pub fn set_up<F: Features>(descriptor: &Descriptor, map: &ContactMap, device: &mut F) -> Result<PadFacts, F::Error> {
    let settings = &map.settings;
    let mut reports = Reports { descriptor, device };
    // What it does not say is taken for what is usual.
    let mut ask = |place: Option<Place>| {
        let place = place?;
        place.read(&reports.get(place.report)?)
    };
    let most_fingers = ask(settings.most_contacts).and_then(|most| u32::try_from(most).ok()).filter(|&most| most > 0);
    let kind = match ask(settings.kind) {
        Some(0 | 1) => PadKind::Whole,
        Some(_) => PadKind::Buttons,
        None if map.buttons[1].is_some() => PadKind::Buttons,
        None => PadKind::Whole,
    };
    // Some pads stay a mouse until somebody has read the certificate. What stands in it
    // is for Windows.
    if let Some(number) = settings.certificate {
        let _ = reports.get(number);
    }
    if let Some(mode) = settings.input_mode {
        reports.set(mode.report, &[(mode, MODE_TOUCHPAD)])?;
    }
    // Both are on from the start, says the description of these pads, so one that does not let
    // them be switched is no worse for it.
    match (settings.surface_switch, settings.button_switch) {
        (Some(surface), Some(button)) if surface.report == button.report => {
            let _ = reports.set(surface.report, &[(surface, 1), (button, 1)]);
        }
        (surface, button) => {
            for switch in [surface, button].into_iter().flatten() {
                let _ = reports.set(switch.report, &[(switch, 1)]);
            }
        }
    }
    Ok(PadFacts { most_fingers, kind })
}

/// Whether a touchpad that was set up still is one. A device may begin anew by itself, and then it plays
/// a mouse again. One that does not say in which mode it is, is believed to be.
pub fn is_set_up<F: Features>(descriptor: &Descriptor, map: &ContactMap, device: &mut F) -> bool {
    let mode = map.settings.input_mode.and_then(|place| place.read(&Reports { descriptor, device }.get(place.report)?));
    mode.is_none_or(|mode| mode == i64::from(MODE_TOUCHPAD))
}

/// Tells a touch screen to be one, if it can be something else as well: some play a mouse until then.
/// An error means that it did not take that and goes on as it is.
pub fn set_up_screen<F: Features>(descriptor: &Descriptor, map: &ContactMap, device: &mut F) -> Result<(), F::Error> {
    let Some(mode) = map.settings.input_mode else {
        return Ok(());
    };
    Reports { descriptor, device }.set(mode.report, &[(mode, MODE_TOUCH_SCREEN)])
}

struct Reports<'a, F> {
    descriptor: &'a Descriptor,
    device: &'a mut F,
}

impl<F: Features> Reports<'_, F> {
    /// A report as long as the device says it is, with its number and nothing else in
    /// it.
    fn empty(&self, number: u8) -> Vec<u8> {
        let bytes = self.descriptor.report(FieldKind::Feature, number).map_or(0, |report| report.bytes());
        let mut report = vec![0; bytes];
        if number != 0
            && let Some(first) = report.first_mut()
        {
            *first = number;
        }
        report
    }

    /// The report as the device has it. `None` if it does not hand it over, or another
    /// one in its place.
    fn get(&mut self, number: u8) -> Option<Vec<u8>> {
        let mut report = self.empty(number);
        let read = self.device.get(number, &mut report).ok()?;
        report.truncate(read);
        (number == 0 || report.first() == Some(&number)).then_some(report)
    }

    /// Puts some values into the report. What else is in it stays as the device has it.
    fn set(&mut self, number: u8, values: &[(Place, u32)]) -> Result<(), F::Error> {
        let empty = self.empty(number);
        let mut report = self.get(number).filter(|report| report.len() == empty.len()).unwrap_or(empty);
        for (place, value) in values {
            // It is as long as its fields need.
            place.write(&mut report, *value);
        }
        self.device.set(number, &report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Role, parse, roles, samples};

    /// A pad that keeps what it is told, unless it is a stubborn one.
    #[derive(Default)]
    struct Pad {
        reports: Vec<Vec<u8>>,
        /// The numbers of the reports it does not hand over, and of those it does not take.
        silent: Vec<u8>,
        refuses: Vec<u8>,
        asked: Vec<(char, u8)>,
    }

    impl Features for Pad {
        type Error = u8;

        fn get(&mut self, number: u8, report: &mut [u8]) -> Result<usize, u8> {
            self.asked.push(('?', number));
            let known = self.reports.iter().find(|known| known[0] == number);
            let known = known.filter(|_| !self.silent.contains(&number)).ok_or(number)?;
            report[..known.len()].copy_from_slice(known);
            Ok(known.len())
        }

        fn set(&mut self, number: u8, report: &[u8]) -> Result<(), u8> {
            self.asked.push(('!', number));
            if self.refuses.contains(&number) {
                return Err(number);
            }
            assert_eq!(report[0], number);
            self.reports.retain(|known| known[0] != number);
            self.reports.push(report.to_vec());
            Ok(())
        }
    }

    impl Pad {
        fn new() -> Self {
            let certificate = [&[8][..], &[0x5A; 256]].concat();
            Self { reports: vec![vec![2, 0x15], vec![3, 0], vec![4, 0], certificate], ..Self::default() }
        }

        fn has(&self, number: u8) -> &[u8] {
            self.reports.iter().find(|known| known[0] == number).unwrap()
        }

        fn set_up(&mut self, change: impl FnOnce(&mut ContactMap)) -> Result<PadFacts, u8> {
            let descriptor = parse(samples::TOUCHPAD).unwrap();
            let find = |role| if let Role::Touchpad(map) = role { Some(map) } else { None };
            let mut map = roles(&descriptor).into_iter().find_map(find).unwrap();
            change(&mut map);
            set_up(&descriptor, &map, self)
        }
    }

    #[test]
    fn what_the_log_says_about_a_pad() {
        let find = |role| if let Role::Touchpad(map) = role { Some(map) } else { None };
        let mut map = roles(&parse(samples::TOUCHPAD).unwrap()).into_iter().find_map(find).unwrap();
        let says = |map: &ContactMap, most_fingers, kind| PadFacts { most_fingers, kind }.abilities(map);
        assert_eq!(says(&map, Some(5), PadKind::Whole), "5 fingers, 102 x 70 mm, one button");
        assert_eq!(says(&map, Some(1), PadKind::Buttons), "1 finger, 102 x 70 mm, two buttons");
        // It has not said how many: as many as fit in a report.
        assert_eq!(says(&map, None, PadKind::Whole), "3 fingers, 102 x 70 mm, one button");
        for (there, words) in [([0, 0, 0], "no buttons"), ([1, 0, 0], "one button"), ([0, 1, 0], "one button"), ([0, 1, 1], "two buttons")] {
            let button = map.buttons[0];
            let mut map = map.clone();
            map.buttons = there.map(|there| button.filter(|_| there == 1));
            assert_eq!(says(&map, Some(5), PadKind::Buttons), format!("5 fingers, 102 x 70 mm, {words}"));
        }
        // A size that it does not say, and those that no pad has, up to the longest that there are
        // numbers for: a device decides about it, and none of them may stop the system.
        for length in [u32::MAX, u32::MAX - 49, 100_001, 999, 0] {
            map.contacts[0].x.length = length;
            assert_eq!(says(&map, Some(5), PadKind::Whole), "5 fingers, one button", "{length}");
        }
    }

    #[test]
    fn a_pad_is_asked_and_told_in_this_order() {
        let mut pad = Pad::new();
        assert_eq!(pad.set_up(|_| ()), Ok(PadFacts { most_fingers: Some(5), kind: PadKind::Whole }));
        assert_eq!(pad.asked, [('?', 2), ('?', 2), ('?', 8), ('?', 3), ('!', 3), ('?', 4), ('!', 4)]);
        assert_eq!((pad.has(3), pad.has(4)), (&[3, 3][..], &[4, 0b11][..]));
    }

    #[test]
    fn a_pad_that_has_begun_anew_is_noticed() {
        let descriptor = parse(samples::TOUCHPAD).unwrap();
        let find = |role| if let Role::Touchpad(map) = role { Some(map) } else { None };
        let map = roles(&descriptor).into_iter().find_map(find).unwrap();
        let mut pad = Pad::new();
        assert!(!is_set_up(&descriptor, &map, &mut pad));
        set_up(&descriptor, &map, &mut pad).unwrap();
        assert!(is_set_up(&descriptor, &map, &mut pad));
        // It says nothing about it.
        pad.reports.clear();
        assert!(is_set_up(&descriptor, &map, &mut pad));
    }

    #[test]
    fn a_touch_screen_is_told_to_be_one() {
        let descriptor = parse(samples::TOUCHPAD).unwrap();
        let find = |role| if let Role::Touchpad(map) = role { Some(map) } else { None };
        let mut map = roles(&descriptor).into_iter().find_map(find).unwrap();
        let mut screen = Pad::new();
        assert_eq!(set_up_screen(&descriptor, &map, &mut screen), Ok(()));
        assert_eq!(screen.has(3), [3, 2]);
        // Most have no mode, and are not asked for one.
        map.settings = Default::default();
        let mut screen = Pad::new();
        assert_eq!(set_up_screen(&descriptor, &map, &mut screen), Ok(()));
        assert_eq!(screen.asked, []);
    }

    #[test]
    fn what_else_is_in_a_report_stays() {
        let mut pad = Pad::new();
        pad.reports[2] = vec![4, 0b1010_0000];
        assert!(pad.set_up(|_| ()).is_ok());
        assert_eq!(pad.has(4), [4, 0b1010_0011]);
        // Another report than the one that was asked for is not taken for it.
        let mut pad = Pad { silent: vec![2, 3, 4, 8], ..Pad::new() };
        assert_eq!(pad.set_up(|_| ()), Ok(PadFacts { most_fingers: None, kind: PadKind::Buttons }));
        assert_eq!((pad.has(3), pad.has(4)), (&[3, 3][..], &[4, 0b11][..]));
    }

    #[test]
    fn a_pad_that_does_not_want_to_be_one() {
        let mut pad = Pad { refuses: vec![3], ..Pad::new() };
        assert_eq!(pad.set_up(|_| ()), Err(3));
        assert!(!pad.asked.contains(&('!', 4)));
        // Without the switches it is one all the same.
        let mut pad = Pad { refuses: vec![4], ..Pad::new() };
        assert!(pad.set_up(|_| ()).is_ok());
        assert_eq!(pad.has(3), [3, 3]);
    }

    #[test]
    fn a_pad_that_says_little() {
        // There is nothing to set.
        let mut pad = Pad::new();
        assert!(pad.set_up(|map| map.settings = Default::default()).is_ok());
        assert_eq!(pad.asked, []);
        // The kinds: a pad that gives way, one that feels it, one with buttons, one that is new.
        for (kind, expected) in [(0, PadKind::Whole), (1, PadKind::Whole), (2, PadKind::Buttons), (3, PadKind::Buttons)] {
            let mut pad = Pad::new();
            pad.reports[0] = vec![2, kind << 4];
            assert_eq!(pad.set_up(|_| ()), Ok(PadFacts { most_fingers: None, kind: expected }), "{kind}");
        }
        // One switch alone, and each in a report of its own.
        let mut pad = Pad::new();
        assert!(pad.set_up(|map| map.settings.surface_switch = None).is_ok());
        assert_eq!(pad.has(4), [4, 0b10]);
        let mut pad = Pad::new();
        assert!(pad.set_up(|map| map.settings.surface_switch = map.settings.input_mode).is_ok());
        assert_eq!((pad.has(3), pad.has(4)), (&[3, 1][..], &[4, 0b10][..]));
    }
}
