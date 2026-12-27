//! How long somebody has to wait who types wrong passwords.
//!
//! Three are free: everybody mistypes. Then the wait doubles with each, up to
//! a minute. A minute for each try makes guessing hopeless, and nobody is ever
//! locked out of his own computer.
//!
//! Whoever counts keeps the number over a restart ([`crate::users::User`]), so
//! switching the computer off does not start from the beginning: then the wait
//! begins once more.

/// Wrong passwords in a row that cost nothing.
const FREE: u32 = 3;
/// The longest wait, in seconds.
const LONGEST_S: u32 = 60;

/// How long one has to wait after so many wrong passwords in a row, in
/// seconds.
pub const fn wait_after(wrong: u32) -> u32 {
    match wrong.saturating_sub(FREE) {
        0 => 0,
        // 2, 4, 8, 16, 32.
        more @ 1..=5 => 1 << more,
        _ => LONGEST_S,
    }
}

/// The wrong passwords of one user, or for one disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delay {
    wrong: u32,
    /// When the next one may be typed, in milliseconds of the clock that runs
    /// since the start of the computer.
    until_ms: u64,
}

impl Delay {
    /// Nobody has typed a wrong one.
    pub const NONE: Self = Self { wrong: 0, until_ms: 0 };

    /// For somebody who had typed so many wrong ones when the computer was
    /// switched off. The wait begins now.
    pub fn kept(wrong: u32, now_ms: u64) -> Self {
        Self { wrong, until_ms: now_ms + u64::from(wait_after(wrong)) * 1000 }
    }

    /// Counts a wrong password.
    pub fn wrong(&mut self, now_ms: u64) {
        *self = Self::kept(self.wrong.saturating_add(1), now_ms);
    }

    /// Forgets the wrong ones: the right one was typed.
    pub fn right(&mut self) {
        *self = Self::default();
    }

    /// How many wrong ones there were in a row.
    pub fn count(&self) -> u32 {
        self.wrong
    }

    /// When the next password may be typed. In the past if that is now.
    pub fn until_ms(&self) -> u64 {
        self.until_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_doubles_up_to_a_minute() {
        let waits: [u32; 12] = core::array::from_fn(|wrong| wait_after(wrong as u32));
        assert_eq!(waits, [0, 0, 0, 0, 2, 4, 8, 16, 32, 60, 60, 60]);
        assert_eq!(wait_after(u32::MAX), 60);
    }

    #[test]
    fn a_wait_begins_with_the_wrong_password_and_ends() {
        let mut delay = Delay::default();
        for wrong in 1..=3 {
            delay.wrong(1000 * wrong);
            assert!(delay.until_ms() <= 1000 * wrong, "{delay:?}");
        }
        delay.wrong(10_000);
        assert_eq!((delay.count(), delay.until_ms()), (4, 12_000));
        delay.right();
        assert_eq!(delay, Delay::default());
    }

    #[test]
    fn switching_off_does_not_help() {
        let mut delay = Delay::default();
        for _ in 0..7 {
            delay.wrong(90_000);
        }
        let again = Delay::kept(delay.count(), 500);
        assert_eq!((again.count(), again.until_ms()), (7, 500 + 16_000));
        // Nor does it come to an end of the numbers.
        let mut most = Delay::kept(u32::MAX, 0);
        most.wrong(0);
        assert_eq!((most.count(), most.until_ms()), (u32::MAX, 60_000));
    }
}
