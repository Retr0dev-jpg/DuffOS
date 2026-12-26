//! Touch screens and touchpads: several fingers at once.
//!
//! Such a device describes every finger it can follow as a collection of its
//! own, one like the other: whether the finger touches, where, and a number by
//! which it can be told from the others in the next report. Behind them stands
//! how many fingers there are. If there are more than fit in one report, the
//! rest comes in the next, which then says "none" for the number of fingers.
//!
//! What fingers on a touchpad mean is another matter and not found here: this
//! is only where to look for them, and how a touchpad is told to stop playing a
//! mouse.

use alloc::vec::Vec;

use crate::descriptor::{Descriptor, Field, FieldKind};
use crate::place::{Place, is_report};
use crate::pointer::{Motion, PointerChange};
use crate::usage::{Usage, page};

/// Where the numbers of one finger are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactPlaces {
    /// Whether it touches.
    pub tip: Place,
    pub x: Place,
    pub y: Place,
    /// By which it is known again.
    pub id: Option<Place>,
    /// Whether the device takes it for a finger and not for a palm.
    pub confidence: Option<Place>,
    pub width: Option<Place>,
}

/// Where a touchpad is set up, in feature reports. The names are those of the
/// HID Usage Tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PadSettings {
    /// How many fingers it can follow.
    pub most_contacts: Option<Place>,
    /// What happens when it is pressed: 0 the whole pad gives way like a button, 1
    /// it only feels how hard, 2 nothing, and it has buttons beside it.
    pub kind: Option<Place>,
    /// 3 for a touchpad, 2 for a touch screen, 0 for the mouse it plays until it is
    /// told otherwise.
    pub input_mode: Option<Place>,
    /// Whether it reports fingers.
    pub surface_switch: Option<Place>,
    /// Whether it reports that it is pressed.
    pub button_switch: Option<Place>,
    /// The number of the report with which the maker proves to Windows that the
    /// pad was tested. Some pads stay a mouse until it was read.
    pub certificate: Option<u8>,
}

/// Where the fingers are in the reports of a touch screen or touchpad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactMap {
    /// The report the fingers are in; zero if the reports have no numbers.
    pub report: u8,
    /// The places for fingers in one report. There can be more fingers.
    pub contacts: Vec<ContactPlaces>,
    /// How many fingers there are.
    pub count: Option<Place>,
    /// When the device looked, in tenths of a millisecond.
    pub scan_time: Option<Place>,
    /// The buttons with the numbers 1 to 3. They are not those of a mouse: on a touchpad
    /// the first is the pad itself, pressed, and the two others are the left and the right
    /// one of the buttons beside it.
    pub buttons: [Option<Place>; 3],
    pub settings: PadSettings,
    needs: usize,
}

impl ContactMap {
    /// Looks for a device that calls itself `kind`.
    pub(crate) fn find(descriptor: &Descriptor, kind: Usage) -> Option<Self> {
        descriptor.inputs().iter().filter(|device| device.usage == kind).find_map(|device| Self::of_device(descriptor, &device.fields))
    }

    fn of_device(descriptor: &Descriptor, inputs: &[&Field]) -> Option<Self> {
        // Each field with the collection of the finger it belongs to. The numbers
        // of one can be in collections of their own inside of it.
        let fields: Vec<(u16, &Field)> = inputs
            .iter()
            .filter(|field| !field.flags.is_relative())
            .map(|&field| (descriptor.within(field, Usage::FINGER).unwrap_or(field.collection), field))
            .collect();
        let mut fingers: Vec<u16> = Vec::new();
        for (finger, _) in &fields {
            if !fingers.contains(finger) {
                fingers.push(*finger);
            }
        }
        let mut contacts: Vec<ContactPlaces> = Vec::new();
        for finger in fingers {
            let find = |usage| fields.iter().filter(|(of, _)| *of == finger).find_map(|(_, field)| field.find(usage));
            if let (Some(tip), Some(x), Some(y)) = (find(Usage::TIP), find(Usage::X), find(Usage::Y)) {
                contacts.push(ContactPlaces {
                    tip,
                    x,
                    y,
                    id: find(Usage::CONTACT_ID),
                    confidence: find(Usage::CONFIDENCE),
                    width: find(Usage::WIDTH),
                });
            }
        }
        // A finger is all in one report, and the fingers are in the same one. What
        // is somewhere else is not theirs.
        contacts.retain(|contact| contact.places().all(|place| place.report == contact.tip.report));
        let report = contacts.first()?.tip.report;
        contacts.retain(|contact| contact.tip.report == report);
        let find = |usage| fields.iter().filter(|(_, field)| field.report == report).find_map(|(_, field)| field.find(usage));
        let (count, scan_time) = (find(Usage::CONTACT_COUNT), find(Usage::SCAN_TIME));
        let buttons = [1, 2, 3].map(|id| find(Usage::new(page::BUTTON, id)));
        let others = [count, scan_time].into_iter().chain(buttons).flatten();
        let needs = contacts.iter().flat_map(ContactPlaces::places).chain(others).map(|place| place.needs()).max()?;
        Some(Self {
            report,
            count,
            scan_time,
            buttons,
            settings: PadSettings::find(descriptor),
            needs,
            contacts,
        })
    }

    /// Whether `bytes` are the report with the fingers, and long enough for all
    /// that is in it.
    pub fn is_report(&self, bytes: &[u8]) -> bool {
        is_report(bytes, self.report, self.needs)
    }

