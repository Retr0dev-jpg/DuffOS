//! What the computer starts: the list of systems that its firmware has, and which
//! of them comes next. For programs of the system.
//!
//! The firmware keeps that in variables ([`duffos_boot::variables`] has those that
//! can be used, [`duffos_boot::entry`] what is in them). Not every computer lets
//! them be used while a system runs, and one on which that went wrong is not asked
//! again. A program that would like to have something there, but gets on without,
//! says so with [`if_offered`].
//!
//! ```ignore
//! // Another system, once. Where that cannot be done, the user has to choose it.
//! match boot::if_offered(boot::set_next(Some(entry)))? {
//!     Some(()) => system::restart(),
//!     None => explain(),
//! }
//! ```

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::{Error, call};
pub use duffos_boot::entry::{self, LoadOption, Variables};
pub use duffos_boot::origin::HardDrive;
use duffos_boot::variables::MAX_BYTES;
use duffos_fs::gpt::Guid;
use duffos_lang::{Plain, Say, Speaker, shown};

use crate::{fs, sys};

/// Why a variable could not be read or written: "the firmware reported an error
/// (SetVariable answers OUT_OF_RESOURCES)". In English as it stands, and through
/// [`crate::lang::shown`] in the language of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// [`Error::NotOffered`] if there are no variables to use, and
    /// [`Error::FirmwareError`] if the firmware has said that it cannot do it.
    pub error: Error,
    /// What the system adds to it, in the language of the user. Empty for nothing.
    why: String,
}

impl Failure {
    /// Has to be made before the program asks the system for anything else.
    fn new(error: Error) -> Self {
        let why = match error {
            Error::NotOffered | Error::FirmwareError => fs::error_detail(),
            _ => String::new(),
        };
        Self { error, why }
    }
}

impl Say for Failure {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        if self.why.is_empty() {
            self.error.say(to)
        } else {
            to.say("{error} ({why})", &[("error", &self.error), ("why", &Plain(&self.why))])
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Makes `None` of a failure that only says that this computer has no variables to
/// use, for whoever does without them.
pub fn if_offered<T>(result: Result<T, Failure>) -> Result<Option<T>, Failure> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(failure) if failure.error == Error::NotOffered => Ok(None),
        Err(failure) => Err(failure),
    }
}

/// Reads a variable, one of those that may be read. `None` if the firmware does not
/// have it, which is quite usual: there is a `BootNext` only between the wish and the
/// start.
pub fn read(name: &str) -> Result<Option<Vec<u8>>, Failure> {
    let mut value = alloc::vec![0; MAX_BYTES];
    let ((name_at, name_len), (value_at, value_len)) = (sys::span(name.as_bytes()), sys::span_mut(&mut value));
    // SAFETY: the kernel reads the name, and writes at most `value_len` bytes to the
    // buffer, which is this function's.
    match unsafe { sys::ask(call::FIRMWARE_READ, [name_at, name_len, value_at, value_len, 0, 0]) } {
        Ok(length) => {
            value.truncate(length as usize);
            Ok(Some(value))
        }
        Err(Error::NotFound) => Ok(None),
        Err(error) => Err(Failure::new(error)),
    }
}

/// Writes a variable, one of those that may be written, for every start from now on;
/// without any data, takes it away. What is not a value for this variable is
/// [`Error::BadArgument`].
pub fn write(name: &str, data: &[u8]) -> Result<(), Failure> {
    let ((name_at, name_len), (data_at, data_len)) = (sys::span(name.as_bytes()), sys::span(data));
    // SAFETY: the kernel only reads both.
    unsafe { sys::ask(call::FIRMWARE_WRITE, [name_at, name_len, data_at, data_len, 0, 0]) }
        .map(|_| ())
        .map_err(Failure::new)
}

/// The variables, for [`entry::install_entry`] and its kind. What those say about an
/// error is in the language of the user.
pub struct Firmware;

impl Variables for Firmware {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        read(name).map_err(|failure| shown(&failure).to_string())
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        write(name, data).map_err(|failure| shown(&failure).to_string())
    }
}

/// Reads a variable that has numbers of entries in it.
fn numbers(name: &str) -> Result<Vec<u16>, Failure> {
    let value = read(name)?.unwrap_or_default();
    Ok(value.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
}

/// The numbers of the entries in the order in which the firmware tries them.
pub fn order() -> Result<Vec<u16>, Failure> {
    numbers("BootOrder")
}

/// Has the firmware try the entries in this order. Those that are not in it stay, and
/// can be chosen in its menu.
pub fn set_order(order: &[u16]) -> Result<(), Failure> {
    let bytes: Vec<u8> = order.iter().flat_map(|number| number.to_le_bytes()).collect();
    write("BootOrder", &bytes)
}

/// What the entry with this number says. `None` if there is none, or if what is there
/// cannot be read.
pub fn entry(number: u16) -> Result<Option<LoadOption>, Failure> {
    Ok(read(&alloc::format!("Boot{number:04X}"))?.as_deref().and_then(LoadOption::parse))
}

/// The entry that this start came from, if the firmware says so.
pub fn current() -> Result<Option<u16>, Failure> {
    Ok(numbers("BootCurrent")?.first().copied())
}

/// The entry that the next start takes, once, if somebody has asked for one.
pub fn next() -> Result<Option<u16>, Failure> {
    Ok(numbers("BootNext")?.first().copied())
}

/// Has the next start take the entry with this number, once; `None` takes the wish back.
pub fn set_next(number: Option<u16>) -> Result<(), Failure> {
    match number {
        Some(number) => write("BootNext", &number.to_le_bytes()),
        None => write("BootNext", &[]),
    }
}

/// Makes an entry for a file on a partition, or finds the one there is, and puts it first
/// in the order. Answers its number.
pub fn install_entry(option: &LoadOption) -> Result<u16, entry::EntryError> {
    entry::install_entry(&mut Firmware, option)
}

/// Takes away every entry of DuffOS for the partition with this GUID, and answers how many
/// there were.
pub fn remove_entry(partition: Guid) -> Result<usize, entry::EntryError> {
    entry::remove_entry(&mut Firmware, partition)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_does_without_the_variables_hears_of_no_error() {
        let failed = |error| Failure { error, why: "SetVariable answers WRITE_PROTECTED".into() };
        assert_eq!(if_offered(Ok(3)), Ok(Some(3)));
        assert_eq!(if_offered::<()>(Err(failed(Error::NotOffered))), Ok(None));
        let refused = failed(Error::FirmwareError);
        assert_eq!(refused.to_string(), "the firmware reported an error (SetVariable answers WRITE_PROTECTED)");
        assert_eq!(if_offered::<()>(Err(refused.clone())), Err(refused));
    }
}
