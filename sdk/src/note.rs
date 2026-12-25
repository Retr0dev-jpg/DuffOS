//! The note inside an executable that says: this is a DuffOS program.
//!
//! The kernel starts only files that carry it. Its contents are a few
//! lines of text, `key = value`: the version of the system calls the
//! program is built against, and what the program says about itself. The
//! macro [`crate::program`] builds one while the program is compiled, and
//! the linker puts it where the loader looks for it.

use duffos_abi::ABI_VERSION;
use duffos_abi::note::{NAME, TYPE};

/// The name of the section the note is put in. Its beginning makes it a
/// note for the linker, which keeps it and tells the loader where it is.
pub const SECTION: &str = ".note.duffos";

/// Bytes the name of the note takes, filled up to a multiple of four.
const NAME_BYTES: usize = NAME.len().next_multiple_of(4);

/// The key of the permissions a program asks for, and what stands there if it names none. A note
/// without the line would be that of a program from before there were permissions, and the
/// user would be asked about all that programs could do then.
const ASKS: &str = "asks";
const NOTHING: &str = "nothing";

/// The longest text an `id` may be.
pub const MAX_ID_BYTES: usize = 32;

/// A note as it stands in the file: the lengths of its name and of its
/// contents, its type, the name, the contents. `N` is the length of the
/// contents, filled up to a multiple of four ([`padded_len`]).
#[repr(C, align(4))]
pub struct Note<const N: usize> {
    name_len: u32,
    contents_len: u32,
    kind: u32,
    name: [u8; NAME_BYTES],
    contents: [u8; N],
}

/// The digits of a number, and how many there are.
const fn digits(mut value: u32) -> ([u8; 10], usize) {
    let mut reversed = [0u8; 10];
    let mut count = 0;
    loop {
        reversed[count] = b'0' + (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let mut digits = [0u8; 10];
    let mut index = 0;
    while index < count {
        digits[index] = reversed[count - 1 - index];
        index += 1;
    }
    (digits, count)
}

/// Bytes of the line `key = value`, with the line break that ends it.
const fn line_len(key: usize, value: usize) -> usize {
    key + " = ".len() + value + 1
}

/// Whether a key can stand in the note: letters, digits, `-` and `_`.
const fn is_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !(bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-' || bytes[index] == b'_') {
            return false;
        }
        index += 1;
    }
    !bytes.is_empty()
}

/// Whether a value can stand in the note: one line of text, with nothing
/// in it that is not to be printed.
const fn is_value(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] < b' ' || bytes[index] == 0x7F {
            return false;
        }
        index += 1;
    }
    true
}

/// Whether a text can be the `id` of a program: small letters, digits and
/// `-`, beginning with a letter. The system names a folder and a branch of
/// the registry after it.
pub const fn is_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_ID_BYTES || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() {
        if !(bytes[index].is_ascii_lowercase() || bytes[index].is_ascii_digit() || bytes[index] == b'-') {
            return false;
        }
        index += 1;
    }
    true
}

/// Whether two texts are the same, while the program is compiled.
const fn is_same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut index = 0;
    while index < a.len() && index < b.len() && a[index] == b[index] {
        index += 1;
    }
    index == a.len() && index == b.len()
}

/// Whether the program says itself what it asks for.
const fn has_asks(entries: &[(&str, &str)]) -> bool {
    let mut index = 0;
    while index < entries.len() {
        if is_same(entries[index].0, ASKS) {
            return true;
        }
        index += 1;
    }
    false
}

/// Length of the text of a note with these entries.
pub const fn text_len(entries: &[(&str, &str)]) -> usize {
    let mut total = line_len("abi".len(), digits(ABI_VERSION).1);
    if !has_asks(entries) {
        total += line_len(ASKS.len(), NOTHING.len());
    }
    let mut index = 0;
    while index < entries.len() {
        total += line_len(entries[index].0.len(), entries[index].1.len());
        index += 1;
    }
    total
}

/// Length of the contents of a note with these entries, as [`Note`] wants
/// it: the text, filled up to a multiple of four.
pub const fn padded_len(entries: &[(&str, &str)]) -> usize {
    text_len(entries).next_multiple_of(4)
}

/// Copies `bytes` to `out` from `at` on and returns where they end.
const fn put(out: &mut [u8], at: usize, bytes: &[u8]) -> usize {
    let mut index = 0;
    while index < bytes.len() {
        out[at + index] = bytes[index];
        index += 1;
    }
    at + bytes.len()
}

/// Writes the line `key = value` to `out` from `at` on and returns where it ends.
const fn put_line(out: &mut [u8], at: usize, key: &str, value: &[u8]) -> usize {
    let at = put(out, at, key.as_bytes());
    let at = put(out, at, b" = ");
    let at = put(out, at, value);
    put(out, at, b"\n")
}

impl<const N: usize> Note<N> {
    /// Builds the note of a program from what it says about itself. The
    /// first entry must be its `id`. If none of them is `asks`, the note says that
    /// the program asks for no permission.
    ///
    /// # Panics
    ///
    /// While the program is compiled, with words that say what is wrong:
    /// if `N` is not [`padded_len`] of the entries, if the first entry is
    /// not an `id` the system can use, or if a key or a value cannot stand
    /// in a line of the note.
    pub const fn new(entries: &[(&str, &str)]) -> Self {
        let length = text_len(entries);
        assert!(N == length.next_multiple_of(4), "the length of the note is not the one of its text");
        assert!(
            !entries.is_empty() && matches!(entries[0].0.as_bytes(), b"id"),
            "the first thing a program says about itself is its id"
        );
        assert!(
            is_id(entries[0].1),
            "the id of a program is made of small letters, digits and '-', begins with a letter and has at most 32 characters"
        );
        let mut contents = [0u8; N];
        let (version, version_len) = digits(ABI_VERSION);
        let mut at = put_line(&mut contents, 0, "abi", version.split_at(version_len).0);
        let mut index = 0;
        while index < entries.len() {
            let (key, value) = entries[index];
            assert!(is_key(key), "a key of the note is made of letters, digits, '-' and '_'");
            assert!(is_value(value), "a value of the note is one line of text");
            at = put_line(&mut contents, at, key, value.as_bytes());
            index += 1;
        }
        if !has_asks(entries) {
            at = put_line(&mut contents, at, ASKS, NOTHING.as_bytes());
        }
        assert!(at == length);
        let mut name = [0u8; NAME_BYTES];
        put(&mut name, 0, NAME);
        Self {
            name_len: NAME.len() as u32,
            contents_len: length as u32,
            kind: TYPE,
            name,
            contents,
        }
    }

    /// The text of the note.
    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.contents[..self.contents_len as usize]).unwrap_or("")
    }

    /// The note as the bytes that stand in the file.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: the structure is `repr(C)` and made of integers and
        // arrays of bytes whose sizes are multiples of four, so it has no
        // gaps and every byte of it is initialized.
        unsafe { core::slice::from_raw_parts((self as *const Self).cast::<u8>(), core::mem::size_of::<Self>()) }
    }
}
