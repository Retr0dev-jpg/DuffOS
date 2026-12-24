//! Keys: the names of the values.
//!
//! A key is a path of names with `/` between them, like
//! `system/display/screen size`. Its first name says which branch the value
//! belongs to, and with that which file it is stored in:
//!
//! | Keys | Branch | File |
//! |---|---|---|
//! | `system/...` | `system` | `system.txt` |
//! | `types/...` | `types` | `types.txt` |
//! | `user/...` | `user` | `user.txt` |
//! | `apps/<program>/...` | `apps/<program>` | `apps/<program>.txt` |
//! | `secret/...` | `secret` | `secret.txt` |
//!
//! `system` and `secret` are there once for the whole computer. The others belong
//! to whoever uses it ([`is_personal`]): each user has files of his own for them, and
//! on a computer without accounts there is one set of them. What a user has chosen
//! otherwise than the computer stands in `user` under the name it has in `system`
//! ([`crate::system::personal`]). In `secret` is what no program but those of the
//! system may know, such as the key of a device that connects without a cable.
//!
//! Names are compared without regard to case, like the names of files, and
//! keep the spelling they were first written with. A name is made of ASCII
//! letters, digits, blanks and `-`, `_`, `.`: a program's name becomes the
//! name of a file, and nothing in a key may need quoting in the text.

use alloc::string::String;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say};

/// The longest key, in bytes.
pub const MAX_KEY_BYTES: usize = 160;
/// The longest name between two separators, in bytes.
pub const MAX_NAME_BYTES: usize = 48;
/// The most names a key can have.
pub const MAX_NAMES: usize = 8;
/// What stands between the names of a key.
pub const SEPARATOR: char = '/';

/// The branch of the system's own settings.
pub const SYSTEM: &str = "system";
/// The branch of the kinds of files.
pub const TYPES: &str = "types";
/// The branch of what one user has set for himself.
pub const USER: &str = "user";
/// The branch of what only the programs of the system may know.
pub const SECRET: &str = "secret";
/// The first name of the branches of the programs.
pub const APPS: &str = "apps";
/// The branches that are one file each, whatever is in them.
const BRANCHES: [&str; 4] = [SYSTEM, TYPES, USER, SECRET];
/// The ending of the file a branch is stored in.
pub const FILE_ENDING: &str = ".txt";

/// Why a key is not one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    /// There is no key.
    Empty,
    /// A name is missing: two separators in a row, or one at an end.
    EmptyName,
    /// A name contains a character that names may not contain.
    BadCharacter(char),
    /// A name is `.` or `..`, or begins or ends with a dot.
    Dots,
    /// A name is longer than [`MAX_NAME_BYTES`].
    NameTooLong,
    /// The key is longer than [`MAX_KEY_BYTES`].
    TooLong,
    /// The key has more than [`MAX_NAMES`] names.
    TooDeep,
    /// The first name is none of a branch: `system`, `user`, `types`, `apps`, `secret`.
    NoSuchBranch,
    /// The key names a branch or a program, and no value in it.
    NoValueName,
}

