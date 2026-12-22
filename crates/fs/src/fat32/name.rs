//! File names: validation, 8.3 short names and their checksum.
//!
//! Every FAT directory entry has an 8.3 "short" name: up to eight characters,
//! optionally followed by an extension of up to three, stored as 11 bytes
//! padded with spaces and without the dot. Names that do not fit this form
//! get additional long-name entries, plus a generated short alias such as
//! `LONGFI~1.TXT`.

use alloc::string::String;

use crate::FsError;

/// Longest name FAT can store, in UTF-16 code units.
pub const MAX_NAME_UNITS: usize = 255;

/// Entry flag: the base of the short name is stored in lower case.
pub const CASE_LOWER_BASE: u8 = 0x08;
/// Entry flag: the extension of the short name is stored in lower case.
pub const CASE_LOWER_EXTENSION: u8 = 0x10;

/// Checks that `name` can be used for a new file or folder.
pub fn validate(name: &str) -> Result<(), FsError> {
    if name.is_empty() || name == "." || name == ".." {
        return Err(FsError::InvalidName);
    }
    if name.encode_utf16().count() > MAX_NAME_UNITS {
        return Err(FsError::NameTooLong);
    }
    // Other systems silently drop leading spaces and trailing spaces or
    // dots; refusing them avoids names that cannot be typed back.
    if name.starts_with(' ') || name.ends_with(' ') || name.ends_with('.') {
        return Err(FsError::InvalidName);
    }
    let forbidden = |ch: char| ch < ' ' || ch == '\u{7F}' || matches!(ch, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|');
    if name.chars().any(forbidden) {
        return Err(FsError::InvalidName);
    }
    Ok(())
}

/// Whether a byte may appear in a short name (upper case form).
fn is_short_char(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte.is_ascii_digit() || b"$%'-_@~`!(){}^#&".contains(&byte)
}

/// The name of a volume as it is stored: up to 11 of the characters of a
/// short name, or blanks, but not a blank in front. Small letters become
/// capitals, because there is nothing that would say that they are small.
/// `None` for a name that cannot be stored.
pub fn volume_label(text: &str) -> Option<[u8; 11]> {
    let mut label = [b' '; 11];
    if text.is_empty() || text.starts_with(' ') || text.len() > label.len() {
        return None;
    }
    for (place, byte) in label.iter_mut().zip(text.bytes()) {
        let upper = byte.to_ascii_uppercase();
        if upper != b' ' && !is_short_char(upper) {
            return None;
        }
        *place = upper;
    }
    Some(label)
}

/// Checksum of a short name, stored in each long-name entry that belongs to it.
pub fn checksum(short: &[u8; 11]) -> u8 {
    short
        .iter()
        .fold(0u8, |sum, &byte| ((sum & 1) << 7).wrapping_add(sum >> 1).wrapping_add(byte))
}

/// Expresses `name` as a short name if that loses nothing: the name fits the
/// 8.3 form and each of its two parts is entirely upper case or entirely
/// lower case (which the case flags record). Returns the 11-byte name and the
/// case flags.
pub fn as_short_name(name: &str) -> Option<([u8; 11], u8)> {
    if !name.is_ascii() {
        return None;
    }
    let (base, extension) = match name.rfind('.') {
        Some(index) => (&name[..index], &name[index + 1..]),
        None => (name, ""),
    };
    let has_dot = base.len() != name.len();
    if base.is_empty() || base.len() > 8 || extension.len() > 3 || (has_dot && extension.is_empty()) {
        return None;
    }

    let mut short = [b' '; 11];
    let mut flags = 0;
    for (part, offset, flag) in [(base, 0, CASE_LOWER_BASE), (extension, 8, CASE_LOWER_EXTENSION)] {
        let has_lower = part.bytes().any(|byte| byte.is_ascii_lowercase());
        let has_upper = part.bytes().any(|byte| byte.is_ascii_uppercase());
        if has_lower && has_upper {
            return None;
        }
        if has_lower {
            flags |= flag;
        }
        for (index, byte) in part.bytes().enumerate() {
            let upper = byte.to_ascii_uppercase();
            if !is_short_char(upper) {
                return None;
            }
            short[offset + index] = upper;
        }
    }
    Some((short, flags))
}

/// Generates a short alias (`BASE~N.EXT`) for a name that needs long-name
/// entries. `taken` tells whether a candidate is already used in the folder.
pub fn generate_short_name(name: &str, taken: impl Fn(&[u8; 11]) -> bool) -> Option<[u8; 11]> {
    // Characters that cannot appear in a short name become underscores;
    // spaces and dots (other than the one before the extension) are dropped.
    let clean = |text: &str, limit: usize| -> ([u8; 8], usize) {
        let mut out = [b' '; 8];
        let mut len = 0;
        for ch in text.chars() {
            if len == limit {
                break;
            }
            if ch == ' ' || ch == '.' {
                continue;
            }
            let upper = if ch.is_ascii() { (ch as u8).to_ascii_uppercase() } else { b'_' };
            out[len] = if is_short_char(upper) { upper } else { b'_' };
            len += 1;
        }
        (out, len)
    };

    let trimmed = name.trim_start_matches('.');
    let (base_text, extension_text) = match trimmed.rfind('.') {
        Some(index) => (&trimmed[..index], &trimmed[index + 1..]),
        None => (trimmed, ""),
    };
    let (mut base, mut base_len) = clean(base_text, 8);
    if base_len == 0 {
        base[0] = b'_';
        base_len = 1;
    }
    let (extension, _) = clean(extension_text, 3);

    for number in 1..=999_999u32 {
        // "~" plus the decimal digits of the number.
        let mut digits = [0u8; 6];
        let mut digit_count = 0;
        let mut rest = number;
        while rest > 0 {
            digits[digit_count] = b'0' + (rest % 10) as u8;
            digit_count += 1;
            rest /= 10;
        }
        let keep = base_len.min(7 - digit_count);
        let mut candidate = [b' '; 11];
        candidate[..keep].copy_from_slice(&base[..keep]);
        candidate[keep] = b'~';
        for index in 0..digit_count {
            candidate[keep + 1 + index] = digits[digit_count - 1 - index];
        }
        candidate[8..11].copy_from_slice(&extension[..3]);
        if !taken(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Text form of a short name, applying the lower-case flags.
pub fn short_name_to_string(short: &[u8; 11], case_flags: u8) -> String {
    let decode = |byte: u8, lower: bool| -> char {
        match byte {
            // Bytes above ASCII depend on a DOS code page DuffOS does not have.
            0x80..=0xFF => '?',
            _ if lower => byte.to_ascii_lowercase() as char,
            _ => byte as char,
        }
    };
    let mut name = String::new();
    let base_end = short[..8].iter().rposition(|&byte| byte != b' ').map_or(0, |index| index + 1);
    for (index, &byte) in short[..base_end].iter().enumerate() {
        // 0x05 stands for a leading 0xE5, which would mark a deleted entry.
        let byte = if index == 0 && byte == 0x05 { 0xE5 } else { byte };
        name.push(decode(byte, case_flags & CASE_LOWER_BASE != 0));
    }
    let extension_end = short[8..].iter().rposition(|&byte| byte != b' ').map_or(0, |index| index + 1);
    if extension_end > 0 {
        name.push('.');
        for &byte in &short[8..8 + extension_end] {
            name.push(decode(byte, case_flags & CASE_LOWER_EXTENSION != 0));
        }
    }
    name
}

/// Compares two names the way FAT does: without regard to case.
pub fn names_equal(a: &str, b: &str) -> bool {
    let mut a = a.chars().flat_map(char::to_lowercase);
    let mut b = b.chars().flat_map(char::to_lowercase);
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (x, y) if x != y => return false,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation() {
        for good in ["a", "readme.txt", "my folder", ".gitkeep", "a.b.c", "x~1", "caf\u{e9}", "A".repeat(255).as_str()] {
            assert_eq!(validate(good), Ok(()), "{good:?}");
        }
        for bad in ["", ".", "..", " x", "x ", "x.", "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "a\tb", "a\u{7f}b"] {
            assert_eq!(validate(bad), Err(FsError::InvalidName), "{bad:?}");
        }
        assert_eq!(validate(&"A".repeat(256)), Err(FsError::NameTooLong));
        // The limit counts UTF-16 units: this character needs two of them.
        assert_eq!(validate(&"\u{1F600}".repeat(127)), Ok(()));
        assert_eq!(validate(&"\u{1F600}".repeat(128)), Err(FsError::NameTooLong));
    }

    #[test]
    fn names_of_volumes() {
        assert_eq!(volume_label("DUFFOS"), Some(*b"DUFFOS     "));
        assert_eq!(volume_label("DuffOS-EFI"), Some(*b"DUFFOS-EFI "));
        assert_eq!(volume_label("MY STICK 01"), Some(*b"MY STICK 01"));
        for bad in ["", " X", "TWELVE CHARS", "A.B", "A/B", "caf\u{e9}", "A+B", "A\tB"] {
            assert_eq!(volume_label(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn checksum_reference() {
        // Value computed with the algorithm from the FAT specification.
        let mut sum = 0u8;
        for &byte in b"README  TXT" {
            sum = (if sum & 1 != 0 { 0x80u8 } else { 0 }).wrapping_add(sum >> 1).wrapping_add(byte);
        }
        assert_eq!(checksum(b"README  TXT"), sum);
        assert_ne!(checksum(b"README  TXT"), checksum(b"README  TXU"));
    }

    #[test]
    fn short_names_that_need_no_long_entry() {
        assert_eq!(as_short_name("README.TXT"), Some((*b"README  TXT", 0)));
        assert_eq!(as_short_name("readme.txt"), Some((*b"README  TXT", CASE_LOWER_BASE | CASE_LOWER_EXTENSION)));
        assert_eq!(as_short_name("README.txt"), Some((*b"README  TXT", CASE_LOWER_EXTENSION)));
        assert_eq!(as_short_name("docs"), Some((*b"DOCS       ", CASE_LOWER_BASE)));
        assert_eq!(as_short_name("A"), Some((*b"A          ", 0)));
        assert_eq!(as_short_name("12345678.123"), Some((*b"12345678123", 0)));
        assert_eq!(as_short_name("X-1_$.~"), Some((*b"X-1_$   ~  ", 0)));
    }

    #[test]
    fn names_that_need_a_long_entry() {
        for name in ["ReadMe.txt", "123456789", "a.html", "a b", "a.b.c", ".gitkeep", "x.", "caf\u{e9}", "a+b", "a,b", "a;b", "a=b", "a[b]"] {
            assert_eq!(as_short_name(name), None, "{name:?}");
        }
    }

    #[test]
    fn alias_generation() {
        let free = |_: &[u8; 11]| false;
        assert_eq!(generate_short_name("My Document.html", free), Some(*b"MYDOCU~1HTM"));
        assert_eq!(generate_short_name("ReadMe.txt", free), Some(*b"README~1TXT"));
        assert_eq!(generate_short_name(".gitkeep", free), Some(*b"GITKEE~1   "));
        assert_eq!(generate_short_name("a.b.c", free), Some(*b"AB~1    C  "));
        assert_eq!(generate_short_name("caf\u{e9}+x", free), Some(*b"CAF__X~1   "));
        assert_eq!(generate_short_name("\u{4e2d}", free), Some(*b"_~1        "));
        assert_eq!(generate_short_name("... ...x", free), Some(*b"_~1     X  "));
    }

    #[test]
    fn alias_numbers_count_up_and_shorten_the_base() {
        let taken_up_to = |limit: u32| {
            move |candidate: &[u8; 11]| {
                let text = core::str::from_utf8(&candidate[..8]).unwrap().trim_end();
                let number: u32 = text[text.find('~').unwrap() + 1..].parse().unwrap();
                number <= limit
            }
        };
        assert_eq!(generate_short_name("longfilename.txt", taken_up_to(0)), Some(*b"LONGFI~1TXT"));
        assert_eq!(generate_short_name("longfilename.txt", taken_up_to(8)), Some(*b"LONGFI~9TXT"));
        assert_eq!(generate_short_name("longfilename.txt", taken_up_to(9)), Some(*b"LONGF~10TXT"));
        assert_eq!(generate_short_name("longfilename.txt", taken_up_to(99)), Some(*b"LONG~100TXT"));
        assert_eq!(generate_short_name("longfilename.txt", taken_up_to(99_999)), Some(*b"L~100000TXT"));
        assert_eq!(generate_short_name("x y", |_| true), None);
    }

    #[test]
    fn short_name_text() {
        assert_eq!(short_name_to_string(b"README  TXT", 0), "README.TXT");
        assert_eq!(short_name_to_string(b"README  TXT", CASE_LOWER_BASE), "readme.TXT");
        assert_eq!(short_name_to_string(b"README  TXT", CASE_LOWER_BASE | CASE_LOWER_EXTENSION), "readme.txt");
        assert_eq!(short_name_to_string(b"DOCS       ", 0), "DOCS");
        assert_eq!(short_name_to_string(b"A B        ", 0), "A B");
        assert_eq!(short_name_to_string(b".          ", 0), ".");
        assert_eq!(short_name_to_string(b"..         ", 0), "..");
        assert_eq!(short_name_to_string(&[0x05, b'A', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' '], 0), "?A");
    }

    #[test]
    fn case_insensitive_comparison() {
        assert!(names_equal("ReadMe.TXT", "readme.txt"));
        assert!(names_equal("CAF\u{c9}", "caf\u{e9}"));
        assert!(!names_equal("readme.txt", "readme.txt2"));
        assert!(!names_equal("a", "b"));
        assert!(names_equal("", ""));
    }
}
