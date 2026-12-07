//! The clipboard: what was last copied or cut, for all programs.
//!
//! It holds either text or the names of files and folders, never both.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{call, clipboard as kind};

use crate::sys;

/// Text longer than this many bytes is not taken.
pub const MAX_TEXT_BYTES: usize = kind::MAX_BYTES;

/// What the clipboard holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Empty,
    Text(String),
    /// Files and folders, as absolute paths, and whether pasting moves them
    /// (they were cut) or copies them.
    Files { paths: Vec<String>, cut: bool },
}

/// What kind of thing the clipboard holds, as the system numbers them.
fn held() -> u64 {
    sys::ask_plain(call::CLIPBOARD_KIND, [0; 6]).unwrap_or(kind::EMPTY)
}

/// The bytes of what the clipboard holds.
fn read() -> Vec<u8> {
    let mut buffer = alloc::vec![0u8; 256];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's.
        let Ok(length) = (unsafe { sys::ask(call::CLIPBOARD_READ, [buffer_at, buffer_len, 0, 0, 0, 0]) }) else {
            return Vec::new();
        };
        let length = length as usize;
        if length <= buffer.len() {
            buffer.truncate(length);
            return buffer;
        }
        // Somebody may copy something longer between two calls: ask again
        // as often as it takes.
        buffer.resize(length, 0);
    }
}

fn write(what: u64, bytes: &[u8]) -> bool {
    let (at, length) = sys::span(bytes);
    // SAFETY: the kernel only reads the bytes.
    unsafe { sys::ask(call::CLIPBOARD_WRITE, [what, at, length, 0, 0, 0]) }.is_ok()
}

/// Splits the paths of files as they cross the border: each ended by a
/// zero byte.
pub fn split_paths(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .filter_map(|path| core::str::from_utf8(path).ok())
        .map(String::from)
        .collect()
}

/// Puts text on the clipboard. Returns `false`, and leaves the clipboard as
/// it is, if the text is longer than [`MAX_TEXT_BYTES`].
pub fn set_text(text: &str) -> bool {
    text.len() <= MAX_TEXT_BYTES && write(kind::TEXT, text.as_bytes())
}

/// The text on the clipboard, if it holds text.
pub fn text() -> Option<String> {
    if held() != kind::TEXT {
        return None;
    }
    String::from_utf8(read()).ok()
}

/// Whether the clipboard holds text.
pub fn has_text() -> bool {
    held() == kind::TEXT && !read().is_empty()
}

/// Puts files and folders on the clipboard.
pub fn set_files(paths: Vec<String>, cut: bool) {
    let mut bytes = Vec::new();
    for path in &paths {
        bytes.extend_from_slice(path.as_bytes());
        bytes.push(0);
    }
    write(if cut { kind::FILES_CUT } else { kind::FILES_COPIED }, &bytes);
}

/// The files and folders on the clipboard, and whether they were cut.
pub fn files() -> Option<(Vec<String>, bool)> {
    let held = held();
    if held != kind::FILES_COPIED && held != kind::FILES_CUT {
        return None;
    }
    Some((split_paths(&read()), held == kind::FILES_CUT))
}

/// Whether the clipboard holds files or folders.
pub fn has_files() -> bool {
    files().is_some_and(|(paths, _)| !paths.is_empty())
}

/// Empties the clipboard and returns what it held.
pub fn take() -> Content {
    let content = match held() {
        kind::TEXT => String::from_utf8(read()).map_or(Content::Empty, Content::Text),
        held @ (kind::FILES_COPIED | kind::FILES_CUT) => Content::Files {
            paths: split_paths(&read()),
            cut: held == kind::FILES_CUT,
        },
        _ => Content::Empty,
    };
    write(kind::EMPTY, &[]);
    content
}
