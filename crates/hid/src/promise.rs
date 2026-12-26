//! Whether a device sends the reports that it has described.
//!
//! A keyboard or a mouse that is there for the firmware as well knows two kinds of reports, those
//! that it describes and those of the boot protocol, and is told which to send. Some refuse to be
//! told. Every device begins with those that it describes, so most of them can be used all the
//! same. But there are some that describe one thing and send another, and nothing that these say
//! before somebody moves them gives them away. It shows with the first reports, by the number
//! that stands before each of them.

use alloc::vec::Vec;

use crate::descriptor::{Descriptor, FieldKind};
use crate::place::is_report;

/// What a device has promised to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promise {
    /// The numbers of the reports and their lengths.
    reports: Vec<(u8, usize)>,
    /// So many others have come.
    others: u32,
}

impl Promise {
    /// So many reports that nobody knows are enough. A mouse sends as many in a fifth of a second. One
    /// alone is not: a device may begin with something that only its maker reads.
    pub const MOST: u32 = 20;

    /// `None` if the reports have no numbers: nobody could tell then what is another one.
    pub fn new(descriptor: &Descriptor) -> Option<Self> {
        let inputs = descriptor.reports.iter().filter(|report| report.kind == FieldKind::Input && report.number != 0);
        let reports: Vec<(u8, usize)> = inputs.map(|report| (report.number, report.bytes())).collect();
        (!reports.is_empty()).then_some(Self { reports, others: 0 })
    }

    /// A report has come. Returns whether the device keeps its promise, once that is known.
    pub fn look(&mut self, bytes: &[u8]) -> Option<bool> {
        if self.reports.iter().any(|&(number, length)| is_report(bytes, number, length)) {
            return Some(true);
        }
        self.others += 1;
        (self.others >= Self::MOST).then_some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, samples};

    fn promise(descriptor: &[u8]) -> Option<Promise> {
        Promise::new(&parse(descriptor).unwrap())
    }

    #[test]
    fn a_device_that_sends_what_it_describes_is_known_at_once() {
        // Two numbers, for a mouse and for keys of the whole computer.
        let descriptor = parse(samples::RECEIVER_MOUSE).unwrap();
        for report in &descriptor.reports {
            let mut promise = Promise::new(&descriptor).unwrap();
            // Something else can come before.
            assert_eq!(promise.look(&[0xEE, 1, 2]), None);
            assert_eq!(promise.look(&[]), None);
            let whole = [&[report.number][..], &[0; 63]].concat();
            assert_eq!(promise.look(&whole[..report.bytes() - 1]), None);
            assert_eq!(promise.look(&whole[..report.bytes()]), Some(true));
            assert_eq!(promise.look(&whole), Some(true));
        }
    }

    /// It has a number in what it describes and none in what it sends, which are the four bytes of a mouse.
    /// With the left button down the first of them is the number.
    #[test]
    fn the_pen_tablet_of_qemu_is_seen_through() {
        let mut tablet = promise(samples::QEMU_PEN_TABLET).unwrap();
        for step in 1..Promise::MOST {
            assert_eq!(tablet.look(&[(step % 8) as u8, 5, 5, 0]), None);
        }
        assert_eq!(tablet.look(&[1, 5, 5, 0]), Some(false));
    }

    #[test]
    fn without_numbers_there_is_no_promise() {
        for descriptor in [samples::BOOT_MOUSE, samples::BOOT_KEYBOARD, samples::QEMU_MOUSE] {
            assert_eq!(promise(descriptor), None);
        }
    }
}
