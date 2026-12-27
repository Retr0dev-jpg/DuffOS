//! The registry: the settings of the system and of the programs.
//!
//! A value is kept under a key, a path of names such as
//! `apps/clock/show seconds`, and is a text, a whole number, yes or no, or
//! a list of texts ([`Value`]). What is stored is on the disk when the call
//! returns and is there again after a restart.
//!
//! Every program may read what lies under `system/` and `types/`. A program may read and
//! change what lies under `apps/<id>/`, with the id it gives itself in [`crate::program!`];
//! the programs of the system may use every key. On a computer with accounts, what lies under
//! `user/`, `types/` and `apps/` is that of the user who is signed in, and to change what lies
//! under `system/`, which is everybody's, takes an administrator.
//!
//! ```ignore
//! use duffos_sdk::registry::{self, Value};
//!
//! let runs = registry::read_number("apps/hello/runs").unwrap_or(0);
//! registry::write("apps/hello/runs", &Value::Number(runs + 1))?;
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{Error, call};
use duffos_registry::Line;
pub use duffos_registry::{Value, first_start, key, network, printers, system, updates};

use crate::{sys, users};

/// Makes a call that answers with a text, with a buffer that grows until
/// the text fits.
fn text_of(number: u64, key: &str) -> Result<String, Error> {
    let (key_at, key_len) = sys::span(key.as_bytes());
    let mut buffer = alloc::vec![0u8; 256];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel reads the key and writes at most `buffer_len`
        // bytes to the buffer, which is this function's.
        let needed = unsafe { sys::ask(number, [key_at, key_len, buffer_at, buffer_len, 0, 0]) }? as usize;
        if needed <= buffer.len() {
            buffer.truncate(needed);
            return String::from_utf8(buffer).map_err(|_| Error::BadText);
        }
        // The value may grow between two calls: ask again as often as it
        // takes.
        buffer.resize(needed, 0);
    }
}

