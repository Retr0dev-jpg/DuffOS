//! Amounts and spans of time, said the way people say them.

use alloc::format;
use alloc::string::{String, ToString};
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, say, shown, t};

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;

/// An amount of bytes: "0 bytes", "1 byte", "812 bytes", "20 KB",
/// "1.4 MB", "2.0 GB". One digit behind the point from a megabyte on,
/// left out from a hundred on.
#[derive(Clone, Copy, Debug)]
pub struct Amount(pub u64);

impl Say for Amount {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let (unit, name) = match self.0 {
            1 => return say!(to, "1 byte"),
            bytes if bytes < KB => return say!(to, "{count} bytes", count = Plain(bytes)),
            bytes if bytes < MB => return Plain(format_args!("{} KB", (bytes + KB / 2) / KB)).say(to),
            bytes if bytes < GB => (MB, "MB"),
            _ => (GB, "GB"),
        };
        let tenths = (u128::from(self.0) * 10 + u128::from(unit) / 2) / u128::from(unit);
        if tenths >= 1000 {
            Plain(format_args!("{} {name}", (tenths + 5) / 10)).say(to)
        } else {
            let number = to.locale().decimal(tenths as u64);
            Plain(format_args!("{number} {name}")).say(to)
        }
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// What goes over the cable in a second: "0 bytes/s", "35 KB/s".
#[derive(Clone, Copy, Debug)]
pub struct Rate(pub u64);

impl Say for Rate {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        Amount(self.0).say(to)?;
        Plain("/s").say(to)
    }
}

/// A span of time from its seconds, in its two largest parts: "45 s",
/// "5 min", "1 h", "1 h 30 min", "2 d 3 h".
#[derive(Clone, Copy, Debug)]
pub struct Span(pub u32);

impl Say for Span {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let seconds = self.0;
        // Hours, minutes and seconds have signs that are the same everywhere;
        // a day has none.
        let parts = [
            (seconds / 86_400, t!("d|days")),
            (seconds % 86_400 / 3600, "h"),
            (seconds % 3600 / 60, "min"),
            (seconds % 60, "s"),
        ];
        let first = parts.iter().position(|(number, _)| *number > 0).unwrap_or(parts.len() - 1);
        for (index, (number, sign)) in parts.into_iter().enumerate().skip(first).take(2) {
            if index > first {
                if number == 0 {
                    break;
                }
                Plain(" ").say(to)?;
            }
            Plain(format_args!("{number} ")).say(to)?;
            Word(sign).say(to)?;
        }
        Ok(())
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A [`Span`] in English, for the log.
pub fn span(seconds: u32) -> String {
    Span(seconds).to_string()
}

/// The same in the language in use.
pub fn span_shown(seconds: u32) -> String {
    shown(&Span(seconds)).to_string()
}

/// A count with its thing: "1 frame", "3 frames".
pub fn count(number: u64, one: &str, many: &str) -> String {
    if number == 1 { format!("1 {one}") } else { format!("{number} {many}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        let amount = |bytes| Amount(bytes).to_string();
        let rate = |bytes| shown(&Rate(bytes)).to_string();
        assert_eq!(amount(0), "0 bytes");
        assert_eq!(amount(1), "1 byte");
        assert_eq!(amount(812), "812 bytes");
        assert_eq!(amount(1023), "1023 bytes");
        assert_eq!(amount(1024), "1 KB");
        assert_eq!(amount(20 * 1024 + 100), "20 KB");
        assert_eq!(amount(1024 * 1024 - 1), "1024 KB");
        assert_eq!(amount(1024 * 1024), "1.0 MB");
        assert_eq!(amount(1_500_000), "1.4 MB");
        assert_eq!(amount(150 * 1024 * 1024), "150 MB");
        assert_eq!(amount(2 * 1024 * 1024 * 1024), "2.0 GB");
        assert_eq!(amount(u64::MAX), "17179869184 GB");
        assert_eq!(rate(35 * 1024), "35 KB/s");
        assert_eq!(rate(0), "0 bytes/s");
    }

    #[test]
    fn spans() {
        assert_eq!(span(0), "0 s");
        assert_eq!(span(45), "45 s");
        assert_eq!(span(60), "1 min");
        assert_eq!(span(75), "1 min 15 s");
        assert_eq!(span(300), "5 min");
        assert_eq!(span(3600), "1 h");
        assert_eq!(span(5400), "1 h 30 min");
        assert_eq!(span(86_400), "1 d");
        assert_eq!(span(2 * 86_400 + 3 * 3600 + 59), "2 d 3 h");
        assert_eq!(span(u32::MAX), "49710 d 6 h");
        assert_eq!(span_shown(2 * 86_400 + 3 * 3600), "2 d 3 h");
    }

    #[test]
    fn counts() {
        assert_eq!(count(0, "frame", "frames"), "0 frames");
        assert_eq!(count(1, "frame", "frames"), "1 frame");
        assert_eq!(count(3, "frame", "frames"), "3 frames");
    }
}
