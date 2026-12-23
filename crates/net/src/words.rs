//! Amounts and spans of time, said the way people say them.

use alloc::format;
use alloc::string::String;

use duffos_lang::tr;

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;

/// An amount of bytes: "0 bytes", "1 byte", "812 bytes", "20 KB",
/// "1.4 MB", "2.0 GB". One digit behind the point from a megabyte on,
/// left out from a hundred on.
pub fn amount(bytes: u64) -> String {
    fn in_units(bytes: u64, unit: u64, name: &str) -> String {
        let tenths = (bytes as u128 * 10 + unit as u128 / 2) / unit as u128;
        if tenths >= 1000 {
            format!("{} {name}", (tenths + 5) / 10)
        } else {
            format!("{}.{} {name}", tenths / 10, tenths % 10)
        }
    }
    match bytes {
        1 => String::from("1 byte"),
        bytes if bytes < KB => format!("{bytes} bytes"),
        bytes if bytes < MB => format!("{} KB", (bytes + KB / 2) / KB),
        bytes if bytes < GB => in_units(bytes, MB, "MB"),
        bytes => in_units(bytes, GB, "GB"),
    }
}

/// What went over the cable in a second: "0 bytes/s", "35 KB/s".
pub fn rate(bytes_a_second: u64) -> String {
    format!("{}/s", amount(bytes_a_second))
}

/// A span of time from its seconds, in its two largest parts: "45 s",
/// "5 min", "1 h", "1 h 30 min", "2 d 3 h".
pub fn span(seconds: u32) -> String {
    in_parts(seconds, "d")
}

/// The same in the language in use. Hours, minutes and seconds have signs that
/// are the same everywhere; a day has none.
pub fn span_shown(seconds: u32) -> String {
    in_parts(seconds, tr("d|days"))
}

fn in_parts(seconds: u32, day: &str) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds % 86_400 / 3600, seconds % 3600 / 60);
    let two = |large: u32, large_name: &str, small: u32, small_name: &str| {
        if small == 0 {
            format!("{large} {large_name}")
        } else {
            format!("{large} {large_name} {small} {small_name}")
        }
    };
    if days > 0 {
        two(days, day, hours, "h")
    } else if hours > 0 {
        two(hours, "h", minutes, "min")
    } else if minutes > 0 {
        two(minutes, "min", seconds % 60, "s")
    } else {
        format!("{seconds} s")
    }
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
        assert_eq!(in_parts(2 * 86_400 + 3 * 3600, "g"), "2 g 3 h");
    }

    #[test]
    fn counts() {
        assert_eq!(count(0, "frame", "frames"), "0 frames");
        assert_eq!(count(1, "frame", "frames"), "1 frame");
        assert_eq!(count(3, "frame", "frames"), "3 frames");
    }
}