impl Say for KeyError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            KeyError::Empty => say!(to, "a key is needed"),
            KeyError::EmptyName => say!(to, "a name is missing between two \"/\" or at an end of the key"),
            KeyError::BadCharacter(found) => say!(
                to,
                "\"{found}\" cannot be part of a key (letters, digits, blanks and - _ . can)",
                found = Plain(found.escape_default())
            ),
            KeyError::Dots => say!(to, "a name in a key cannot begin or end with a dot"),
            KeyError::NameTooLong => say!(to, "a name in the key is longer than {most} characters", most = Plain(MAX_NAME_BYTES)),
            KeyError::TooLong => say!(to, "the key is longer than {most} characters", most = Plain(MAX_KEY_BYTES)),
            KeyError::TooDeep => say!(to, "the key has more than {most} names", most = Plain(MAX_NAMES)),
            KeyError::NoSuchBranch => {
                say!(to, "a key begins with \"system/\", \"user/\", \"types/\" or \"apps/<program>/\"")
            }
            KeyError::NoValueName => say!(to, "the key names a branch, and no value in it"),
        }
    }
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Checks one name of a key. It must have been trimmed.
pub fn check_name(name: &str) -> Result<(), KeyError> {
    if name.is_empty() {
        return Err(KeyError::EmptyName);
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(KeyError::NameTooLong);
    }
    if let Some(bad) = name
        .chars()
        .find(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.')))
    {
        return Err(KeyError::BadCharacter(bad));
    }
    if name.starts_with('.') || name.ends_with('.') {
        return Err(KeyError::Dots);
    }
    Ok(())
}

/// Brings a key into the one form the registry works with: every name
/// trimmed, one `/` between two names, none at the ends. The spelling of
/// the names stays.
pub fn normalize(key: &str) -> Result<String, KeyError> {
    let key = key.trim();
    if key.is_empty() {
        return Err(KeyError::Empty);
    }
    let mut normal = String::with_capacity(key.len());
    for (index, name) in key.split(SEPARATOR).enumerate() {
        if index == MAX_NAMES {
            return Err(KeyError::TooDeep);
        }
        let name = name.trim();
        check_name(name)?;
        if index > 0 {
            normal.push(SEPARATOR);
        }
        normal.push_str(name);
    }
    if normal.len() > MAX_KEY_BYTES {
        return Err(KeyError::TooLong);
    }
    Ok(normal)
}

/// Like [`normalize`], for the key that a listing starts at: nothing at all
/// stands for the whole registry, and a `/` at the end is allowed.
pub fn normalize_prefix(prefix: &str) -> Result<String, KeyError> {
    let prefix = prefix.trim();
    let prefix = prefix.strip_suffix(SEPARATOR).unwrap_or(prefix);
    if prefix.trim().is_empty() {
        return Ok(String::new());
    }
    normalize(prefix)
}

/// The form of a key that keys are compared in.
pub fn lower(key: &str) -> String {
    key.to_ascii_lowercase()
}

/// Whether `key` is `prefix` itself or lies below it. Both must be
/// normalized and in the form of [`lower`]. An empty prefix is above
/// everything.
pub fn is_under(key: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || key
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(SEPARATOR))
}

/// Where a normalized key belongs: its branch (in the form of [`lower`])
/// and the name of the value inside the branch.
pub fn place(key: &str) -> Result<(String, &str), KeyError> {
    let (first, rest) = key.split_once(SEPARATOR).unwrap_or((key, ""));
    if let Some(branch) = BRANCHES.iter().find(|branch| first.eq_ignore_ascii_case(branch)) {
        if rest.is_empty() {
            return Err(KeyError::NoValueName);
        }
        return Ok((String::from(*branch), rest));
    }
    if first.eq_ignore_ascii_case(APPS) {
        return match rest.split_once(SEPARATOR) {
            Some((program, name)) if !name.is_empty() => {
                let mut branch = String::from(APPS);
                branch.push(SEPARATOR);
                branch.push_str(&lower(program));
                Ok((branch, name))
            }
            _ => Err(KeyError::NoValueName),
        };
    }
    Err(KeyError::NoSuchBranch)
}

/// Whether a branch belongs to whoever uses the computer, and not to the computer.
pub fn is_personal(branch: &str) -> bool {
    [USER, TYPES, APPS].iter().any(|personal| is_under(branch, personal))
}

/// The branch of the program with the given name, if that is a name a
/// branch can have.
pub fn branch_of_program(program: &str) -> Option<String> {
    let program = program.trim();
    check_name(program).ok()?;
    let mut branch = String::from(APPS);
    branch.push(SEPARATOR);
    branch.push_str(&lower(program));
    Some(branch)
}

/// The file a branch is stored in, as a path below the folder of the
/// registry: `system.txt`, `apps/clock.txt`.
pub fn file_of_branch(branch: &str) -> String {
    let mut file = String::from(branch);
    file.push_str(FILE_ENDING);
    file
}

/// The branch that is stored in a file, given as a path below the folder of
/// the registry. `None` for a file that is not one of the registry's.
pub fn branch_of_file(file: &str) -> Option<String> {
    let cut = file.len().checked_sub(FILE_ENDING.len())?;
    let (name, ending) = (file.get(..cut)?, file.get(cut..)?);
    if !ending.eq_ignore_ascii_case(FILE_ENDING) {
        return None;
    }
    if BRANCHES.iter().any(|branch| name.eq_ignore_ascii_case(branch)) {
        return Some(lower(name));
    }
    let (folder, program) = name.split_once(SEPARATOR)?;
    if !folder.eq_ignore_ascii_case(APPS) || program.trim() != program {
        return None;
    }
    branch_of_program(program)
}

/// Whether two keys as they stand in a text are the same key: names are
/// compared without regard to case and to the blanks around them. Needs no
/// memory, for the look into the registry before the kernel has any.
pub fn same(first: &str, second: &str) -> bool {
    let mut first = first.trim().split(SEPARATOR);
    let mut second = second.trim().split(SEPARATOR);
    loop {
        match (first.next(), second.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if a.trim().eq_ignore_ascii_case(b.trim()) => {}
            _ => return false,
        }
    }
}
