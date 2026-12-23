//! Where a number is in a report, and how it is taken out.
//!
//! A number takes as many bits as its maker found enough, and begins where the
//! one before it ended, also in the middle of a byte. All of them are taken out
//! in one place, [`cut`] and [`number`].

use crate::descriptor::Field;

/// The most bits a number in a report can have.
pub(crate) const MAX_NUMBER_BITS: u8 = 32;

/// Takes `size` bits out of a report, from the one with the number `bit` on. The
/// lowest bit of a byte comes first, and so does the lowest part of a number.
/// `None` if the report ends before the number does.
pub(crate) fn cut(report: &[u8], bit: u32, size: u8) -> Option<u32> {
    if !(1..=MAX_NUMBER_BITS).contains(&size) {
        return None;
    }
    let (first, past) = (bit as usize, bit as usize + usize::from(size));
    let bytes = report.get(first / 8..past.div_ceil(8))?;
    // Five bytes at most: 32 bits that begin in the middle of a byte.
    let whole = bytes.iter().rev().fold(0u64, |whole, &byte| whole << 8 | u64::from(byte));
    let value = whole >> (first % 8) & ((1 << size) - 1);
    Some(value as u32)
}

/// The number of `size` bits at `bit`. If it has a sign, its highest bit says
/// that it is below zero.
pub(crate) fn number(report: &[u8], bit: u32, size: u8, is_signed: bool) -> Option<i64> {
    let bits = cut(report, bit, size)?;
    if !is_signed {
        return Some(bits.into());
    }
    // The highest bit of the number becomes that of the integer and comes back
    // with its copies.
    let unused = u32::from(MAX_NUMBER_BITS - size);
    Some(i64::from((bits << unused) as i32 >> unused))
}

/// Whether `bytes` are the report with this number, and long enough. Zero stands
/// for a device that sends only one kind of report and does not number it.
pub(crate) fn is_report(bytes: &[u8], number: u8, needed: usize) -> bool {
    bytes.len() >= needed && (number == 0 || bytes.first() == Some(&number))
}

/// Where one number is in a report, and what its values mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The number of the report it is in; zero if the reports have none.
    pub report: u8,
    bit: u32,
    size: u8,
    is_signed: bool,
    /// Whether a value outside of the range says that there is none.
    has_null: bool,
    least: i32,
    most: i32,
    /// How long the way from the lowest to the highest value is, in hundredths
    /// of a millimetre. Zero if the device does not say it.
    pub length: u32,
}

impl Place {
    /// The place of one control of a field, counted from zero.
    pub(crate) fn of(field: &Field, index: u16) -> Option<Self> {
        let (least, most) = field.logical;
        (index < field.count).then(|| Self {
            report: field.report,
            bit: field.first_bit(index),
            size: field.size,
            is_signed: field.is_signed(),
            has_null: field.flags.has_null(),
            least,
            most,
            length: field.length(),
        })
    }

    /// How many bytes a report must have to hold it.
    pub fn needs(&self) -> usize {
        (self.bit as usize + usize::from(self.size)).div_ceil(8)
    }

    /// The number, as it is in the report. Whether the report is the one with
    /// the number [`Place::report`] is not looked at.
    pub fn read(&self, report: &[u8]) -> Option<i64> {
        number(report, self.bit, self.size, self.is_signed)
    }

    /// Where the number is between the lowest and the highest it can be, from
    /// 0 to 65535. `None` also if the device says that there is no value now.
    pub fn share(&self, report: &[u8]) -> Option<u16> {
        let (least, most) = (i64::from(self.least), i64::from(self.most));
        let value = self.read(report)?;
        if most <= least || (self.has_null && !(least..=most).contains(&value)) {
            return None;
        }
        let share = (value.clamp(least, most) - least) * i64::from(u16::MAX) / (most - least);
        Some(share as u16)
    }

    /// Puts a number into a report for the device. Says whether the report is
    /// long enough; if not, nothing is written.
    pub fn write(&self, report: &mut [u8], value: u32) -> bool {
        if report.len() < self.needs() {
            return false;
        }
        for number in 0..u32::from(self.size) {
            let bit = (self.bit + number) as usize;
            let mask = 1 << (bit % 8);
            if value >> number & 1 != 0 {
                report[bit / 8] |= mask;
            } else {
                report[bit / 8] &= !mask;
            }
        }
        true
    }
}

