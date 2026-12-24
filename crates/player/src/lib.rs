//! What a player of music does behind its window: [`deck`] is the way from the files to what
//! is heard, [`list`] what comes one after the other, and [`player`] puts the two together.
//!
//! None of them has to do with a window or with the system, so all are tested on the computer
//! that builds DuffOS. The program is `player.app`.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod deck;
pub mod list;
pub mod player;
#[cfg(test)]
mod testing;

/// Reading the files, as whoever has a player needs it.
pub use duffos_media::{Bytes, Info, MediaError, Source, Stop, open};

use alloc::format;
use alloc::string::String;

/// A length of time as a player shows it: `1:07`, or `1:01:07` from an hour on.
pub fn time(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::time;

    #[test]
    fn times() {
        let times = [0, 999, 1000, 67_000, 600_000, 3_599_999, 3_600_000, 3_667_000, 36_000_000].map(time);
        assert_eq!(times, ["0:00", "0:00", "0:01", "1:07", "10:00", "59:59", "1:00:00", "1:01:07", "10:00:00"]);
    }
}
