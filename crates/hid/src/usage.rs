//! What a control is: its usage, a number from the HID Usage Tables.

use alloc::vec::Vec;

/// The pages of the tables that are looked at here. A page is a subject.
pub(crate) mod page {
    pub const DESKTOP: u16 = 0x01;
    pub const KEYBOARD: u16 = 0x07;
    pub const LIGHTS: u16 = 0x08;
    pub const BUTTON: u16 = 0x09;
    pub const CONSUMER: u16 = 0x0C;
    pub const DIGITIZER: u16 = 0x0D;
    /// From here on every maker has numbers of his own.
    pub const FIRST_OF_MAKERS: u16 = 0xFF00;
    /// Where the pads of the precision kind keep what Windows wants to see.
    pub const PAD_CERTIFICATE: u16 = 0xFF00;
}

/// What a control, or a group of them, is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Usage {
    pub page: u16,
    pub id: u16,
}

impl Usage {
    pub const POINTER: Self = Self::new(page::DESKTOP, 0x01);
    pub const MOUSE: Self = Self::new(page::DESKTOP, 0x02);
    pub const X: Self = Self::new(page::DESKTOP, 0x30);
    pub const Y: Self = Self::new(page::DESKTOP, 0x31);
    pub const WHEEL: Self = Self::new(page::DESKTOP, 0x38);
    /// The wheel of a mouse that is pushed to the side.
    pub const PAN: Self = Self::new(page::CONSUMER, 0x238);

    pub const DIGITIZER: Self = Self::new(page::DIGITIZER, 0x01);
    pub const PEN: Self = Self::new(page::DIGITIZER, 0x02);
    pub const STYLUS: Self = Self::new(page::DIGITIZER, 0x20);
    pub const TOUCH_SCREEN: Self = Self::new(page::DIGITIZER, 0x04);
    pub const TOUCHPAD: Self = Self::new(page::DIGITIZER, 0x05);
    pub const FINGER: Self = Self::new(page::DIGITIZER, 0x22);
    /// The pen is near enough for its place to be known.
    pub const IN_RANGE: Self = Self::new(page::DIGITIZER, 0x32);
    /// Something touches the surface.
    pub const TIP: Self = Self::new(page::DIGITIZER, 0x42);
    /// The first button on a pen.
    pub const BARREL: Self = Self::new(page::DIGITIZER, 0x44);
    pub const SECOND_BARREL: Self = Self::new(page::DIGITIZER, 0x5A);
    /// Whether the device takes a touch for one of a finger and not of a palm.
    pub const CONFIDENCE: Self = Self::new(page::DIGITIZER, 0x47);
    pub const WIDTH: Self = Self::new(page::DIGITIZER, 0x48);
    pub const CONTACT_ID: Self = Self::new(page::DIGITIZER, 0x51);
    pub const INPUT_MODE: Self = Self::new(page::DIGITIZER, 0x52);
    pub const CONTACT_COUNT: Self = Self::new(page::DIGITIZER, 0x54);
    pub const MOST_CONTACTS: Self = Self::new(page::DIGITIZER, 0x55);
    pub const SCAN_TIME: Self = Self::new(page::DIGITIZER, 0x56);
    pub const SURFACE_SWITCH: Self = Self::new(page::DIGITIZER, 0x57);
    pub const BUTTON_SWITCH: Self = Self::new(page::DIGITIZER, 0x58);
    pub const PAD_KIND: Self = Self::new(page::DIGITIZER, 0x59);
    pub const CERTIFICATE: Self = Self::new(page::PAD_CERTIFICATE, 0xC5);

    pub const fn new(page: u16, id: u16) -> Self {
        Self { page, id }
    }

    /// Whether only the maker of the device knows what it stands for.
    pub const fn is_of_maker(self) -> bool {
        self.page >= page::FIRST_OF_MAKERS
    }
}

/// Usages that follow each other in one page, from `first` to the one with the
/// number `last`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Range {
    first: Usage,
    last: u16,
    /// How many usages stand before this range.
    before: u32,
}

/// The usages of a field, in the order of its controls.
///
/// They are kept as ranges, as the device gives them: a range of 65536 usages
/// takes three bytes in a descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Usages {
    ranges: Vec<Range>,
}

