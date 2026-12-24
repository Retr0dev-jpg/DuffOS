//! Files with commands in them.

use alloc::string::String;
use core::fmt;

use duffos_fs::FsError;
use duffos_lang::{Say, Speaker, say};

use crate::{Env, SCRIPT_ENDING, has_ending};

/// The longest file that is read as a script. Its tree takes several times
/// as much memory.
const MAX_BYTES: u64 = 1024 * 1024;
/// How a file begins that says itself what is to run it.
const RUN_BY: &[u8] = b"#!";
/// A sign that some programs put at the beginning of a text.
const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// Why a file is not read as a script.
pub(crate) enum ScriptError {
    Fs(FsError),
    TooLong,
    NoText,
}

impl Say for ScriptError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            ScriptError::Fs(error) => error.say(to),
            ScriptError::TooLong => say!(to, "is too long for a script (more than 1 MiB)"),
            ScriptError::NoText => say!(to, "is no text, so it is no script"),
        }
    }
}

/// Whether the name is that of a script.
pub(crate) fn is_script(name: &str) -> bool {
    has_ending(name, SCRIPT_ENDING)
}

/// Whether the first line of the file at a normalized absolute path says
/// that something is to run it. What it names is not looked at: there is
/// one shell here.
pub(crate) fn says_so(path: &str, env: &mut dyn Env) -> bool {
    let mut start = [0; RUN_BY.len()];
    !has_ending(path, crate::PROGRAM_ENDING) && env.read_at(path, 0, &mut start) == Ok(RUN_BY.len()) && start == RUN_BY
}

/// Reads the script at a normalized absolute path.
pub(crate) fn read(path: &str, env: &mut dyn Env) -> Result<String, ScriptError> {
    let entry = env.metadata(path).map_err(ScriptError::Fs)?;
    if entry.is_dir {
        return Err(ScriptError::Fs(FsError::IsAFolder));
    }
    if entry.size > MAX_BYTES {
        return Err(ScriptError::TooLong);
    }
    let mut bytes = alloc::vec![0; entry.size as usize];
    let mut read = 0;
    while read < bytes.len() {
        match env.read_at(path, read as u64, &mut bytes[read..]).map_err(ScriptError::Fs)? {
            0 => break,
            count => read += count,
        }
    }
    bytes.truncate(read);
    let text = String::from_utf8(bytes).map_err(|_| ScriptError::NoText)?;
    // Lines that were written on Windows end with one character more, which
    // would belong to the last word of each.
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text);
    Ok(text.replace("\r\n", "\n"))
}
