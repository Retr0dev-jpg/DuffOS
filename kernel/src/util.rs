//! Small helpers shared across the kernel.

use core::fmt;

/// Fixed-capacity UTF-8 text buffer that silently truncates on overflow.
///
/// Used wherever text must be formatted without the heap (early boot, the log
/// path and the panic handler).
#[derive(Clone, Copy)]
pub struct FixedString<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Default for FixedString<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> FixedString<N> {
    /// Creates an empty buffer.
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    /// The text written so far.
    pub fn as_str(&self) -> &str {
        // SAFETY: `push_str` only ever appends whole UTF-8 sequences.
        unsafe { core::str::from_utf8_unchecked(&self.bytes[..self.len]) }
    }

    /// Appends as much of `text` as fits, never splitting a character.
    pub fn push_str(&mut self, text: &str) {
        let room = N - self.len;
        let mut take = text.len().min(room);
        while !text.is_char_boundary(take) {
            take -= 1;
        }
        self.bytes[self.len..self.len + take].copy_from_slice(&text.as_bytes()[..take]);
        self.len += take;
    }

    /// Appends one character if it fits.
    pub fn push(&mut self, ch: char) {
        let mut encoded = [0u8; 4];
        self.push_str(ch.encode_utf8(&mut encoded));
    }

    /// Replaces ASCII control characters by `?`. Text from outside the
    /// kernel (a volume label, a partition name) could otherwise break a
    /// line apart.
    pub fn replace_control_characters(&mut self) {
        for byte in &mut self.bytes[..self.len] {
            // Control characters are single bytes in UTF-8, and so is `?`.
            if byte.is_ascii_control() {
                *byte = b'?';
            }
        }
    }

    /// Returns whether nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<const N: usize> From<&str> for FixedString<N> {
    /// As much of `text` as fits.
    fn from(text: &str) -> Self {
        let mut fixed = Self::new();
        fixed.push_str(text);
        fixed
    }
}

impl<const N: usize> PartialEq for FixedString<N> {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl<const N: usize> Eq for FixedString<N> {}

impl<const N: usize> fmt::Debug for FixedString<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> fmt::Write for FixedString<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.push_str(text);
        Ok(())
    }
}

impl<const N: usize> fmt::Display for FixedString<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Formats a byte count as mebibytes with one decimal, e.g. `511.4 MiB`.
pub struct Mib(pub u64);

impl fmt::Display for Mib {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let whole = self.0 / (1024 * 1024);
        let frac = (self.0 % (1024 * 1024)) * 10 / (1024 * 1024);
        write!(f, "{whole}.{frac} MiB")
    }
}
