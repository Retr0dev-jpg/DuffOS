//! Finding one value in the text of a branch while the text arrives in
//! pieces: for the look into the registry at boot, when the firmware reads
//! the file and the kernel has no memory to give out yet.

use crate::{Line, find_in_text, split_line};

/// The longest line that is looked at, in bytes. A longer one cannot be the
/// one that is looked for, whose value is a few characters.
const LINE_BYTES: usize = 256;
/// The longest value that is kept, in bytes.
const VALUE_BYTES: usize = 64;

/// Looks for the value of one key in a text that is handed over piece by
/// piece. Lines may be cut anywhere by the ends of the pieces.
pub struct TextSearch<'a> {
    /// The key, written from below the branch on.
    key: &'a str,
    line: [u8; LINE_BYTES],
    used: usize,
    /// The line that is being read is longer than [`LINE_BYTES`]: the rest
    /// of it is passed over.
    too_long: bool,
    value: [u8; VALUE_BYTES],
    /// Length of the value that was found last.
    found: Option<usize>,
}

impl<'a> TextSearch<'a> {
    pub const fn new(key: &'a str) -> Self {
        Self {
            key,
            line: [0; LINE_BYTES],
            used: 0,
            too_long: false,
            value: [0; VALUE_BYTES],
            found: None,
        }
    }

    fn end_line(&mut self) {
        let whole = !core::mem::take(&mut self.too_long);
        let used = core::mem::take(&mut self.used);
        if !whole {
            return;
        }
        // A line that is not text says nothing.
        let Ok(line) = core::str::from_utf8(&self.line[..used]) else {
            return;
        };
        if let Line::Value { .. } = split_line(line)
            && let Some(value) = find_in_text(line, self.key)
        {
            // A value that is too long to be kept is kept cut off: it is
            // there, and it is not what anybody looks for.
            let mut length = value.len().min(VALUE_BYTES);
            while !value.is_char_boundary(length) {
                length -= 1;
            }
            self.value[..length].copy_from_slice(&value.as_bytes()[..length]);
            self.found = Some(length);
        }
    }

    /// Takes the next piece of the text.
    pub fn push(&mut self, piece: &[u8]) {
        for &byte in piece {
            if byte == b'\n' {
                self.end_line();
            } else if self.used == LINE_BYTES {
                self.too_long = true;
            } else {
                self.line[self.used] = byte;
                self.used += 1;
            }
        }
    }

    /// Ends the text and returns the value of the key, as
    /// [`find_in_text`] would for the whole text: without the quotes around
    /// it, and from the last line that sets it.
    pub fn finish(&mut self) -> Option<&str> {
        self.end_line();
        let length = self.found?;
        core::str::from_utf8(&self.value[..length]).ok()
    }
}
