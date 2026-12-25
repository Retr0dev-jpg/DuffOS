//! Where new versions come from, as the registry has it.
//!
//! Four values under `system/update`, for DuffOS and for the programs alike, and one
//! that every user has for himself. `update.app` works with them; the program of the
//! desktop looks at them to know when the daily check is due ([`is_due`]).

use alloc::format;
use alloc::string::String;

/// The address of the folder with the catalogue, `https://example.org/duffos` for one.
/// While it is missing or empty nothing is ever fetched.
pub const SOURCE: &str = "system/update/source";
/// Whether the computer looks for new versions once a day by itself: yes or no. It does
/// not where nothing is set.
pub const CHECK: &str = "system/update/check";
/// When a catalogue was last fetched that could be used, in UTC: `2027-01-15 14:30`.
pub const LAST_CHECK: &str = "system/update/last check";
/// The date of the newest catalogue that was seen. None that is older is used.
pub const LAST_CATALOGUE: &str = "system/update/last catalogue";
/// The branch all of these are in.
pub const BRANCH: &str = "system/update";
/// The new versions that the user was told of by a notification, so that nobody hears of
/// one twice: `system 0.8.0, words 1.2.0`.
pub const TOLD: &str = "apps/update/told";

/// The catalogue in the folder that [`SOURCE`] names, and the file with its signature.
pub const CATALOGUE: &str = "catalogue.txt";
pub const SIGNATURES: &str = "catalogue.sig";

/// How long after a check the next one is due.
pub const DAY_SECONDS: u64 = 24 * 60 * 60;

/// The address of a file in the folder at `source`. A path in a catalogue is one of these
/// files, with folders of its own.
pub fn address_of(source: &str, file: &str) -> String {
    format!("{}/{file}", source.trim().trim_end_matches('/'))
}

/// Whether the daily check is due, at `now` seconds, if the last one was at `last`. A
/// clock that was wrong and has been put right can have left a time that is yet to come:
/// then nobody knows how long ago it was.
pub fn is_due(now: u64, last: Option<u64>) -> bool {
    last.is_none_or(|last| last > now || now - last >= DAY_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key;

    #[test]
    fn the_keys_are_in_their_form() {
        for name in [SOURCE, CHECK, LAST_CHECK, LAST_CATALOGUE, TOLD] {
            assert_eq!(key::normalize(name).as_deref(), Ok(name));
        }
        for name in [SOURCE, CHECK, LAST_CHECK, LAST_CATALOGUE] {
            assert!(key::is_under(name, BRANCH), "{name}");
        }
    }

    #[test]
    fn a_file_lies_in_the_folder_of_the_catalogue() {
        for source in ["https://example.org/duffos", "https://example.org/duffos/", " https://example.org/duffos// "] {
            assert_eq!(address_of(source, CATALOGUE), "https://example.org/duffos/catalogue.txt", "{source:?}");
        }
        assert_eq!(address_of("http://updates.lab", "a/a-1.0.duff"), "http://updates.lab/a/a-1.0.duff");
    }

    #[test]
    fn a_check_is_due_after_a_day() {
        let now = 1_800_000_000;
        assert!(is_due(now, None));
        assert!(!is_due(now, Some(now)));
        assert!(!is_due(now, Some(now - DAY_SECONDS + 1)));
        assert!(is_due(now, Some(now - DAY_SECONDS)));
        assert!(is_due(now, Some(now + 60)));
    }
}
