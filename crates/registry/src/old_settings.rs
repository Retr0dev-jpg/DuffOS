//! The settings file of DuffOS 0.3, `/System/settings.txt`, and where its
//! lines go in the registry.
//!
//! The file had one setting per line, as `name = value`, with five names.
//! The registry takes it over once, the first time a system with a registry
//! starts on a volume that an earlier version has written settings to.

use alloc::vec::Vec;

use crate::{Line, Value, split_line};

/// The name of the size of the screen in the old file. The firmware still
/// looks for it at boot on a volume whose settings were not taken over yet.
pub const SCREEN_SIZE: &str = "screen size";

/// The names of the old file and the keys that hold the same now.
pub const KEYS: [(&str, &str); 5] = [
    (SCREEN_SIZE, "system/display/screen size"),
    ("group windows", "system/taskbar/group windows"),
    ("date on taskbar", "system/taskbar/date"),
    ("desktop icons", "system/desktop/icons"),
    ("desktop colour", "system/desktop/colour"),
];

/// What the old file says, in the words of the registry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenOver {
    /// Keys and their values, in the order of the file. A name that comes
    /// twice is here twice: the later one counts, as it did.
    pub values: Vec<(&'static str, Value)>,
    /// Lines that say nothing: neither blank, nor a remark, nor one of the
    /// five names with a value.
    pub ignored: usize,
}

/// Reads the text of the old file.
pub fn read(text: &str) -> TakenOver {
    let mut taken = TakenOver::default();
    for line in text.lines() {
        match split_line(line) {
            Line::Blank | Line::Remark => {}
            Line::Nothing => taken.ignored += 1,
            Line::Value { key: name, value } => {
                let key = KEYS
                    .iter()
                    .find(|(old, _)| old.eq_ignore_ascii_case(name))
                    .map(|(_, key)| *key);
                match (key, Value::parse(value)) {
                    (Some(key), Ok(value)) => taken.values.push((key, value)),
                    _ => taken.ignored += 1,
                }
            }
        }
    }
    taken
}
