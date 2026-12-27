//! Mice, and tablets that say where the pointer is.
//!
//! A mouse says how far it was moved, a tablet at which place of its surface
//! the pen is. What sets the two apart is only a mark on two fields, and the
//! tablets that the emulators have, so that the pointer of the guest is where
//! that of the host is, call themselves mice.

use alloc::vec;
use alloc::vec::Vec;

use crate::descriptor::{Descriptor, Field};
use crate::place::{Place, is_report};
use crate::usage::{Usage, page};

/// How the pointer moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// By so much to the right and down.
    Relative { dx: i16, dy: i16 },
    /// To this place: 0 to 65535 over the whole width and height.
    Absolute { x: u16, y: u16 },
}

/// What a report has changed, together with the buttons as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerChange {
    pub motion: Motion,
    /// Positive when the wheel is turned towards the user, which scrolls down.
    /// The reports count the other way round.
    pub wheel: i8,
    /// Positive to the right.
    pub pan: i8,
    /// The buttons that are down: bit 0 the left one, bit 1 the right one, bit
    /// 2 the middle one, bit 3 "back", bit 4 "forward", and up to three more.
    pub buttons: u8,
}

/// The bit of a button in [`PointerChange::buttons`]. The tip of a pen is the
/// left button.
fn button(usage: Usage) -> Option<u8> {
    match usage {
        Usage {
            page: page::BUTTON,
            id: id @ 1..=8,
        } => Some(id as u8 - 1),
        Usage::TIP => Some(0),
        Usage::BARREL => Some(1),
        Usage::SECOND_BARREL => Some(2),
        _ => None,
    }
}

/// Whether some of the controls of a field are buttons.
fn has_buttons(field: &Field) -> bool {
    field.usages.any_between(page::BUTTON, 1, 8)
        || [Usage::TIP, Usage::BARREL, Usage::SECOND_BARREL].iter().any(|&usage| field.usages.position(usage).is_some())
}

/// The movement in a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Axes {
    x: Place,
    y: Place,
    is_absolute: bool,
}

/// One of the reports of a mouse or tablet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PointerReport {
    number: u8,
    /// How long it must be for everything to be in it.
    needs: usize,
    axes: Option<Axes>,
    wheel: Option<Place>,
    pan: Option<Place>,
    /// Whether the pen is near enough for its place to mean something.
    in_range: Option<Place>,
    buttons: Vec<Field>,
}

impl PointerReport {
    /// What the fields of one report say; they all belong to the same device.
    fn find(number: u8, fields: &[&Field]) -> Self {
        let in_report = || fields.iter().filter(|field| field.report == number);
        let relative = |usage| in_report().filter(|field| field.flags.is_relative()).find_map(|field| field.find(usage));
        let absolute = |usage| in_report().filter(|field| !field.flags.is_relative()).find_map(|field| field.find(usage));
        let axes = |x: Option<Place>, y: Option<Place>, is_absolute| Some(Axes { x: x?, y: y?, is_absolute });
        let axes = axes(relative(Usage::X), relative(Usage::Y), false).or_else(|| axes(absolute(Usage::X), absolute(Usage::Y), true));
        let (wheel, pan, in_range) = (relative(Usage::WHEEL), relative(Usage::PAN), absolute(Usage::IN_RANGE));
        let buttons: Vec<Field> = in_report().filter(|field| has_buttons(field)).map(|&field| field.clone()).collect();
        let places = [axes.map(|axes| axes.x), axes.map(|axes| axes.y), wheel, pan, in_range];
        let needs = places
            .iter()
            .flatten()
            .map(Place::needs)
            .chain(buttons.iter().map(Field::needs))
            .max()
            .unwrap_or(0);
        Self {
            number,
            needs,
            axes,
            wheel,
            pan,
            in_range,
            buttons,
        }
    }

    fn is_empty(&self) -> bool {
        self.needs == 0
    }
}

/// Where the movement and the buttons are in the reports of a mouse or a
/// tablet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PointerMap {
    reports: Vec<PointerReport>,
}

impl PointerMap {
    /// Looks for a mouse and for a tablet, in this order. A device that calls
    /// itself several mice is one: nobody would know what to do with the second.
    pub(crate) fn find(descriptor: &Descriptor) -> [Option<Self>; 2] {
        let mut found = [Self::default(), Self::default()];
        let is_pointer = |usage| matches!(usage, Usage::MOUSE | Usage::POINTER | Usage::PEN | Usage::STYLUS | Usage::DIGITIZER);
        for device in descriptor.inputs().iter().filter(|device| is_pointer(device.usage)) {
            let mut reports: Vec<PointerReport> = Vec::new();
            for field in &device.fields {
                if reports.iter().all(|report| report.number != field.report) {
                    reports.push(PointerReport::find(field.report, &device.fields));
                }
            }
            reports.retain(|report| !report.is_empty());
            // Something that has buttons and does not move is neither.
            let mut axes = reports.iter().filter_map(|report| report.axes).peekable();
            if axes.peek().is_some() {
                let is_tablet = axes.any(|axes| axes.is_absolute);
                found[usize::from(is_tablet)].reports.append(&mut reports);
            }
        }
        found.map(|map| (!map.reports.is_empty()).then_some(map))
    }

