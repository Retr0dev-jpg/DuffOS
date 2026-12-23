//! Which backups are kept when nobody has said otherwise.

use alloc::vec::Vec;

use duffos_fs::Timestamp;
use duffos_net::time::Date;

const DAY: i64 = 24 * 60 * 60;
/// Of the last days all are kept,
const ALL: i64 = 7 * DAY;
/// of the weeks up to here the last one of each, and of the months before that.
const WEEKLY: i64 = 8 * 7 * DAY;

/// Seconds since 1970, for a time there is.
pub(crate) fn seconds(time: Timestamp) -> Option<i64> {
    let Timestamp { year, month, day, hour, minute, second } = time;
    Date { year, month, day, hour, minute, second }.to_seconds()
}

/// The week a moment is in. It begins on a Monday; the first day of 1970 was a
/// Thursday.
fn week(seconds: i64) -> i64 {
    (seconds.div_euclid(DAY) + 3).div_euclid(7)
}

/// Says of each of the backups made at these times whether it is kept: all of the
/// last seven days, the last one of each week for eight weeks, and the last one of
/// each month before that. The last one of all is always kept, and so is one that
/// was made later than `now`: then a clock is or was wrong, and nothing can be told
/// from it.
///
/// Whoever does this every day ends up with nearly the same as if it was done once. The last
/// day of a month can be in the middle of a week, and is gone with that week before the
/// month counts; then an earlier one of the month is left.
pub fn keep(made: &[Timestamp], now: Timestamp) -> Vec<bool> {
    let last = made.iter().max();
    let is_last_of_its = |time: &Timestamp, same: &dyn Fn(&Timestamp) -> bool| {
        !made.iter().any(|other| other > time && same(other))
    };
    made.iter()
        .map(|time| {
            let (Some(at), Some(now)) = (seconds(*time), seconds(now)) else {
                return true;
            };
            let age = now - at;
            if Some(time) == last || age <= ALL {
                true
            } else if age <= WEEKLY {
                is_last_of_its(time, &|other| seconds(*other).is_some_and(|other| week(other) == week(at)))
            } else {
                is_last_of_its(time, &|other| (other.year, other.month) == (time.year, time.month))
            }
        })
        .collect()
}
