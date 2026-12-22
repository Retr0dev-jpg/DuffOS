//! What a disk calls itself.
//!
//! Every kind of disk says its model, its serial number and its version in
//! fields of a fixed length, filled up with spaces, or with zeros by some.
//! Which bytes such a field has differs; what becomes of them does not.

use core::fmt;

/// A text of at most `N` characters without what filled its field up. It
/// goes into the log and onto the screen, so it holds printable ASCII only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Label<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Label<N> {
    /// Reads the bytes of a field, in the order of the text. A byte that
    /// cannot be shown becomes a question mark; bytes beyond the `N`th are
    /// not looked at.
    pub fn decode(field: impl IntoIterator<Item = u8>) -> Self {
        let mut bytes = [b' '; N];
        for (byte, raw) in bytes.iter_mut().zip(field) {
            *byte = match raw {
                0 | b' ' => b' ',
                raw if raw.is_ascii_graphic() => raw,
                _ => b'?',
            };
        }
        let start = bytes.iter().position(|&byte| byte != b' ').unwrap_or(N);
        let end = bytes.iter().rposition(|&byte| byte != b' ').map_or(start, |index| index + 1);
        bytes.copy_within(start..end, 0);
        Self {
            bytes,
            len: end - start,
        }
    }

    pub fn as_str(&self) -> &str {
        // Only printable ASCII was stored.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Default for Label<N> {
    /// The empty text.
    fn default() -> Self {
        Self::decode([])
    }
}

impl<const N: usize> fmt::Display for Label<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl<const N: usize> fmt::Debug for Label<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_fills_a_field_up_is_left_out() {
        for field in [*b"QEMU NVMe Ctrl  ", *b"  QEMU NVMe Ctrl", *b"QEMU NVMe Ctrl\0\0", *b"\0QEMU NVMe Ctrl "] {
            let label = Label::<16>::decode(field);
            assert_eq!(label.as_str(), "QEMU NVMe Ctrl");
            assert_eq!(format!("{label} {label:?}"), "QEMU NVMe Ctrl \"QEMU NVMe Ctrl\"");
        }
        // What is between the words belongs to the name.
        assert_eq!(Label::<8>::decode(*b" A  B   ").as_str(), "A  B");
    }

    #[test]
    fn a_field_can_be_full_empty_short_and_long() {
        assert_eq!(Label::<4>::decode(*b"ABCD").as_str(), "ABCD");
        assert_eq!(Label::<4>::decode(*b"ABCDEF").as_str(), "ABCD");
        assert_eq!(Label::<4>::decode(*b"AB").as_str(), "AB");
        for nothing in [&[][..], &[0; 4], b"    "] {
            assert_eq!(Label::<4>::decode(nothing.iter().copied()), Label::default());
        }
        assert_eq!(Label::<4>::default().as_str(), "");
    }

    #[test]
    fn what_cannot_be_shown_is_a_question_mark() {
        assert_eq!(Label::<6>::decode([b'A', 1, 0x7F, 0xFF, b'\n', b'B']).as_str(), "A????B");
        // Two disks whose names differ only where nothing can be shown are
        // the same to whoever compares the labels: it is a name, not a key.
        assert_eq!(Label::<2>::decode([b'A', 1]), Label::<2>::decode([b'A', 2]));
    }
}
