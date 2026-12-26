//! What a touchpad sees when it looks: all its fingers at one moment.
//!
//! A pad that can follow more fingers than fit in one report sends what it saw
//! in several ("hybrid" reports): the first says how many fingers there are, the
//! ones behind it say zero for that and have the rest. [`FrameReader`] puts them
//! together again. Nothing of it can be relied on: a report can be lost, and how
//! many fingers there are is only what the pad says.

use crate::contacts::{ContactMap, ContactPlaces};
use crate::place::Place;
use crate::touchpad::button;

/// So many fingers are followed: those of a hand.
pub const MOST_FINGERS: usize = 5;

/// A pad is at least so long and so high, in hundredths of a millimetre, and at
/// most. What says something else is taken for one of the usual size.
const SIZES: core::ops::RangeInclusive<u32> = 1_000..=100_000;
const USUAL_SIZE: (u32, u32) = (10_000, 6_000);

/// A finger, or whatever else touches the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Contact {
    /// By which it is known again.
    pub id: u32,
    /// Whether it touches. When it is lifted, it is there once more without.
    pub tip: bool,
    /// Whether the pad takes it for a finger and not for a palm.
    pub confident: bool,
    /// Where it is, from the upper left corner, in hundredths of a millimetre.
    pub x: u32,
    pub y: u32,
    /// How wide it is, in hundredths of a millimetre; zero if the pad does not say
    /// it.
    pub width: u32,
}

/// Everything the pad saw at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Frame {
    pub contacts: [Option<Contact>; MOST_FINGERS],
    /// Whether the pad itself is pressed.
    pub is_pressed: bool,
    /// Which of the buttons beside it are down, each as one of [`button`].
    pub buttons: u8,
    /// When it looked, in tenths of a millisecond; it begins again behind the
    /// highest number. `None` if the pad does not say it.
    pub scan: Option<u16>,
    /// Whether all fingers are in it. If not, part of it was lost: of a finger that
    /// is not in it nothing is known, and it may touch still.
    pub is_whole: bool,
}

/// Width and height of a pad in hundredths of a millimetre. `None` if it does not say them, or
/// says what no pad has.
pub(crate) fn size_of(map: &ContactMap) -> Option<(u32, u32)> {
    map.size().filter(|(width, height)| SIZES.contains(width) && SIZES.contains(height))
}

/// Makes frames out of the reports of a touchpad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameReader {
    map: ContactMap,
    size: (u32, u32),
    /// As many fingers as the pad can report; that it sees more is not believed.
    most: usize,
    /// What has come of the frame so far, how many contacts that are, and how many
    /// more there are to be.
    frame: Frame,
    seen: usize,
    missing: usize,
}

impl FrameReader {
    /// A reader for the reports of a pad. `most` is how many fingers it says that it
    /// can follow, if it does.
    pub fn new(map: ContactMap, most: Option<u32>) -> Self {
        let most = most.map_or(MOST_FINGERS, |most| usize::try_from(most).unwrap_or(usize::MAX).min(MAX_CONTACTS));
        Self {
            size: size_of(&map).unwrap_or(USUAL_SIZE),
            most: most.max(map.contacts.len()),
            map,
            frame: Frame::default(),
            seen: 0,
            missing: 0,
        }
    }

    /// Width and height of the pad in hundredths of a millimetre, and those of a
    /// usual one if it does not say them.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Takes a report, and calls `out` with every frame that is over with it: none if
    /// more is to come, and two if the rest of the one before was lost.
    pub fn report(&mut self, bytes: &[u8], out: &mut dyn FnMut(&Frame)) {
        if !self.map.is_report(bytes) {
            return;
        }
        let read = |place: Place| place.read(bytes);
        let count = self.map.count.and_then(read);
        // The clock of the pad has 16 bits. If the field has more, the lower ones go
        // round in the same way.
        let scan = self.map.scan_time.and_then(read).map(|time| time as u16);
        // What belongs together was seen at the same time.
        let goes_on = self.missing > 0 && !matches!(count, Some(1..)) && self.frame.scan == scan;
        if self.missing > 0 && !goes_on {
            self.end(false, out);
        }
        if !goes_on {
            self.frame = Frame { scan, ..Frame::default() };
            self.seen = 0;
        }
        let is_down = |button: Option<Place>| button.and_then(read).is_some_and(|value| value != 0);
        let [pad, left, right] = self.map.buttons.map(is_down);
        self.frame.is_pressed |= pad;
        self.frame.buttons |= if left { button::LEFT } else { 0 } | if right { button::RIGHT } else { 0 };

        let places = self.map.contacts.len();
        match count {
            _ if goes_on => {}
            None => self.missing = places,
            Some(count @ 1..) => self.missing = usize::try_from(count).unwrap_or(self.most).min(self.most),
            Some(_) => {
                // Nobody touches; or this is the rest of something whose beginning was
                // lost, or a pad that does not count.
                let is_part = self.take(places, true, bytes);
                self.end(!is_part, out);
                return;
            }
        }
        let used = self.missing.min(places);
        self.take(used, false, bytes);
        self.missing -= used;
        if self.missing == 0 {
            self.end(self.seen <= MOST_FINGERS, out);
        }
    }

