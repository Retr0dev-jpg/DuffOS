//! Dates, times of day and time limits.

use crate::Plain;

/// A time limit that never runs out.
pub const FOREVER: u64 = u64::MAX;

/// A date and a time of day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// Not zero if the clock could be read.
    pub valid: u8,
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for DateTime {}
