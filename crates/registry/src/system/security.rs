//! What concerns signing in: when the screen locks by itself, and who was the last one.
//! Only a user has the first, so there is no key for the whole computer: without accounts
//! there is no password to unlock it with.

use crate::Value;

/// After how many minutes in which nobody has touched the keyboard or the mouse the
/// screen is locked; 0 for never.
pub const LOCK_AFTER: &str = "user/security/lock after";

/// The number of the user who has signed in last: the panel begins with him.
pub const LAST_USER: &str = "system/security/last user";

/// How long that is if the user has said nothing, in minutes.
pub const LOCK_AFTER_DEFAULT: u32 = 10;
/// The longest there is: a day.
const LOCK_AFTER_MOST: i64 = 24 * 60;

/// The minutes that the value at [`LOCK_AFTER`] stands for. What is no such number does
/// not leave the computer open.
pub fn lock_after(value: Option<&Value>) -> u32 {
    let minutes = match value {
        Some(Value::Number(minutes)) => Some(*minutes),
        // The Registry Editor keeps what was a text a text.
        Some(Value::Text(text)) => text.parse().ok(),
        _ => None,
    };
    minutes.filter(|minutes| (0..=LOCK_AFTER_MOST).contains(minutes)).map_or(LOCK_AFTER_DEFAULT, |minutes| minutes as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_no_time_does_not_leave_the_computer_open() {
        let of = |text| lock_after(Some(&Value::parse(text).unwrap()));
        assert_eq!([of("0"), of("5"), of("\"30\""), of("1440")], [0, 5, 30, 1440]);
        assert_eq!([of("-1"), of("1441"), of("never"), of("no"), lock_after(None)], [LOCK_AFTER_DEFAULT; 5]);
        assert_eq!(crate::key::normalize(LOCK_AFTER).as_deref(), Ok("user/security/lock after"));
    }
}