    /// Takes what is in the first `used` places for fingers of a report, or only those
    /// of them that touch. Says whether one touches.
    fn take(&mut self, used: usize, only_touching: bool, bytes: &[u8]) -> bool {
        let mut any = false;
        for index in 0..used {
            let contact = self.contact(&self.map.contacts[index], self.seen, bytes);
            any |= contact.is_some_and(|contact| contact.tip);
            if contact.is_none_or(|contact| only_touching && !contact.tip) {
                continue;
            }
            if let Some(place) = self.frame.contacts.get_mut(self.seen) {
                *place = contact;
            }
            self.seen += 1;
        }
        any
    }

    /// Reads one contact. Without a number of its own it is where it was the last time:
    /// `nth` among them.
    fn contact(&self, places: &ContactPlaces, nth: usize, bytes: &[u8]) -> Option<Contact> {
        let is_on = |place: Place| place.read(bytes).is_some_and(|value| value != 0);
        // The share of a length: both have at most 32 bits.
        let along = |place: Place, length: u32| {
            place.share(bytes).map(|share| (u64::from(share) * u64::from(length) / u64::from(u16::MAX)) as u32)
        };
        Some(Contact {
            id: places.id.and_then(|place| place.read(bytes)).map_or(nth as u32, |id| id as u32),
            tip: is_on(places.tip),
            confident: places.confidence.is_none_or(is_on),
            x: along(places.x, self.size.0)?,
            y: along(places.y, self.size.1)?,
            width: places.width.and_then(|place| along(place, place.length)).unwrap_or(0),
        })
    }

    fn end(&mut self, is_whole: bool, out: &mut dyn FnMut(&Frame)) {
        self.missing = 0;
        self.frame.is_whole = is_whole;
        out(&self.frame);
    }
}

