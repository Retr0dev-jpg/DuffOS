//! ZIP archives.
//!
//! ```text
//! for each file:  a head, its name, its bytes (and behind them, from writers
//!                 that did not know it before, their checksum and length)
//! the directory:  for each file once more a head and its name, with all that
//!                 is known about it and the place of its bytes
//! the end:        where the directory is, and a comment
//! ```
//!
//! Numbers have their lowest byte first. What counts is the directory; what the
//! heads of the files say as well is not believed where the two differ, and an
//! archive whose files lie over each other is not read. Where 32 bits do not do,
//! the numbers are in a field of their own with 64 ("ZIP64").
//!
//! Read is what is stored or packed with deflate, which is nearly every
//! archive there is. What has a password, or was packed in another way, is
//! listed, and refused when it is to be unpacked.

mod read;
#[cfg(test)]
mod tests;
mod write;

use alloc::string::String;

use duffos_fs::Timestamp;
use duffos_net::time::Date;

pub use read::{extract, list};
pub use write::Writer;

/// What the parts begin with.
const LOCAL: u32 = 0x0403_4B50;
const DESCRIPTOR: u32 = 0x0807_4B50;
const CENTRAL: u32 = 0x0201_4B50;
const SIGNATURE: u32 = 0x0505_4B50;
const END: u32 = 0x0605_4B50;
const END_64: u32 = 0x0606_4B50;
const LOCATOR: u32 = 0x0706_4B50;

/// Their lengths, without names and other things of any length.
const LOCAL_BYTES: usize = 30;
const CENTRAL_BYTES: usize = 46;
const END_BYTES: usize = 22;
const END_64_BYTES: usize = 56;
const LOCATOR_BYTES: usize = 20;

/// The flags of a file that matter here: it has a password; its checksum and
/// lengths stand behind it; its name is UTF-8.
const ENCRYPTED: u16 = 1;
const DESCRIBED_BEHIND: u16 = 1 << 3;
const UTF_8: u16 = 1 << 11;
/// Two flags about the way a file is packed. In the oldest one ("implode") and in
/// LZMA nobody can unpack it without them.
const HOW_PACKED: u16 = 0b110;

/// The field with numbers of 64 bits, and the one with the name in UTF-8.
const EXTRA_64: u16 = 0x0001;
const EXTRA_NAME: u16 = 0x7075;

/// What stands in a field whose number is in the one with 64 bits.
const SEE_64: u32 = u32::MAX;
const SEE_64_SHORT: u16 = u16::MAX;

/// The oldest version of the format that can unpack what is written here, and
/// the oldest one that has numbers of 64 bits.
const VERSION: u16 = 20;
const VERSION_64: u16 = 45;

/// The attribute that MS-DOS has for a folder.
const FOLDER_ATTRIBUTE: u32 = 0x10;

/// The number of Unix among the systems. Its attributes are in the upper half:
/// what a thing is, and who may do what with it.
const UNIX: u8 = 3;
const UNIX_FILE: u32 = 0o100_644 << 16;
const UNIX_FOLDER: u32 = 0o040_755 << 16;

/// What the directory says about something that means nothing here, and something
/// to others. It goes along when the thing is taken over into another archive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Along {
    /// The system of whoever packed it, which says what the attributes mean.
    system: u8,
    /// Those of Unix say who may run a program, and what is a link.
    attributes: u32,
    /// Of the flags, those of [`HOW_PACKED`].
    flags: u16,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from(u16_at(bytes, at)) | u32::from(u16_at(bytes, at + 2)) << 16
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32_at(bytes, at)) | u64::from(u32_at(bytes, at + 4)) << 32
}

/// The characters behind ASCII on the first PCs. Names that are not UTF-8 are
/// in them.
#[rustfmt::skip]
const CODE_PAGE_437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»',
    '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧',
    '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
    'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩',
    '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

/// A name as text. A flag says which of the two it is, but the tools of other
/// systems forget to set it: macOS does, and `zip` on Linux. What is right
/// UTF-8 with a character beyond ASCII in it is hardly ever anything else.
fn text(name: &[u8]) -> String {
    match core::str::from_utf8(name) {
        Ok(name) => String::from(name),
        Err(_) => name
            .iter()
            .map(|&byte| match byte {
                0..0x80 => char::from(byte),
                0x80.. => CODE_PAGE_437[usize::from(byte - 0x80)],
            })
            .collect(),
    }
}

/// A time as MS-DOS packs it into two numbers: the day, and the time of day in
/// steps of two seconds. `None` for one there is not.
fn from_dos(day: u16, time: u16) -> Option<Timestamp> {
    let date = Date {
        year: 1980 + (day >> 9),
        month: (day >> 5 & 0xF) as u8,
        day: (day & 0x1F) as u8,
        hour: (time >> 11) as u8,
        minute: (time >> 5 & 0x3F) as u8,
        second: (time & 0x1F) as u8 * 2,
    };
    date.is_valid().then_some(crate::timestamp(date))
}

/// The other way. What such a time cannot say becomes the first one it can,
/// which is also what a file has whose time is not known.
fn to_dos(time: Option<Timestamp>) -> (u16, u16) {
    let time = time.filter(|time| (1980..1980 + 128).contains(&time.year)).unwrap_or(Timestamp::EPOCH);
    let day = (time.year - 1980) << 9 | u16::from(time.month) << 5 | u16::from(time.day);
    let of_day = u16::from(time.hour) << 11 | u16::from(time.minute) << 5 | u16::from(time.second / 2);
    (day, of_day)
}