/// The value at `key`. `Ok(None)` if nothing is stored there.
pub fn read(key: &str) -> Result<Option<Value>, Error> {
    match text_of(call::REGISTRY_READ, key) {
        Ok(text) => Value::parse(&text).map(Some).map_err(|_| Error::BadValue),
        Err(Error::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The text at `key`; `None` if nothing is stored there, or something that
/// is no text.
pub fn read_text(key: &str) -> Option<String> {
    match read(key) {
        Ok(Some(Value::Text(text))) => Some(text),
        _ => None,
    }
}

/// The number at `key`; `None` if nothing is stored there, or something
/// that is no number.
pub fn read_number(key: &str) -> Option<i64> {
    read(key).ok().flatten().and_then(|value| value.as_number())
}

/// Yes or no at `key`; `None` if nothing is stored there, or something
/// else.
pub fn read_yes_no(key: &str) -> Option<bool> {
    read(key).ok().flatten().and_then(|value| value.as_yes_no())
}

/// Stores `value` at `key`. Returns whether that changed anything: storing
/// what is there already does not.
///
/// An error of the file system ([`Error::NoSpace`], [`Error::NotMounted`]
/// and the like) says that the value is in use and could not be written to
/// the disk: it is gone at the next start.
pub fn write(key: &str, value: &Value) -> Result<bool, Error> {
    let text = format!("{value}");
    let (key_at, key_len) = sys::span(key.as_bytes());
    let (text_at, text_len) = sys::span(text.as_bytes());
    // SAFETY: the kernel only reads the key and the text.
    unsafe { sys::ask(call::REGISTRY_WRITE, [key_at, key_len, text_at, text_len, 0, 0]) }.map(|changed| changed != 0)
}

/// Where a program of the system writes a setting that has `key` for the whole computer, such as
/// [`system::THEME`]: if it is a matter of taste and the computer has users, to what the user has
/// for himself. It is read by [`system::read`], which looks in both places.
pub fn settings_key(key: &str) -> String {
    system::personal(key).filter(|_| users::has_accounts()).unwrap_or_else(|| String::from(key))
}

/// The file of the volume that the value at `key` is kept in, for a program that tells the user:
/// one for each branch. `None` if nothing can be kept at such a key.
pub fn file_of(key: &str) -> Option<String> {
    let (branch, _) = key::place(key).ok()?;
    let is_everybodys = [key::SYSTEM, key::SECRET].iter().any(|common| key::same(&branch, common));
    let own = if is_everybodys { None } else { users::signed_in() };
    let file = key::file_of_branch(&branch);
    Some(match own {
        Some(user) => format!("/System/Users/{}/Registry/{file}", user.number),
        None => format!("/System/Registry/{file}"),
    })
}

/// Takes the value at `key` away. Returns whether there was one.
pub fn remove(key: &str) -> Result<bool, Error> {
    let (key_at, key_len) = sys::span(key.as_bytes());
    // SAFETY: the kernel only reads the key.
    unsafe { sys::ask(call::REGISTRY_REMOVE, [key_at, key_len, 0, 0, 0, 0]) }.map(|removed| removed != 0)
}

/// Puts the settings back to what a new system has, those of the computer and those of
/// whoever uses it. The programs that are installed stay, and the language, the keyboard and
/// the time zone. Returns the folders with the files as they were: nothing is deleted. Needs
/// an administrator ([`crate::rights`]).
pub fn put_back() -> Result<Vec<String>, Error> {
    let mut buffer = alloc::vec![0u8; 4096];
    let (at, len) = sys::span_mut(&mut buffer);
    // SAFETY: the kernel writes at most `len` bytes to the buffer, which is this function's.
    let written = unsafe { sys::ask(call::REGISTRY_RESET, [at, len, 0, 0, 0, 0]) }? as usize;
    let folders = str::from_utf8(buffer.get(..written).unwrap_or_default()).map_err(|_| Error::BadText)?;
    Ok(folders.lines().map(String::from).collect())
}

/// Reads the lines the kernel writes for a listing: `key = value` on each.
/// A line that says nothing is passed over.
pub fn parse_list(text: &str) -> Vec<(String, Value)> {
    text.lines()
        .filter_map(|line| match duffos_registry::split_line(line) {
            Line::Value { key, value } => Some((String::from(key), Value::parse(value).ok()?)),
            _ => None,
        })
        .collect()
}

/// Everything at or below `key`, as whole keys with their values, in the
/// order of the keys. An empty key lists the whole registry.
pub fn list(key: &str) -> Result<Vec<(String, Value)>, Error> {
    Ok(parse_list(&text_of(call::REGISTRY_LIST, key)?))
}

fn changed_after(key: &str, since: u64, milliseconds: u64) -> Result<u64, Error> {
    let (key_at, key_len) = sys::span(key.as_bytes());
    // SAFETY: the kernel only reads the key.
    unsafe { sys::ask(call::REGISTRY_WATCH, [key_at, key_len, since, milliseconds, 0, 0]) }
}

/// Follows a part of the registry: says when a value at or below a key was
/// stored, changed or taken away, by this program or by anybody else.
///
/// ```ignore
/// let mut watch = Watch::new("system/desktop")?;
/// let mut colour = registry::read_text("system/desktop/colour");
/// while watch.wait(duffos_sdk::abi::FOREVER)? {
///     colour = registry::read_text("system/desktop/colour");
/// }
/// ```
pub struct Watch {
    key: String,
    /// The count of the last change this watch knows of.
    since: u64,
}

impl Watch {
    /// Begins to follow what lies at or below `key` (everything, if it is
    /// empty). Values that are read after this call are followed without a
    /// gap: a change between the reading and the next [`Watch::wait`] is
    /// told by that wait.
    pub fn new(key: &str) -> Result<Self, Error> {
        let since = match changed_after(key, 0, 0) {
            Ok(count) => count,
            // Nothing there has changed since the system started.
            Err(Error::TimedOut) => 0,
            Err(error) => return Err(error),
        };
        Ok(Self {
            key: String::from(key),
            since,
        })
    }

    /// Waits for a change, `milliseconds` at most
    /// ([`duffos_abi::FOREVER`]: without a limit). `Ok(false)`: nothing
    /// changed in that time. The call does not say what changed: read what
    /// matters again.
    pub fn wait(&mut self, milliseconds: u64) -> Result<bool, Error> {
        match changed_after(&self.key, self.since, milliseconds) {
            Ok(count) => {
                self.since = count;
                Ok(true)
            }
            Err(Error::TimedOut) => Ok(false),
            Err(error) => Err(error),
        }
    }
}