/// More contacts than this no pad has, whatever it says.
const MAX_CONTACTS: usize = 32;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Role, parse, roles, samples};

    /// The pad of Microsoft's sample: three fingers fit in a report.
    fn reader(most: Option<u32>) -> FrameReader {
        let find = |role| if let Role::Touchpad(map) = role { Some(map) } else { None };
        FrameReader::new(roles(&parse(samples::TOUCHPAD).unwrap()).into_iter().find_map(find).unwrap(), most)
    }

    /// A report of that pad. The numbers of its fingers have two bits.
    fn report(fingers: &[(u8, u16, u16)], scan: u16, count: u8, button: u8) -> Vec<u8> {
        let mut report = vec![1];
        for finger in 0..3 {
            let (flags, x, y) = fingers.get(finger).copied().unwrap_or_default();
            report.push(flags);
            report.extend(x.to_le_bytes());
            report.extend(y.to_le_bytes());
        }
        report.extend(scan.to_le_bytes());
        report.extend([count, button]);
        report
    }

    const fn touching(id: u8) -> u8 {
        0b11 | id << 2
    }

    /// The numbers of the fingers in each frame that a report ends, and whether all are in it.
    fn frames(reader: &mut FrameReader, report: &[u8]) -> Vec<(Vec<u32>, bool)> {
        let mut frames = Vec::new();
        reader.report(report, &mut |frame| frames.push((frame.contacts.iter().flatten().map(|contact| contact.id).collect(), frame.is_whole)));
        frames
    }

    #[test]
    fn a_report_with_all_fingers_is_a_frame() {
        let mut reader = reader(Some(5));
        assert_eq!(reader.size(), (10160, 6985));
        let mut seen = Vec::new();
        reader.report(&report(&[(touching(1), 4095, 0), (0b01, 0, 4095)], 0x1234, 2, 1), &mut |frame| seen.push(*frame));
        let first = Contact { id: 1, tip: true, confident: true, x: 10160, y: 0, width: 0 };
        let second = Contact { id: 0, tip: false, confident: true, x: 0, y: 6985, width: 0 };
        let contacts = [Some(first), Some(second), None, None, None];
        assert_eq!(seen, [Frame { contacts, is_pressed: true, buttons: 0, scan: Some(0x1234), is_whole: true }]);
        // Nobody touches.
        assert_eq!(frames(&mut reader, &report(&[], 0, 0, 0)), [(vec![], true)]);
        // Something else, and half of it.
        assert_eq!(frames(&mut reader, &[6, 0, 0, 0, 0, 0]), []);
        assert_eq!(frames(&mut reader, &report(&[(touching(1), 1, 1)], 0, 1, 0)[..19]), []);
    }

    #[test]
    fn more_fingers_than_fit_come_in_two_reports() {
        let mut reader = reader(Some(5));
        let three = [0, 1, 2].map(|id| (touching(id), 100, 100));
        assert_eq!(frames(&mut reader, &report(&three, 7, 4, 0)), []);
        assert_eq!(frames(&mut reader, &report(&[(touching(3), 9, 9)], 7, 0, 0)), [(vec![0, 1, 2, 3], true)]);
        // The button can be in either of them.
        assert_eq!(frames(&mut reader, &report(&three, 8, 5, 0)), []);
        let mut is_pressed = false;
        reader.report(&report(&[(touching(3), 9, 9), (touching(0), 9, 9)], 8, 0, 1), &mut |frame| is_pressed = frame.is_pressed);
        assert!(is_pressed);
    }

    /// "Button 2: external button for primary (default left) clicking. Button 3: external button for
    /// secondary (default right) clicking", says Microsoft's description.
    #[test]
    fn the_buttons_beside_a_pad_do_not_have_the_numbers_of_a_mouse() {
        let mut reader = reader(Some(5));
        for (bits, expected) in [
            (0b000, (false, 0)),
            (0b001, (true, 0)),
            (0b010, (false, button::LEFT)),
            (0b100, (false, button::RIGHT)),
            (0b111, (true, button::LEFT | button::RIGHT)),
        ] {
            let mut seen = None;
            reader.report(&report(&[(touching(1), 9, 9)], 8, 1, bits), &mut |frame| seen = Some((frame.is_pressed, frame.buttons)));
            assert_eq!(seen, Some(expected), "{bits:03b}");
        }
    }

    #[test]
    fn what_is_lost_does_not_lift_a_finger() {
        let mut reader = reader(Some(5));
        let three = [0, 1, 2].map(|id| (touching(id), 100, 100));
        // The second half does not come: the next frame says that the last was not whole.
        assert_eq!(frames(&mut reader, &report(&three, 7, 4, 0)), []);
        assert_eq!(frames(&mut reader, &report(&three, 15, 3, 0)), [(vec![0, 1, 2], false), (vec![0, 1, 2], true)]);
        // The first half was lost.
        assert_eq!(frames(&mut reader, &report(&[(touching(3), 9, 9)], 23, 0, 0)), [(vec![3], false)]);
        // Two halves that do not belong together.
        assert_eq!(frames(&mut reader, &report(&three, 31, 4, 0)), []);
        assert_eq!(frames(&mut reader, &report(&[(touching(3), 9, 9)], 39, 0, 0)), [(vec![0, 1, 2], false), (vec![3], false)]);
    }

    #[test]
    fn a_number_of_fingers_that_is_not_true() {
        let one = [(touching(1), 100, 100)];
        // More than it can follow are not waited for.
        assert_eq!(frames(&mut reader(Some(3)), &report(&one, 7, 200, 0)), [(vec![1, 0, 0], true)]);
        let mut five = reader(Some(5));
        assert_eq!(frames(&mut five, &report(&one, 7, 200, 0)), []);
        assert_eq!(frames(&mut five, &report(&one, 15, 200, 0)), [(vec![1, 0, 0], false)]);
        // None, and there is one.
        assert_eq!(frames(&mut five, &report(&one, 23, 0, 0)), [(vec![1, 0, 0], false), (vec![1], false)]);
        // It can follow none, or as many as there are numbers.
        assert_eq!(frames(&mut reader(Some(0)), &report(&one, 7, 1, 0)), [(vec![1], true)]);
        let mut many = reader(Some(u32::MAX));
        for scan in 1..=10 {
            assert_eq!(frames(&mut many, &report(&one, 7, if scan == 1 { 127 } else { 0 }, 0)), []);
        }
        // Of more than five the rest is let go, and it is known that there is more.
        assert_eq!(frames(&mut many, &report(&one, 7, 0, 0)), [(vec![1, 0, 0, 1, 0], false)]);
    }

    #[test]
    fn a_size_that_no_pad_has() {
        let mut map = reader(None).map;
        for length in [0, 999, 100_001, u32::MAX] {
            map.contacts[0].x.length = length;
            assert_eq!(FrameReader::new(map.clone(), None).size(), USUAL_SIZE);
        }
        map.contacts[0].x.length = 1_000;
        assert_eq!(FrameReader::new(map, None).size(), (1_000, 6985));
    }
}