impl Usages {
    /// Adds the usages from `first` to the one with the number `last` in the
    /// same page. A range that ends before it begins has none.
    pub(crate) fn push(&mut self, first: Usage, last: u16) {
        if first.id <= last {
            let before = self.len();
            self.ranges.push(Range { first, last, before });
        }
    }

    /// How many there are. They are few enough for the number: each range
    /// takes at least two bytes of a descriptor.
    pub fn len(&self) -> u32 {
        self.ranges.last().map_or(0, |range| range.before + u32::from(range.last - range.first.id) + 1)
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// The usage with this place in the order, counted from zero. Takes about
    /// as long in a list of thousands of ranges as in one of two: this is asked
    /// for every key of every report.
    pub fn get(&self, index: u32) -> Option<Usage> {
        let range = self.ranges[..self.ranges.partition_point(|range| range.before <= index)].last()?;
        // The index comes from a report and can be anything up to the largest
        // number: it is not added to before it is known to be small.
        let id = range.first.id.checked_add(u16::try_from(index - range.before).ok()?)?;
        (id <= range.last).then_some(Usage::new(range.first.page, id))
    }

    /// The last of them, which stands for all controls that have none of their
    /// own.
    pub fn last(&self) -> Option<Usage> {
        self.ranges.last().map(|range| Usage::new(range.first.page, range.last))
    }

    /// The place of a usage in the order, the first if it is there twice.
    pub fn position(&self, usage: Usage) -> Option<u32> {
        let range = self
            .ranges
            .iter()
            .find(|range| range.first.page == usage.page && (range.first.id..=range.last).contains(&usage.id))?;
        Some(range.before + u32::from(usage.id - range.first.id))
    }

    /// Whether one of them is in this page and has a number that is not lower
    /// than `least` and not higher than `most`.
    pub(crate) fn any_between(&self, page: u16, least: u16, most: u16) -> bool {
        self.ranges.iter().any(|range| range.first.page == page && range.first.id <= most && range.last >= least)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usages_are_counted_through_all_ranges() {
        let mut usages = Usages::default();
        assert_eq!((usages.len(), usages.get(0), usages.last()), (0, None, None));
        assert!(usages.is_empty());
        usages.push(Usage::X, Usage::X.id);
        usages.push(Usage::new(page::BUTTON, 1), 3);
        // From five to four: nothing.
        usages.push(Usage::new(page::BUTTON, 5), 4);
        usages.push(Usage::WHEEL, Usage::WHEEL.id);
        assert_eq!(usages.len(), 5);
        let all: Vec<Option<Usage>> = (0..6).map(|index| usages.get(index)).collect();
        let button = |id| Some(Usage::new(page::BUTTON, id));
        assert_eq!(all, [Some(Usage::X), button(1), button(2), button(3), Some(Usage::WHEEL), None]);
        assert_eq!(usages.get(u32::MAX), None);
        assert_eq!(usages.last(), Some(Usage::WHEEL));
        assert_eq!(usages.position(Usage::X), Some(0));
        assert_eq!(usages.position(Usage::new(page::BUTTON, 3)), Some(3));
        assert_eq!(usages.position(Usage::WHEEL), Some(4));
        assert_eq!(usages.position(Usage::Y), None);
        assert!(usages.any_between(page::BUTTON, 3, 9));
        assert!(!usages.any_between(page::BUTTON, 4, 9));
        assert!(usages.any_between(page::BUTTON, 0, 1) && !usages.any_between(page::BUTTON, 0, 0));
        assert!(!usages.any_between(page::KEYBOARD, 0, u16::MAX));
    }

    #[test]
    fn a_range_can_be_a_whole_page() {
        let mut usages = Usages::default();
        usages.push(Usage::new(page::KEYBOARD, 0), u16::MAX);
        usages.push(Usage::new(page::CONSUMER, 0), u16::MAX);
        assert_eq!(usages.len(), 0x2_0000);
        assert_eq!(usages.get(0xFFFF), Some(Usage::new(page::KEYBOARD, u16::MAX)));
        assert_eq!(usages.get(0x1_0000), Some(Usage::new(page::CONSUMER, 0)));
        assert_eq!(usages.get(0x2_0000), None);
    }
}
