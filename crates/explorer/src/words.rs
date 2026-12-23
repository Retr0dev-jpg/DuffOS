//! Sizes and dates, said the way people say them in the language in use, and
//! whether a file reads as text.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_fs::Timestamp;
use duffos_lang::{Moment, Plain, Say, Speaker, locale, tf, tr};

/// A size for a list, as the language in use writes it: "20 KB", "1.4 MB".
/// Parts of a KB count as a whole one, so that only an empty file is shown as
/// nothing.
pub fn size(bytes: u64) -> String {
    locale().size(bytes)
}

/// The same for a sentence that is said in English too.
#[derive(Clone, Copy, Debug)]
pub struct Size(pub u64);

impl Say for Size {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let size = to.locale().size(self.0);
        Plain(size).say(to)
    }
}

/// A size to the byte, for where it matters: "57,654 bytes".
pub fn exact_size(bytes: u64) -> String {
    match bytes {
        1 => String::from(tr("1 byte")),
        bytes => tf!("{count} bytes", count = locale().grouped(bytes)),
    }
}

/// A moment the disk knows, for the language to write.
fn moment(stamp: Timestamp) -> Moment {
    Moment {
        year: stamp.year,
        month: stamp.month,
        day: stamp.day,
        hour: stamp.hour,
        minute: stamp.minute,
    }
}

/// When something was last changed, for a list: "Today 12:50",
/// "Yesterday 08:15", "6 Dec 12:50", or "6 Dec 2025" for other years.
/// `now` is the time it is. Nothing is shown for a time that is not known.
pub fn date(stamp: Option<Timestamp>, now: Timestamp) -> String {
    stamp.map_or_else(String::new, |stamp| locale().when(&moment(stamp), &moment(now)))
}

/// A date and time in full: "6 December 2026, 12:50".
pub fn long_date(stamp: Option<Timestamp>) -> String {
    match stamp.map(moment) {
        Some(moment) => format!("{}, {}", locale().date_long(&moment), locale().time(&moment)),
        None => String::from(tr("not known")),
    }
}

/// Whether the start of a file reads as text: it is UTF-8 and holds none of
/// the bytes that only other kinds of files have. `sample` may end in the
/// middle of a character.
pub fn looks_like_text(sample: &[u8]) -> bool {
    if sample.contains(&0) {
        return false;
    }
    match core::str::from_utf8(sample) {
        Ok(_) => true,
        // Cut off in the middle of a character at the very end.
        Err(error) => error.error_len().is_none(),
    }
}