#[cfg(test)]
impl Place {
    /// A place as a descriptor would give it.
    pub(crate) fn example(bit: u32, size: u8, least: i32, most: i32) -> Self {
        Self {
            report: 0,
            bit,
            size,
            is_signed: least < 0,
            has_null: false,
            least,
            most,
            length: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_cut_out_wherever_they_are() {
        let report = [0b1010_0101, 0b1100_0011, 0xFF, 0x01, 0x80];
        assert_eq!(cut(&report, 0, 1), Some(1));
        assert_eq!(cut(&report, 1, 1), Some(0));
        assert_eq!(cut(&report, 0, 8), Some(0xA5));
        // Over the border of a byte: the four upper bits of the first, the four
        // lower ones of the second.
        assert_eq!(cut(&report, 4, 8), Some(0x3A));
        assert_eq!(cut(&report, 0, 16), Some(0xC3A5));
        assert_eq!(cut(&report, 8, 32), Some(0x8001_FFC3));
        // 32 bits that touch five bytes.
        assert_eq!(cut(&report, 4, 32), Some(0x001F_FC3A));
        assert_eq!(cut(&report, 39, 1), Some(1));
    }

    #[test]
    fn nothing_is_cut_out_of_what_is_not_there() {
        let report = [0xFF; 4];
        assert_eq!(cut(&report, 0, 32), Some(u32::MAX));
        assert_eq!(cut(&report, 1, 32), None);
        assert_eq!(cut(&report, 31, 1), Some(1));
        assert_eq!(cut(&report, 32, 1), None);
        assert_eq!(cut(&report, u32::MAX, 32), None);
        assert_eq!(cut(&[], 0, 1), None);
        // Sizes no number has.
        assert_eq!(cut(&report, 0, 0), None);
        assert_eq!(cut(&report, 0, 33), None);
        assert_eq!(cut(&report, 0, u8::MAX), None);
    }

    /// The same as [`cut`], bit by bit.
    fn cut_slowly(report: &[u8], bit: u32, size: u8) -> Option<u32> {
        let mut value = 0;
        for number in 0..u32::from(size) {
            let at = (bit + number) as usize;
            value |= u32::from(*report.get(at / 8)? >> (at % 8) & 1) << number;
        }
        Some(value)
    }

    #[test]
    fn every_place_in_a_report() {
        let report: Vec<u8> = (0u32..12).map(|n| (n * 0x9D + 0x3B) as u8).collect();
        for bit in 0..100 {
            for size in 1..=32 {
                assert_eq!(cut(&report, bit, size), cut_slowly(&report, bit, size), "{size} bits at {bit}");
                // What is written is what is read, and nothing else changes.
                let place = Place::example(bit, size, 0, 1);
                let mut changed = report.clone();
                let value = 0xC5A3_96F1 & (u32::MAX >> (32 - u32::from(size)));
                assert_eq!(place.write(&mut changed, value), bit + u32::from(size) <= 96);
                if place.needs() <= report.len() {
                    assert_eq!(place.read(&changed), Some(value.into()));
                    assert!(place.write(&mut changed, cut(&report, bit, size).unwrap()));
                }
                assert_eq!(changed, report);
            }
        }
    }

    #[test]
    fn numbers_have_a_sign_if_their_range_begins_below_zero() {
        let read = |place: Place, report: &[u8]| place.read(report).unwrap();
        assert_eq!(read(Place::example(0, 8, -127, 127), &[0x80]), -128);
        assert_eq!(read(Place::example(0, 8, 0, 255), &[0x80]), 128);
        // Twelve bits, as many mice have them.
        let (x, y) = (Place::example(0, 12, -2047, 2047), Place::example(12, 12, -2047, 2047));
        assert_eq!((read(x, &[0xFF, 0x1F, 0x80]), read(y, &[0xFF, 0x1F, 0x80])), (-1, -2047));
        assert_eq!(read(Place::example(0, 1, -1, 0), &[1]), -1);
        assert_eq!(read(Place::example(0, 32, i32::MIN, i32::MAX), &[0, 0, 0, 0x80]), i32::MIN.into());
        assert_eq!(read(Place::example(0, 32, 0, i32::MAX), &[0xFF; 4]), u32::MAX.into());
        assert_eq!(Place::example(0, 12, 0, 1).read(&[0xFF]), None);
    }

    #[test]
    fn a_place_between_two_ends() {
        let tablet = Place::example(0, 16, 0, 0x7FFF);
        let share = |place: Place, value: u16| place.share(&value.to_le_bytes());
        assert_eq!(share(tablet, 0), Some(0));
        assert_eq!(share(tablet, 0x7FFF), Some(65535));
        assert_eq!(share(tablet, 0x4000), Some(32768));
        // Beyond the end is at the end.
        assert_eq!(share(tablet, 0xFFFF), Some(65535));
        // A range on both sides of zero.
        let around = Place::example(0, 16, -100, 100);
        assert_eq!(share(around, -100i16 as u16), Some(0));
        assert_eq!(share(around, 0), Some(32767));
        assert_eq!(share(around, 100), Some(65535));
        assert_eq!(share(around, -101i16 as u16), Some(0));
        // The largest range there can be.
        let whole = Place::example(0, 32, i32::MIN, i32::MAX);
        assert_eq!(whole.share(&i32::MAX.to_le_bytes()), Some(65535));
        assert_eq!(whole.share(&i32::MIN.to_le_bytes()), Some(0));
        // A range without a length, and a device that says "nowhere".
        assert_eq!(share(Place::example(0, 16, 5, 5), 5), None);
        let nowhere = Place { has_null: true, ..tablet };
        assert_eq!(share(nowhere, 0x8000), None);
        assert_eq!(share(nowhere, 0x7FFF), Some(65535));
        assert_eq!(tablet.share(&[0]), None);
    }

    #[test]
    fn reports_are_told_apart_by_their_number() {
        assert!(is_report(&[1, 2], 0, 2));
        assert!(is_report(&[1, 2], 1, 2));
        assert!(!is_report(&[1, 2], 2, 2));
        assert!(!is_report(&[1, 2], 1, 3));
        assert!(!is_report(&[], 1, 0));
        assert!(is_report(&[], 0, 0));
    }
}
