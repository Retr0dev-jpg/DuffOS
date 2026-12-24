//! The characters of what is most likely a text.
//!
//! A file can hold anything. A byte that belongs to no character stands for
//! itself here: it is like no character, and it does not end the reading.

use core::cmp::Ordering;

use crate::glob::small;

/// The characters of some bytes, each with the bytes it is made of. `None`
/// is a byte that belongs to no character.
#[derive(Clone)]
pub(crate) struct Chars<'a>(pub &'a [u8]);

impl<'a> Iterator for Chars<'a> {
    type Item = (Option<char>, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let first = *self.0.first()?;
        let ch = if first.is_ascii() { Some(first as char) } else { long_character(self.0) };
        let (bytes, rest) = self.0.split_at(ch.map_or(1, char::len_utf8));
        self.0 = rest;
        Some((ch, bytes))
    }
}

/// The character at the beginning, if there is a whole one.
fn long_character(bytes: &[u8]) -> Option<char> {
    let bytes = &bytes[..bytes.len().min(4)];
    let valid = match core::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => core::str::from_utf8(&bytes[..error.valid_up_to()]).ok()?,
    };
    valid.chars().next()
}

/// The last character of some bytes.
pub(crate) fn last_character(bytes: &[u8]) -> Option<char> {
    (1..=bytes.len().min(4)).find_map(|count| {
        let mut chars = Chars(&bytes[bytes.len() - count..]);
        let (ch, _) = chars.next()?;
        ch.filter(|_| chars.0.is_empty())
    })
}

/// Compares two texts as if all their letters were small ones, or with
/// `large` capital ones. The two differ for the few signs that lie between
/// the capital and the small letters.
pub(crate) fn compare_any_case(first: &[u8], second: &[u8], large: bool) -> Ordering {
    let key = move |(ch, bytes): (Option<char>, &[u8])| match ch {
        Some(ch) if large => capital(ch) as u32,
        Some(ch) => small(ch) as u32,
        None => char::MAX as u32 + 1 + bytes[0] as u32,
    };
    Chars(first).map(key).cmp(Chars(second).map(key))
}

/// The capital letter of a letter that has one, and not two.
fn capital(ch: char) -> char {
    let mut capital = ch.to_uppercase();
    match (capital.next(), capital.next()) {
        (Some(capital), None) => capital,
        _ => ch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_that_are_no_text_stand_for_themselves() {
        let text = b"a\xc3\xbc\xff\xe2\x82\xac\xe2\x82";
        let chars: Vec<_> = Chars(text).collect();
        assert_eq!(
            chars,
            [
                (Some('a'), &b"a"[..]),
                (Some('\u{fc}'), b"\xc3\xbc"),
                (None, b"\xff"),
                (Some('\u{20ac}'), b"\xe2\x82\xac"),
                (None, b"\xe2"),
                (None, b"\x82"),
            ]
        );
        assert_eq!(Chars(b"").next(), None);
    }

    #[test]
    fn the_last_character_is_found_from_behind() {
        for text in ["a", "x\u{fc}", "\u{20ac}", "ab\u{1f600}"] {
            assert_eq!(last_character(text.as_bytes()), text.chars().last(), "{text}");
        }
        for bytes in [&b""[..], b"\xff", b"a\x80", b"\xc3"] {
            assert_eq!(last_character(bytes), None);
        }
    }

    #[test]
    fn letters_are_compared_without_their_size() {
        let compare = |first: &str, second: &str| compare_any_case(first.as_bytes(), second.as_bytes(), true);
        assert_eq!(compare("Abc", "aBC"), Ordering::Equal);
        assert_eq!(compare("\u{dc}ber", "\u{fc}BER"), Ordering::Equal);
        assert_eq!(compare("a", "B"), Ordering::Less);
        assert_eq!(compare("ab", "A"), Ordering::Greater);
        // "_" stands behind the capital letters and in front of the small.
        assert_eq!(compare("_", "z"), Ordering::Greater);
        assert_eq!(compare_any_case(b"_", b"Z", false), Ordering::Less);
        assert_eq!(compare_any_case(b"\xff", b"\xfe", false), Ordering::Greater);
        assert_eq!(compare_any_case(b"\xff", "\u{10ffff}".as_bytes(), false), Ordering::Greater);
    }
}
