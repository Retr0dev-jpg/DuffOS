//! Starting a program with everything it is given: what it reads and writes, its folder and
//! its environment.

use crate::Plain;

/// A text or a row of bytes in the memory of a program: where it begins and how long it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Text {
    pub address: u64,
    pub length: u64,
}

// SAFETY: two integers, one behind the other; the test `plain_structures_have_no_gaps` adds
// them up.
unsafe impl Plain for Text {}

/// How a program is to start, for [`crate::call::PROGRAM_START`]. More may follow behind
/// these fields one day: the call says how long the record is that it was built with, and
/// what is behind that is taken as zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct StartRecord {
    /// Its file.
    pub path: Text,
    /// Its arguments, each ended by a zero byte, as with [`crate::call::SPAWN`].
    pub arguments: Text,
    /// The folder it starts in; empty for the one that this program is in.
    pub folder: Text,
    /// Its environment, with [`start::OWN_ENVIRONMENT`]; otherwise it has that of this program,
    /// and nothing is here.
    pub environment: Text,
    /// What it finds under the handles 0, 1 and 2: a handle of this program each, or
    /// [`start::NOTHING`]. The two programs share what is behind such a handle, and with that
    /// the place it is at.
    pub handles: [u32; 3],
    /// [`start::CAPTURE`], [`start::DETACHED`] and [`start::OWN_ENVIRONMENT`].
    pub flags: u32,
}

// SAFETY: integers and structures and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for StartRecord {}

/// Numbers that go with [`StartRecord`].
pub mod start {
    /// What it writes for whoever has started it is kept, to be read with
    /// [`crate::call::OUTPUT_READ`]. Not together with [`DETACHED`].
    pub const CAPTURE: u32 = 1;
    /// It is let go of at once: it cannot be waited for, and it goes on when this program ends.
    pub const DETACHED: u32 = 2;
    /// It gets the environment of the record.
    pub const OWN_ENVIRONMENT: u32 = 4;

    /// In the place of a handle: what a program has there that nobody gives anything. It reads
    /// nothing, and writes for whoever has started it.
    pub const NOTHING: u32 = u32::MAX;

    /// The longest environment, with the zero bytes that end its texts.
    pub const MAX_ENVIRONMENT_BYTES: usize = 32 * 1024;
}

/// The variables of an environment: texts of the form `NAME=value`, each ended by a zero byte.
/// Whatever has another form is passed over.
pub fn variables(environment: &[u8]) -> impl Iterator<Item = (&str, &str)> {
    environment.split_inclusive(|byte| *byte == 0).filter_map(variable)
}

/// Whether these bytes are an environment, and nothing in them has another form.
pub fn is_environment(bytes: &[u8]) -> bool {
    bytes.split_inclusive(|byte| *byte == 0).all(|text| variable(text).is_some())
}

/// The name and the value in a text that is ended by a zero byte.
fn variable(text: &[u8]) -> Option<(&str, &str)> {
    let text = core::str::from_utf8(text.strip_suffix(&[0])?).ok()?;
    text.split_once('=').filter(|(name, _)| !name.is_empty())
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    #[test]
    fn an_environment_is_names_and_values() {
        let good = b"HOME=/Users/Anna\0EMPTY=\0SUM=1+1=2\0";
        assert!(is_environment(good) && is_environment(b""));
        let found: Vec<_> = variables(good).collect();
        assert_eq!(found, [("HOME", "/Users/Anna"), ("EMPTY", ""), ("SUM", "1+1=2")]);
        for bad in [&b"HOME=/Users/Anna"[..], b"HOME\0", b"=value\0", b"\0", b"A=1\0\0", b"A=\xff\0"] {
            assert!(!is_environment(bad), "{bad:?}");
            assert!(variables(bad).all(|variable| variable == ("A", "1")));
        }
    }
}
