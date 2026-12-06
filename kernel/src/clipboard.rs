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

/// The text on the clipboard, if it holds text.
pub fn text() -> Option<String> {
    match &*CONTENT.lock() {
        Content::Text(text) => Some(text.clone()),
        _ => None,
    }
}

/// Whether the clipboard holds text.
pub fn has_text() -> bool {
    matches!(&*CONTENT.lock(), Content::Text(text) if !text.is_empty())
}

/// Puts files and folders on the clipboard.
pub fn set_files(paths: Vec<String>, cut: bool) {
    test_line!("clipboard", "{} {}", if cut { "cut" } else { "copied" }, paths.join(" "));
    *CONTENT.lock() = Content::Files { paths, cut };
}

/// The files and folders on the clipboard, and whether they were cut.
pub fn files() -> Option<(Vec<String>, bool)> {
    match &*CONTENT.lock() {
        Content::Files { paths, cut } => Some((paths.clone(), *cut)),
        _ => None,
    }
}

/// Whether the clipboard holds files or folders.
pub fn has_files() -> bool {
    matches!(&*CONTENT.lock(), Content::Files { paths, .. } if !paths.is_empty())
}

/// Empties the clipboard and returns what it held.
pub fn take() -> Content {
    core::mem::replace(&mut *CONTENT.lock(), Content::Empty)
}
