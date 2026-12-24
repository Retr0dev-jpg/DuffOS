//! Names (sections 5.1 and 5.2 of the document).

/// What is wrong with a name, if anything is.
pub fn wrong(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("is empty");
    }
    if name.len() > 255 || name.encode_utf16().count() > 255 {
        return Some("is too long");
    }
    if name == "." || name == ".." {
        return Some("is one that leads somewhere else");
    }
    if name.starts_with(' ') {
        return Some("begins with a space");
    }
    if name.ends_with([' ', '.']) {
        return Some("ends with a space or a dot");
    }
    let bad = |c: char| c <= '\u{1F}' || c == '\u{7F}' || "\"*/:<>?\\|".contains(c);
    name.contains(bad).then_some("has a character that no name may have")
}

/// A name as it is compared: two names for which this is the same are the same.
/// The standard library has the table of the Unicode Character Database, and
/// for a single character it knows neither a language nor a neighbour.
pub fn lower(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

/// The hash that stands in a folder block.
pub fn hash(name: &str) -> u32 {
    let mut hash = 0x811C_9DC5_u32;
    let mut in_run = false;
    for c in lower(name).chars() {
        let byte = if c.is_ascii() { c as u8 } else { 0xFF };
        if !(byte == 0xFF && in_run) {
            hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
        in_run = byte == 0xFF;
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hashes_of_the_document() {
        for (name, expected) in [
            ("a", 0xE40C_292C),
            ("A", 0xE40C_292C),
            ("System", 0x491E_0A9C),
            ("readme.txt", 0x966D_CB41),
            ("README.TXT", 0x966D_CB41),
            ("café", 0x2108_A226),
            ("CAFÉ", 0x2108_A226),
            ("k", 0xEE0C_38EA),
            ("\u{212A}", 0xEE0C_38EA),
            ("éè.txt", 0xBB4A_30E8),
            ("Ж.txt", 0xBB4A_30E8),
            ("aébé", 0xE7B6_67AA),
            ("\u{130}stanbul", 0x1F42_1788),
        ] {
            assert_eq!(hash(name), expected, "{name}");
        }
    }

    /// What the document says about the lower case of single characters, for
    /// all there are.
    #[test]
    fn one_character_alone_has_two_for_its_lower_case() {
        let several: Vec<char> = ('\0'..=char::MAX).filter(|c| c.to_lowercase().count() != 1).collect();
        assert_eq!(several, ['\u{130}']);
        assert_eq!(lower("\u{130}"), "i\u{307}");
        // A sigma at the end of a word has a form of its own in Greek, which is
        // a matter of what is beside it.
        assert_eq!(lower("ΟΔΟΣ"), "οδοσ");
    }

    #[test]
    fn names_that_can_be_and_names_that_cannot() {
        let long = "x".repeat(255);
        for name in ["a", ".a", "a b", "...a", "a\u{80}", "Müller & Söhne.txt", "日本語", long.as_str()] {
            assert_eq!(wrong(name), None, "{name}");
        }
        let too_long = "x".repeat(256);
        for name in ["", ".", "..", "...", " a", "a ", "a.", "a/b", "a\\b", "a\u{1F}", "a\u{7F}", "a:", "\"", too_long.as_str()] {
            assert!(wrong(name).is_some(), "{name}");
        }
    }
}
