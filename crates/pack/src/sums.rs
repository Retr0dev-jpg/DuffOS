//! The file `contents.txt` in the folder of a version of the system
//! (`/System/Versions/<version>`): which files belong to it, and their sums.
//!
//! Whoever puts such a file on a disk from which a computer starts can find out
//! first whether it is still what it was. Each line is a sum (SHA-256), two blanks and
//! the name of the file from that folder on:
//!
//! ```text
//! 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08  kernel.efi
//! ```
//!
//! The program `sha256sum` that most other systems have writes and checks the same, so
//! a person can look as well.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::{MAX_NAME_BYTES, SUM_BYTES, Sha256, Sum};

/// The name of the file.
pub const SUMS_FILE: &str = "contents.txt";
/// What stands between a sum and a name.
const BETWEEN: &str = "  ";

/// Files, by their names, and the sum of each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sums {
    files: Vec<(String, Sum)>,
}

impl Sums {
    /// Adds a file with its contents.
    pub fn add(&mut self, name: &str, contents: &[u8]) {
        self.add_sum(name, Sha256::of(contents));
    }

    /// Adds a file whose sum is known.
    pub fn add_sum(&mut self, name: &str, sum: Sum) {
        self.files.push((name.into(), sum));
    }

    /// The sum that a file has to have. `None` if the list does not know it.
    pub fn of(&self, name: &str) -> Option<&Sum> {
        self.files.iter().find(|(known, _)| known == name).map(|(_, sum)| sum)
    }

    pub fn text(&self) -> String {
        let mut text = String::new();
        for (name, sum) in &self.files {
            for byte in sum {
                // Writing to a `String` does not fail.
                let _ = write!(text, "{byte:02x}");
            }
            text.extend([BETWEEN, name, "\n"]);
        }
        text
    }

    /// Reads the file. `None` if there is anything in it that is no such line: a list
    /// that is damaged says nothing about the files.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let mut files = Vec::new();
        for line in str::from_utf8(bytes).ok()?.lines() {
            let (digits, rest) = line.split_at_checked(2 * SUM_BYTES)?;
            let name = rest.strip_prefix(BETWEEN).filter(|name| (1..=MAX_NAME_BYTES).contains(&name.len()))?;
            let mut sum: Sum = [0; SUM_BYTES];
            for (byte, pair) in sum.iter_mut().zip(digits.as_bytes().as_chunks::<2>().0) {
                let [high, low] = pair.map(|digit| char::from(digit).to_digit(16));
                *byte = (high? << 4 | low?) as u8;
            }
            files.push((name.into(), sum));
        }
        Some(Self { files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_and_what_sha256sum_writes() {
        let mut sums = Sums::default();
        sums.add("kernel.efi", b"test");
        sums.add("Apps/a file.app", b"");
        let text = sums.text();
        assert_eq!(
            text,
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08  kernel.efi\n\
             e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  Apps/a file.app\n"
        );
        assert_eq!(Sums::parse(text.as_bytes()), Some(sums.clone()));
        assert_eq!(Sums::parse(text.replace('\n', "\r\n").as_bytes()), Some(sums.clone()));
        assert_eq!(sums.of("kernel.efi"), Some(&Sha256::of(b"test")));
        assert_eq!(sums.of("bootmgr.efi"), None);
        assert_eq!(Sums::parse(b""), Some(Sums::default()));
    }

    #[test]
    fn a_damaged_list_is_none() {
        let mut sums = Sums::default();
        sums.add("kernel.efi", b"test");
        let text = sums.text();
        for wrong in [
            text.replacen('9', "x", 1),
            text.replacen('9', "", 1),
            text.replacen("  ", " ", 1),
            text.replacen("  ", "\u{e8} ", 1),
            text.replace("kernel.efi", ""),
            text.clone() + "\n",
            text.clone() + "more",
            text.replace("kernel.efi", &"k".repeat(MAX_NAME_BYTES + 1)),
        ] {
            assert_eq!(Sums::parse(wrong.as_bytes()), None, "{wrong:?}");
        }
        assert_eq!(Sums::parse(&[0xFF; 70]), None);
    }
}
