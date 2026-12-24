//! Names of files and folders: what a name may be, and when two of them are
//! the same. The rules are the same on every file system, so that whatever
//! is on one volume can be copied to another.

use crate::FsError;

/// Longest name there can be, in UTF-16 code units: what FAT can store.
const MAX_NAME_UNITS: usize = 255;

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
    if has_forbidden(name) {
        return Err(FsError::InvalidName);
    }
    Ok(())
}

/// Whether there is a character in a name that this system gives to no file.
pub fn has_forbidden(name: &str) -> bool {
    let forbidden = |ch: char| ch < ' ' || ch == '\u{7F}' || matches!(ch, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|');
    name.chars().any(forbidden)
}

/// Compares two names without regard to case.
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
    fn case_insensitive_comparison() {
        assert!(names_equal("ReadMe.TXT", "readme.txt"));
        assert!(names_equal("CAF\u{c9}", "caf\u{e9}"));
        assert!(!names_equal("readme.txt", "readme.txt2"));
        assert!(!names_equal("a", "b"));
        assert!(names_equal("", ""));
    }
}
