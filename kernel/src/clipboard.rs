//! The clipboard: what was last copied or cut, for all programs.
//!
//! It holds either text (from Notepad, the Command Prompt or a text field)
//! or the names of files and folders (from the File Explorer), never both.

use alloc::string::String;

use crate::klog::{MAX_LINE, test_line};
use crate::room::NoMemory;
use crate::sync::Mutex;

/// Text longer than this many bytes is not taken.
pub const MAX_TEXT_BYTES: usize = 1 << 20;

/// What the clipboard holds.
pub enum Content {
    Empty,
    Text(String),
    /// Files and folders, as absolute paths with a zero behind each, and whether pasting
    /// moves them (they were cut) or copies them.
    Files { paths: String, cut: bool },
}

static CONTENT: Mutex<Content> = Mutex::new("clipboard", Content::Empty);

/// Puts text on the clipboard. Returns `false`, and leaves the clipboard as
/// it is, if the text is longer than [`MAX_TEXT_BYTES`].
pub fn set_text(text: String) -> bool {
    if text.len() > MAX_TEXT_BYTES {
        return false;
    }
    test_line!("clipboard", "text {:?}", text.chars().take(120).collect::<String>());
    *CONTENT.lock() = Content::Text(text);
    true
}

/// Puts files and folders on the clipboard: their paths, with a zero between them.
pub fn set_files(mut paths: String, cut: bool) -> Result<(), NoMemory> {
    if !paths.is_empty() && !paths.ends_with('\0') {
        paths.try_reserve(1)?;
        paths.push('\0');
    }
    // Zeros with nothing between them name nothing.
    let mut last = '\0';
    paths.retain(|ch| core::mem::replace(&mut last, ch) != '\0' || ch != '\0');
    test_line!(
        "clipboard",
        "{} {}",
        if cut { "cut" } else { "copied" },
        paths.trim_end_matches('\0').chars().take(MAX_LINE).map(|ch| if ch == '\0' { ' ' } else { ch }).collect::<String>()
    );
    *CONTENT.lock() = Content::Files { paths, cut };
    Ok(())
}

/// Lets `look` see what the clipboard holds.
pub fn read<R>(look: impl FnOnce(&Content) -> R) -> R {
    look(&CONTENT.lock())
}

/// Empties the clipboard and returns what it held.
pub fn take() -> Content {
    core::mem::replace(&mut *CONTENT.lock(), Content::Empty)
}
