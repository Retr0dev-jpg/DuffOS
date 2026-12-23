//! Names: segments of four letters, paths of them, and the numbers that stand
//! for the name of a device.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

/// One part of a name: four letters, short ones filled up with `_`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seg(pub [u8; 4]);

impl Seg {
    /// A segment from one to four letters, digits and `_`, the first being no
    /// digit. Small letters become large ones, as other systems take them.
    pub fn parse(text: &str) -> Option<Seg> {
        let bytes = text.as_bytes();
        if bytes.is_empty() || bytes.len() > 4 {
            return None;
        }
        let mut letters = [b'_'; 4];
        for (at, &byte) in bytes.iter().enumerate() {
            letters[at] = byte.to_ascii_uppercase();
        }
        let good = letters.iter().enumerate().all(|(at, &letter)| allowed(letter, at));
        good.then_some(Seg(letters))
    }

    /// A segment as it stands in a table. What is no letter there becomes a
    /// `*`, so that the name can be used and shown; the second value says
    /// whether that was necessary. Other systems do the same.
    pub fn from_table(mut letters: [u8; 4]) -> (Seg, bool) {
        let mut repaired = false;
        for (at, letter) in letters.iter_mut().enumerate() {
            if !allowed(*letter, at) {
                *letter = b'*';
                repaired = true;
            }
        }
        (Seg(letters), repaired)
    }
}

fn allowed(letter: u8, at: usize) -> bool {
    letter.is_ascii_uppercase() || letter == b'_' || (at > 0 && letter.is_ascii_digit())
}

/// Without the letters that only fill it up: `_SB_` is shown as `_SB`.
impl fmt::Display for Seg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let used = self.0.iter().rposition(|&letter| letter != b'_').map_or(1, |last| last + 1);
        self.0.iter().take(used).try_for_each(|&letter| f.write_char(char::from(letter)))
    }
}

impl fmt::Debug for Seg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Where a path begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Where the one who uses it stands.
    Here,
    /// At the root: `\`.
    Root,
    /// So many levels above: one for each `^`.
    Up(u32),
}

/// A name with its way: `\_SB.PCI0.LPCB`, `^^FOO`, `_STA`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    pub start: Start,
    pub segs: Vec<Seg>,
}

impl Path {
    /// Reads a path as people write it.
    pub fn parse(text: &str) -> Option<Path> {
        let (start, rest) = match text.strip_prefix('\\') {
            Some(rest) => (Start::Root, rest),
            None => {
                let rest = text.trim_start_matches('^');
                match u32::try_from(text.len() - rest.len()).ok()? {
                    0 => (Start::Here, rest),
                    up => (Start::Up(up), rest),
                }
            }
        };
        if rest.is_empty() {
            return (start != Start::Here).then_some(Path { start, segs: Vec::new() });
        }
        let segs = rest.split('.').map(Seg::parse).collect::<Option<Vec<Seg>>>()?;
        Some(Path { start, segs })
    }

    /// Whether the name is looked for further up if it is not here. Only a
    /// single segment is; a way that somebody has written down is meant as it is.
    pub(crate) fn is_searched_for(&self) -> bool {
        self.start == Start::Here && self.segs.len() == 1
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.start {
            Start::Here => {}
            Start::Root => f.write_char('\\')?,
            // A table can ask for any number of them; a line of the log cannot.
            Start::Up(levels @ ..=8) => (0..levels).try_for_each(|_| f.write_char('^'))?,
            Start::Up(levels) => write!(f, "^({levels})")?,
        }
        for (at, seg) in self.segs.iter().enumerate() {
            if at > 0 {
                f.write_char('.')?;
            }
            write!(f, "{seg}")?;
        }
        Ok(())
    }
}

/// The name of a device from the number most tables keep instead: three
/// letters of five bits each and four hexadecimal digits, `PNP0C0A`. The bytes
/// stand the other way round than those of a number.
pub fn eisa_text(id: u32) -> String {
    let id = id.swap_bytes();
    let mut text = String::with_capacity(7);
    for shift in [26, 21, 16] {
        // Five bits make 32 letters and there are 26: what is no letter is
        // shown as the character that follows in the table of characters.
        text.push(char::from(b'@' + ((id >> shift) & 0x1f) as u8));
    }
    for shift in [12, 8, 4, 0] {
        text.push(char::from_digit((id >> shift) & 0xf, 16).unwrap_or('0').to_ascii_uppercase());
    }
    text
}