    /// How many buttons there are.
    pub fn buttons(&self) -> u16 {
        // Also those that nothing is done with: some mice have sixteen.
        let is_button = |usage: Usage| button(usage).is_some() || (usage.page == page::BUTTON && usage.id != 0);
        let in_field = |field: &Field| (0..field.count).filter(|&index| field.usages.get(index.into()).is_some_and(is_button)).count();
        let in_report = |report: &PointerReport| report.buttons.iter().map(in_field).sum::<usize>();
        // There are no more of them than bits in a report.
        self.reports.iter().map(in_report).max().unwrap_or(0) as u16
    }

    pub fn has_wheel(&self) -> bool {
        self.reports.iter().any(|report| report.wheel.is_some())
    }

    /// Whether it can be scrolled to the side.
    pub fn has_pan(&self) -> bool {
        self.reports.iter().any(|report| report.pan.is_some())
    }
}

/// Reads the reports of a mouse or a tablet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerReader {
    map: PointerMap,
    /// The buttons that are down, for each report of the map.
    held: Vec<u8>,
    /// Where a tablet has last said the pointer to be.
    at: Option<(u16, u16)>,
}

impl PointerReader {
    pub fn new(map: PointerMap) -> Self {
        let held = vec![0; map.reports.len()];
        Self { map, held, at: None }
    }

    pub fn map(&self) -> &PointerMap {
        &self.map
    }

    fn buttons(&self) -> u8 {
        self.held.iter().fold(0, |all, held| all | held)
    }

    /// Takes a report and says what it changes. `None` if that is nothing, or if
    /// the report is about something else or too short.
    pub fn report(&mut self, bytes: &[u8]) -> Option<PointerChange> {
        let index = self.map.reports.iter().position(|report| is_report(bytes, report.number, report.needs))?;
        let report = &self.map.reports[index];
        let read = |place: Option<Place>| place.and_then(|place| place.read(bytes)).unwrap_or(0);

        let is_near = report.in_range.is_none_or(|place| place.read(bytes) != Some(0));
        let mut held = 0;
        if is_near {
            for field in &report.buttons {
                field.each_on(bytes, &mut |usage| held |= button(usage).map_or(0, |bit| 1 << bit));
            }
        }
        let (buttons, at) = (self.buttons(), self.at);
        let mut motion = None;
        match report.axes {
            Some(Axes { x, y, is_absolute: true }) => {
                if is_near && let (Some(x), Some(y)) = (x.share(bytes), y.share(bytes)) {
                    self.at = Some((x, y));
                }
            }
            Some(Axes { x, y, is_absolute: false }) => {
                motion = Some(Motion::Relative {
                    dx: to_i16(read(Some(x))),
                    dy: to_i16(read(Some(y))),
                });
            }
            None => {}
        }
        let wheel = to_i8(-read(report.wheel));
        let pan = to_i8(read(report.pan));

        self.held[index] = held;
        let change = PointerChange {
            motion: motion.unwrap_or_else(|| self.still()),
            wheel,
            pan,
            buttons: self.buttons(),
        };
        let has_moved = self.at != at || matches!(change.motion, Motion::Relative { dx, dy } if (dx, dy) != (0, 0));
        (has_moved || wheel != 0 || pan != 0 || change.buttons != buttons).then_some(change)
    }

    /// No movement: a tablet says again where the pointer is.
    fn still(&self) -> Motion {
        match self.at {
            Some((x, y)) => Motion::Absolute { x, y },
            None => Motion::Relative { dx: 0, dy: 0 },
        }
    }

    /// Lets go of every button, for a device that went away. `None` if none was
    /// down.
    pub fn release_all(&mut self) -> Option<PointerChange> {
        let had_buttons = self.buttons() != 0;
        self.held.fill(0);
        had_buttons.then(|| PointerChange {
            motion: self.still(),
            wheel: 0,
            pan: 0,
            buttons: 0,
        })
    }
}

fn to_i16(value: i64) -> i16 {
    value.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}

fn to_i8(value: i64) -> i8 {
    value.clamp(i8::MIN.into(), i8::MAX.into()) as i8
}