    /// Width and height of the surface in hundredths of a millimetre, if the
    /// device says them.
    pub fn size(&self) -> Option<(u32, u32)> {
        let contact = self.contacts.first()?;
        (contact.x.length != 0 && contact.y.length != 0).then_some((contact.x.length, contact.y.length))
    }
}

impl ContactPlaces {
    fn places(&self) -> impl Iterator<Item = Place> + use<> {
        [Some(self.tip), Some(self.x), Some(self.y), self.id, self.confidence, self.width].into_iter().flatten()
    }
}

impl PadSettings {
    /// They are in a part of the device of their own, the configuration, or in
    /// the touchpad itself.
    fn find(descriptor: &Descriptor) -> Self {
        let find = |usage| descriptor.fields_of(FieldKind::Feature).find_map(|field| field.find(usage));
        Self {
            most_contacts: find(Usage::MOST_CONTACTS),
            kind: find(Usage::PAD_KIND),
            input_mode: find(Usage::INPUT_MODE),
            surface_switch: find(Usage::SURFACE_SWITCH),
            button_switch: find(Usage::BUTTON_SWITCH),
            certificate: find(Usage::CERTIFICATE).map(|place| place.report),
        }
    }
}

/// The finger that is followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Followed {
    /// No finger touches: the next one that does is followed.
    None,
    /// The one with this number.
    Finger(i64),
    /// It is gone, and others are still there. They do not begin a touch, or
    /// lifting one of two fingers would click with the other.
    Gone,
}

/// Reads the reports of a touch screen as those of a tablet: the first finger
/// moves the pointer and holds the left button down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TouchReader {
    map: ContactMap,
    followed: Followed,
    /// Fingers that are still to come, if there were too many for one report.
    missing: usize,
    /// Whether one of the fingers of the reports that belong together touches,
    /// and whether the one that is followed was among them.
    any: bool,
    seen: bool,
    at: (u16, u16),
}

impl TouchReader {
    pub fn new(map: ContactMap) -> Self {
        Self {
            map,
            followed: Followed::None,
            missing: 0,
            any: false,
            seen: false,
            at: (0, 0),
        }
    }

    pub fn map(&self) -> &ContactMap {
        &self.map
    }

    /// Takes a report and says what it changes. `None` if that is nothing, or if
    /// the report is about something else or too short.
    pub fn report(&mut self, bytes: &[u8]) -> Option<PointerChange> {
        if !self.map.is_report(bytes) {
            return None;
        }
        let before = self.change();
        let places = self.map.contacts.len();
        let count = self.map.count.and_then(|place| place.read(bytes));
        if let Some(count @ 1..) = count {
            // Fingers of the time before that never came are forgotten.
            self.missing = usize::try_from(count).unwrap_or(places);
            (self.any, self.seen) = (false, false);
        }
        let used = if count.is_some() { self.missing.min(places) } else { places };
        self.contacts(used, bytes);
        self.missing = self.missing.saturating_sub(used);
        if self.missing == 0 {
            // A device that counts its fingers names all of them each time. One
            // that is not there any more has gone without a word.
            if count.is_some() && !self.seen && self.followed != Followed::None {
                self.followed = Followed::Gone;
            }
            if !self.any {
                self.followed = Followed::None;
            }
            (self.any, self.seen) = (false, false);
        }
        let change = self.change();
        (change != before).then_some(change)
    }

    /// Goes through the first `used` places for fingers of a report.
    fn contacts(&mut self, used: usize, bytes: &[u8]) {
        let places = &self.map.contacts[..used];
        let is_on = |place: Place| place.read(bytes).is_some_and(|value| value != 0);
        // The hand that rests on the screen is no finger and presses nothing. A
        // finger that turns out to be part of it counts as lifted.
        let touches = |place: &ContactPlaces| is_on(place.tip) && place.confidence.is_none_or(is_on);
        // Without a number of its own a finger is where it was the last time.
        let id = |index: usize| places[index].id.and_then(|place| place.read(bytes)).unwrap_or(index as i64);
        let first = places.iter().position(touches);
        self.any |= first.is_some();
        if self.followed == Followed::None
            && let Some(index) = first
        {
            self.followed = Followed::Finger(id(index));
        }
        let Followed::Finger(followed) = self.followed else {
            return;
        };
        // A place that is not used can have the number of the finger by chance,
        // mostly zero. So the one that touches comes first.
        let named = |should_touch| (0..used).find(|&index| id(index) == followed && touches(&places[index]) == should_touch);
        if let Some(index) = named(true) {
            self.seen = true;
            if let (Some(x), Some(y)) = (places[index].x.share(bytes), places[index].y.share(bytes)) {
                self.at = (x, y);
            }
        } else if named(false).is_some() {
            self.seen = true;
            self.followed = Followed::Gone;
        }
    }

    fn change(&self) -> PointerChange {
        PointerChange {
            motion: Motion::Absolute { x: self.at.0, y: self.at.1 },
            wheel: 0,
            pan: 0,
            buttons: u8::from(matches!(self.followed, Followed::Finger(_))),
        }
    }

    /// Lifts the finger, for a device that went away. `None` if none touched.
    pub fn release_all(&mut self) -> Option<PointerChange> {
        let had_finger = matches!(self.followed, Followed::Finger(_));
        self.followed = Followed::None;
        (self.missing, self.any, self.seen) = (0, false, false);
        had_finger.then(|| self.change())
    }
}
