//! The clipboard: what was last copied or cut, for all programs.
//!
//! It holds either text (from Notepad, the Command Prompt or a text field)
//! or the names of files and folders (from the File Explorer), never both.

use alloc::string::String;
use alloc::vec::Vec;

use crate::klog::test_line;
use crate::sync::Mutex;

/// Text longer than this many bytes is not taken.
pub const MAX_TEXT_BYTES: usize = 1 << 20;

/// What the clipboard holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Empty,
    Text(String),
    /// Files and folders, as absolute paths, and whether pasting moves them
    /// (they were cut) or copies them.
    Files { paths: Vec<String>, cut: bool },
}

static CONTENT: Mutex<Content> = Mutex::new("clipboard", Content::Empty);

/// Puts text on the clipboard. Returns `false`, and leaves the clipboard as
/// it is, if the text is longer than [`MAX_TEXT_BYTES`].
pub fn set_text(text: &str) -> bool {
    if text.len() > MAX_TEXT_BYTES {
        return false;
    }
    *CONTENT.lock() = Content::Text(String::from(text));
    test_line!("clipboard", "text {:?}", text.chars().take(120).collect::<String>());
    true
}

/// Puts files and folders on the clipboard.
pub fn set_files(paths: Vec<String>, cut: bool) {
    test_line!("clipboard", "{} {}", if cut { "cut" } else { "copied" }, paths.join(" "));
    *CONTENT.lock() = Content::Files { paths, cut };
}

/// What the clipboard holds.
pub fn content() -> Content {
    CONTENT.lock().clone()
}

/// Empties the clipboard and returns what it held.
pub fn take() -> Content {
    core::mem::replace(&mut *CONTENT.lock(), Content::Empty)
}
