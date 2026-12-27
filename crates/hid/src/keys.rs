//! Keyboards: which keys are down.
//!
//! There are two ways to say it. Most keyboards send a list with room for six
//! keys, and a bit for each of the modifiers: that is also the layout of the
//! boot protocol. Others send a bit for every key there is, so that any number
//! of them can be down at once, and some send the one and the other in reports
//! of their own. All of it becomes the same: a key went down, a key went up.

use alloc::vec;
use alloc::vec::Vec;

use crate::descriptor::{Descriptor, Field, FieldKind};
use crate::place::{Place, is_report};
use crate::usage::{Usage, page};

/// The first of the eight modifier keys (left Ctrl).
const FIRST_MODIFIER: u8 = 0xE0;
const LAST_MODIFIER: u8 = 0xE7;
/// Up to this number a usage is no key but an error. The first says that more keys are
/// down than the keyboard can tell apart, the others that it is broken.
const TOO_MANY_KEYS: u8 = 0x01;
const LAST_ERROR: u8 = 0x03;

/// A key that went down or up, named by its usage in the page of the keyboards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyChange {
    pub usage: u8,
    pub pressed: bool,
}

/// A set of keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Keys([u32; 8]);

impl Keys {
    fn contains(&self, usage: u8) -> bool {
        self.0[usize::from(usage / 32)] & 1 << (usage % 32) != 0
    }

    /// Adds a key. Says whether it was missing.
    fn insert(&mut self, usage: u8) -> bool {
        let is_new = !self.contains(usage);
        self.0[usize::from(usage / 32)] |= 1 << (usage % 32);
        is_new
    }

    fn add(&mut self, other: &Self) {
        self.0.iter_mut().zip(other.0).for_each(|(keys, more)| *keys |= more);
    }

    /// The same with the modifier keys of another set.
    fn with_modifiers_of(mut self, other: &Self) -> Self {
        // They are the lowest eight of the last 32.
        self.0[7] = self.0[7] & !0xFF | other.0[7] & 0xFF;
        self
    }
}

/// One of the reports that keys are in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyReport {
    number: u8,
    /// How long it must be for all keys to be in it.
    needs: usize,
    fields: Vec<Field>,
}

impl KeyReport {
    /// Calls `visit` for every key that is down, in the order of the report.
    fn each_down(&self, report: &[u8], visit: &mut dyn FnMut(u8)) {
        for field in &self.fields {
            field.each_on(report, &mut |usage| {
                if usage.page == page::KEYBOARD
                    && let Ok(id @ 1..) = u8::try_from(usage.id)
                {
                    visit(id);
                }
            });
        }
    }
}

/// The lights of the lock keys.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Lights {
    number: u8,
    bytes: usize,
    /// Num Lock, Caps Lock, Scroll Lock.
    places: [Option<Place>; 3],
}

/// What to send a keyboard to set its lights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightReport {
    /// The number of the report; zero if it has none. If it has one, it is the
    /// first of the bytes, too.
    pub number: u8,
    pub bytes: Vec<u8>,
}

/// Where the keys of a keyboard are in its reports, and its lights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyMap {
    reports: Vec<KeyReport>,
    lights: Option<Lights>,
}

impl KeyMap {
    /// Looks for keys. They count wherever they are: many a mouse sends keys for
    /// its extra buttons.
    pub(crate) fn find(descriptor: &Descriptor) -> Option<Self> {
        let mut reports: Vec<KeyReport> = Vec::new();
        let has_keys = |field: &&Field| field.usages.any_between(page::KEYBOARD, u16::from(LAST_ERROR) + 1, u8::MAX.into());
        for field in descriptor.fields_of(FieldKind::Input).filter(|field| field.is_input()).filter(has_keys) {
            let needs = field.needs();
            match reports.iter_mut().find(|report| report.number == field.report) {
                Some(report) => {
                    report.needs = report.needs.max(needs);
                    report.fields.push(field.clone());
                }
                None => reports.push(KeyReport {
                    number: field.report,
                    needs,
                    fields: vec![field.clone()],
                }),
            }
        }
        (!reports.is_empty()).then(|| Self {
            reports,
            lights: Lights::find(descriptor),
        })
    }

    /// How many keys besides the modifiers can be down at once; `None` if there
    /// is a bit for each.
    pub fn most_keys(&self) -> Option<u16> {
        let ordinary = |field: &&Field| field.usages.any_between(page::KEYBOARD, u16::from(LAST_ERROR) + 1, u16::from(FIRST_MODIFIER) - 1);
        let in_report = |report: &KeyReport| {
            report.fields.iter().filter(ordinary).try_fold(0u16, |sum, field| {
                // Several fields of a report are no longer together than the
                // report, so the sum is small.
                (!field.flags.is_variable()).then_some(sum + field.count)
            })
        };
        self.reports.iter().try_fold(0, |most, report| Some(in_report(report)?.max(most)))
    }

