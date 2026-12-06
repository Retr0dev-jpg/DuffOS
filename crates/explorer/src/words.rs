//! Sizes, dates and kinds of files, said the way people say them.

use alloc::format;
use alloc::string::String;

use duffos_fs::Timestamp;

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;

/// A size for a list: "20 KB", "1.4 MB". Parts of a KB count as a whole
/// one, so that only an empty file is shown as nothing.
pub fn size(bytes: u64) -> String {
    /// A number of units with one digit behind the point, which is left
    /// out from a hundred on.
    fn in_units(bytes: u64, unit: u64, name: &str) -> String {
        let tenths = (bytes * 10 + unit / 2) / unit;
        if tenths >= 1000 {
            format!("{} {name}", (tenths + 5) / 10)
        } else {
            format!("{}.{} {name}", tenths / 10, tenths % 10)
        }
    }
    match bytes {
        0 => String::from("0 KB"),
        bytes if bytes < MB => format!("{} KB", bytes.div_ceil(KB)),
        bytes if bytes < GB => in_units(bytes, MB, "MB"),
        bytes => in_units(bytes, GB, "GB"),
    }
}

/// A size to the byte, for where it matters: "57,654 bytes".
pub fn exact_size(bytes: u64) -> String {
    if bytes == 1 {
        return String::from("1 byte");
    }
    let digits = format!("{bytes}");
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped.push_str(" bytes");
    grouped
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn month_name(month: u8) -> &'static str {
    MONTHS.get(month.wrapping_sub(1) as usize).copied().unwrap_or("?")
}

/// Number of the day, counted from a day long ago. Only differences
/// between two of these numbers mean something.
fn day_number(stamp: Timestamp) -> i64 {
    // Years begin in March here, which puts the leap day at their end.
    let (year, month) = (stamp.year as i64, stamp.month as i64);
    let year = if month <= 2 { year - 1 } else { year };
    let month = (month + 9) % 12;
    year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + stamp.day as i64
}

/// When something was last changed, for a list: "Today 12:50",
/// "Yesterday 08:15", "6 Dec 12:50", or "6 Dec 2025" for other years.
/// `now` is the time it is. Nothing is shown for a time that is not known.
pub fn date(stamp: Option<Timestamp>, now: Timestamp) -> String {
    let Some(stamp) = stamp else {
        return String::new();
    };
    let clock = format!("{:02}:{:02}", stamp.hour, stamp.minute);
    let short_month = &month_name(stamp.month)[..month_name(stamp.month).len().min(3)];
    match day_number(now) - day_number(stamp) {
        0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        _ if stamp.year == now.year => format!("{} {short_month} {clock}", stamp.day),
        _ => format!("{} {short_month} {}", stamp.day, stamp.year),
    }
}

/// A date and time in full: "6 December 2026, 12:50".
pub fn long_date(stamp: Option<Timestamp>) -> String {
    match stamp {
        Some(stamp) => format!(
            "{} {} {}, {:02}:{:02}",
            stamp.day,
            month_name(stamp.month),
            stamp.year,
            stamp.hour,
            stamp.minute
        ),
        None => String::from("not known"),
    }
}

/// What kind of thing a file or a folder is, as far as its name tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Text,
    Picture,
    Other,
}

impl Kind {
    /// The kind of the thing with this name.
    pub fn of(name: &str, is_dir: bool) -> Kind {
        const TEXT: [&str; 12] = [
            "txt", "md", "log", "cfg", "ini", "csv", "rs", "toml", "json", "xml", "htm", "html",
        ];
        const PICTURES: [&str; 5] = ["bmp", "png", "jpg", "jpeg", "gif"];
        if is_dir {
            return Kind::Folder;
        }
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        let one_of = |endings: &[&str]| endings.iter().any(|known| ending.eq_ignore_ascii_case(known));
        if one_of(&TEXT) {
            Kind::Text
        } else if one_of(&PICTURES) {
            Kind::Picture
        } else {
            Kind::Other
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Folder => "Folder",
            Kind::Text => "Text file",
            Kind::Picture => "Picture",
            Kind::Other => "File",
        }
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
