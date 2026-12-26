//! The clipboard: what was last copied or cut, for all programs.
//!
//! It holds either text (from Notepad, the Command Prompt or a text field)
//! or the names of files and folders (from the File Explorer), never both.

use alloc::string::String;

use crate::klog::{MAX_LINE, test_line};
use crate::rights::files::HandedOn;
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
    /// `by` is who has put them there.
    Files { paths: String, cut: bool, by: HandedOn },
}

struct Clipboard {
    content: Content,
    /// Counts what was put here since the start.
    changes: u64,
}

static CLIPBOARD: Mutex<Clipboard> = Mutex::new("clipboard", Clipboard { content: Content::Empty, changes: 0 });

/// Puts something else on the clipboard. Returns what was there.
fn put(content: Content) -> Content {
    let mut clipboard = CLIPBOARD.lock();
    clipboard.changes += 1;
    core::mem::replace(&mut clipboard.content, content)
}

/// Puts text on the clipboard. Returns `false`, and leaves the clipboard as
/// it is, if the text is longer than [`MAX_TEXT_BYTES`].
pub fn set_text(text: String) -> bool {
    if text.len() > MAX_TEXT_BYTES {
        return false;
    }
    test_line!("clipboard", "text {:?}", text.chars().take(120).collect::<String>());
    put(Content::Text(text));
    true
}

/// Puts files and folders on the clipboard: their paths, with a zero between them.
pub fn set_files(mut paths: String, cut: bool, by: HandedOn) -> Result<(), NoMemory> {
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
    put(Content::Files { paths, cut, by });
    Ok(())
}

/// Lets `look` see what the clipboard holds, and which of all the things that were put on it that is.
pub fn read<R>(look: impl FnOnce(&Content, u64) -> R) -> R {
    let clipboard = CLIPBOARD.lock();
    look(&clipboard.content, clipboard.changes)
}

/// Empties the clipboard and returns what it held.
pub fn take() -> Content {
    put(Content::Empty)
}