    pub fn has_lights(&self) -> bool {
        self.lights.is_some()
    }

    /// The report that sets the lights: bit 0 of `lights` is Num Lock, bit 1 Caps
    /// Lock and bit 2 Scroll Lock, as in the boot protocol. `None` if the
    /// keyboard has no lights.
    pub fn light_report(&self, lights: u8) -> Option<LightReport> {
        let map = self.lights.as_ref()?;
        let mut bytes = vec![0; map.bytes];
        if map.number != 0 {
            *bytes.first_mut()? = map.number;
        }
        for (bit, place) in map.places.iter().enumerate() {
            if let Some(place) = place {
                place.write(&mut bytes, u32::from(lights >> bit & 1));
            }
        }
        Some(LightReport { number: map.number, bytes })
    }
}

impl Lights {
    fn find(descriptor: &Descriptor) -> Option<Self> {
        let find = |id| descriptor.fields_of(FieldKind::Output).find_map(|field| field.find(Usage::new(page::LIGHTS, id)));
        let mut places = [find(1), find(2), find(3)];
        // They are set with one report, so they have to be in one.
        let number = places.iter().flatten().next()?.report;
        for place in &mut places {
            *place = place.filter(|place| place.report == number);
        }
        Some(Self {
            number,
            bytes: descriptor.report(FieldKind::Output, number)?.bytes(),
            places,
        })
    }
}

/// Reads the reports of a keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyReader {
    map: KeyMap,
    /// The keys that are down, for each report of the map: a key that stands in
    /// one report is not let go by another one that does not know it.
    down: Vec<Keys>,
}

impl KeyReader {
    /// A keyboard with no key down.
    pub fn new(map: KeyMap) -> Self {
        let down = vec![Keys::default(); map.reports.len()];
        Self { map, down }
    }

    pub fn map(&self) -> &KeyMap {
        &self.map
    }

    fn all_down(&self) -> Keys {
        self.down.iter().fold(Keys::default(), |mut all, keys| {
            all.add(keys);
            all
        })
    }

    /// Takes a report and says what changed since the one before: first the
    /// modifier keys, then the keys that were released, then the ones that were
    /// pressed, in the order of the report. A key typed together with Shift
    /// therefore finds Shift already down.
    ///
    /// A report that is not about keys, or that is too short, changes nothing. One that
    /// says that more keys are down than it can name does so for the modifier keys alone:
    /// they have their own places, and what is said there is true.
    pub fn report(&mut self, bytes: &[u8], out: &mut dyn FnMut(KeyChange)) {
        let Some(index) = self.map.reports.iter().position(|report| is_report(bytes, report.number, report.needs)) else {
            return;
        };
        let report = &self.map.reports[index];
        let (mut keys, mut error) = (Keys::default(), 0);
        report.each_down(bytes, &mut |usage| {
            if usage <= LAST_ERROR {
                error = error.max(usage);
            }
            keys.insert(usage);
        });
        if error > TOO_MANY_KEYS {
            return;
        }
        let mut before = self.all_down();
        self.down[index] = if error == TOO_MANY_KEYS { self.down[index].with_modifiers_of(&keys) } else { keys };
        let after = self.all_down();
        release_and_shift(&before, &after, out);
        if error == TOO_MANY_KEYS {
            return;
        }
        self.map.reports[index].each_down(bytes, &mut |usage| {
            // What was sent is taken for one that was down, so a key that is in
            // the report twice is pressed once.
            if !(FIRST_MODIFIER..=LAST_MODIFIER).contains(&usage) && before.insert(usage) {
                out(KeyChange { usage, pressed: true });
            }
        });
    }

    /// Releases every key that is down, for a keyboard that went away.
    pub fn release_all(&mut self, out: &mut dyn FnMut(KeyChange)) {
        let before = self.all_down();
        self.down.fill(Keys::default());
        release_and_shift(&before, &Keys::default(), out);
    }
}

/// The changes of the modifier keys, and the other keys that were released.
fn release_and_shift(before: &Keys, after: &Keys, out: &mut dyn FnMut(KeyChange)) {
    for usage in FIRST_MODIFIER..=LAST_MODIFIER {
        let pressed = after.contains(usage);
        if pressed != before.contains(usage) {
            out(KeyChange { usage, pressed });
        }
    }
    for usage in (0..=u8::MAX).filter(|usage| !(FIRST_MODIFIER..=LAST_MODIFIER).contains(usage)) {
        if before.contains(usage) && !after.contains(usage) {
            out(KeyChange { usage, pressed: false });
        }
    }
}