/// The number that stands for a name like `PNP0C0A`.
pub fn eisa_id(text: &str) -> Option<u32> {
    let bytes = text.as_bytes();
    if bytes.len() != 7 {
        return None;
    }
    let mut id = 0;
    for &letter in &bytes[..3] {
        if !letter.is_ascii_uppercase() {
            return None;
        }
        id = id << 5 | u32::from(letter - b'@');
    }
    for &digit in &bytes[3..] {
        id = id << 4 | char::from(digit).to_digit(16)?;
    }
    Some(id.swap_bytes())
}

/// A number of 128 bits that names what a method like `_DSM` is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uuid(pub [u8; 16]);

impl Uuid {
    /// Reads the usual form, `C4EB40A0-6CD2-11E2-BCFD-0800200C9A66`. In a table
    /// the first three groups have their lowest byte first, the others not.
    pub fn parse(text: &str) -> Option<Uuid> {
        const ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
        let text = text.as_bytes();
        if text.len() != 36 || [8, 13, 18, 23].iter().any(|&at| text[at] != b'-') {
            return None;
        }
        let mut digits = text.iter().filter(|&&letter| letter != b'-').map(|&letter| char::from(letter).to_digit(16));
        let mut bytes = [0u8; 16];
        for place in ORDER {
            bytes[place] = (digits.next()?? << 4 | digits.next()??) as u8;
        }
        digits.next().is_none().then_some(Uuid(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn names_are_read_and_shown_as_people_write_them() {
        for text in ["\\", "\\_SB", "\\_SB.PCI0.LPCB", "_STA", "^FOO", "^^A.B1", "^"] {
            assert_eq!(Path::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Path::parse("\\_sb.pci0"), Path::parse("\\_SB.PCI0"));
        assert_eq!(Path::parse("_SB_"), Path::parse("_SB"));
        assert_eq!(Path::parse("____").unwrap().to_string(), "_");
        for text in ["", ".", "A..B", "TOOLONG", "1ABC", "A B", "\\\\A", "\\^A", "A.", "\u{e8}"] {
            assert_eq!(Path::parse(text), None, "{text}");
        }
    }

    #[test]
    fn many_steps_upwards_are_shown_as_a_number() {
        let path = Path { start: Start::Up(1000), segs: alloc::vec![Seg(*b"FOO_")] };
        assert_eq!(path.to_string(), "^(1000)FOO");
    }

    #[test]
    fn what_is_no_letter_in_a_table_is_replaced() {
        assert_eq!(Seg::from_table(*b"AB1_"), (Seg(*b"AB1_"), false));
        assert_eq!(Seg::from_table([b'A', 0, b'\n', b'z']), (Seg(*b"A***"), true));
        assert_eq!(Seg::from_table(*b"1ABC"), (Seg(*b"*ABC"), true));
    }

    #[test]
    fn numbers_stand_for_names_of_devices() {
        for (text, id) in [("PNP0C0A", 0x0a0c_d041), ("PNP0A08", 0x080a_d041), ("PNP0C0F", 0x0f0c_d041)] {
            assert_eq!(eisa_id(text), Some(id));
            assert_eq!(eisa_text(id), text);
        }
        assert_eq!(eisa_id("ACPI0003"), None);
        assert_eq!(eisa_id("pnp0C0A"), None);
        assert_eq!(eisa_id("PNP0C0X"), None);
        // Whatever the number is, seven characters come out that can be shown.
        for id in [0, u32::MAX, 0x8000_0000] {
            let text = eisa_text(id);
            assert!(text.len() == 7 && text.bytes().all(|byte| byte.is_ascii_graphic()), "{text}");
        }
    }

    #[test]
    fn a_uuid_has_its_first_groups_the_other_way_round() {
        let uuid = Uuid::parse("33DB4D5B-1FF7-401C-9657-7441C03DD766").unwrap();
        let bytes = [0x5b, 0x4d, 0xdb, 0x33, 0xf7, 0x1f, 0x1c, 0x40, 0x96, 0x57, 0x74, 0x41, 0xc0, 0x3d, 0xd7, 0x66];
        assert_eq!(uuid.0, bytes);
        assert_eq!(Uuid::parse("33db4d5b-1ff7-401c-9657-7441c03dd766"), Some(uuid));
        for text in ["", "33DB4D5B1FF7401C96577441C03DD766", "33DB4D5B-1FF7-401C-9657-7441C03DD76G", "33DB4D5B-1FF7-401C-9657-7441C03DD76--"] {
            assert_eq!(Uuid::parse(text), None, "{text}");
        }
        assert_eq!(Uuid::parse("33DB4D5B-1FF7-401C-9657-7441C03D--66"), None);
    }
}
