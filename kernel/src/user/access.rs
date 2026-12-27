//! Copying in and out of the memory of a program.
//!
//! A pointer that a program passes is never used as one. The bytes behind it
//! are copied by way of the page tables of the program
//! ([`crate::mm::user::AddressSpace::read`]), which fails, without a fault,
//! where the program itself could not read or write. The calls do that with
//! the functions here; only what goes straight to its place, such as the
//! pixels of a window, is read by the call itself, in the same way.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{Error, Plain};
use duffos_fs::path;

use super::Process;
use crate::room;

/// The longest text a call takes: a path, mostly.
const MAX_TEXT_BYTES: usize = 4096;

/// A length that a program passed, as the kernel counts.
pub(super) fn length(value: u64) -> Result<usize, Error> {
    usize::try_from(value).map_err(|_| Error::BadAddress)
}

/// Fails unless the arguments a call does not look at are zero. The calls
/// since the second version of the contract ask for that, so that what is
/// zero today can be given a meaning later.
pub(super) fn unused(arguments: &[u64]) -> Result<(), Error> {
    if arguments.iter().all(|argument| *argument == 0) { Ok(()) } else { Err(Error::BadArgument) }
}

/// Fails unless the program may read (or, with `write`, read and write)
/// all of the memory it named.
pub(super) fn check(process: &Process, address: u64, length: usize, write: bool) -> Result<(), Error> {
    process.with_memory(|memory| {
        if memory.space.is_accessible(address, length, write) { Ok(()) } else { Err(Error::BadAddress) }
    })
}

/// How much is copied before the memory of the program is let go of for a moment. All of it may have to
/// come from the disk, and the other threads of the program want something of it too.
const PIECE_BYTES: usize = 256 * 1024;

/// Copies memory of the program into `buffer`.
pub(super) fn copy_in(process: &Process, address: u64, buffer: &mut [u8]) -> Result<(), Error> {
    pieces(address, buffer.chunks_mut(PIECE_BYTES)).try_for_each(|(address, piece)| {
        still_wanted(process)?;
        process.with_memory(|memory| if memory.space.read(address?, piece) { Ok(()) } else { Err(Error::BadAddress) })
    })
}

/// Copies `data` into memory of the program.
pub(super) fn copy_out(process: &Process, address: u64, data: &[u8]) -> Result<(), Error> {
    pieces(address, data.chunks(PIECE_BYTES)).try_for_each(|(address, piece)| {
        still_wanted(process)?;
        process.with_memory(|memory| if memory.space.write(address?, piece) { Ok(()) } else { Err(Error::BadAddress) })
    })
}

/// The pieces, each with the address of the program where it belongs, counted from `address` on.
fn pieces<P>(address: u64, pieces: impl Iterator<Item = P>) -> impl Iterator<Item = (Result<u64, Error>, P)> {
    let place = move |index: usize| address.checked_add((index * PIECE_BYTES) as u64).ok_or(Error::BadAddress);
    pieces.enumerate().map(move |(index, piece)| (place(index), piece))
}

/// Fails once somebody wants the program ended: nobody looks at what is copied any more.
fn still_wanted(process: &Process) -> Result<(), Error> {
    if process.is_killed() { Err(Error::Interrupted) } else { Ok(()) }
}

/// Copies `length` bytes of the program's memory, `max` at most.
pub(super) fn bytes_in(process: &Process, address: u64, length: u64, max: usize) -> Result<Vec<u8>, Error> {
    let length = self::length(length)?;
    if length > max {
        return Err(Error::BadArgument);
    }
    let mut bytes = room::zeros(length).map_err(|_| Error::NoMemory)?;
    copy_in(process, address, &mut bytes)?;
    Ok(bytes)
}

/// Copies a text out of the program's memory.
pub(super) fn text_in(process: &Process, address: u64, length: u64) -> Result<String, Error> {
    String::from_utf8(bytes_in(process, address, length, MAX_TEXT_BYTES)?).map_err(|_| Error::BadText)
}

/// Hands a text to the program, if its buffer holds all of it. Answers the
/// length of the text either way.
pub(super) fn text_out(process: &Process, text: &str, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    if text.len() as u64 <= buffer_len {
        copy_out(process, buffer, text.as_bytes())?;
    }
    Ok(text.len() as u64)
}

/// Writes records into a program's buffer if it holds them all; answers
/// the bytes they take either way.
pub(super) fn records_out<T: Plain>(process: &Process, records: &[T], buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let needed = size_of_val(records);
    if needed as u64 <= buffer_len {
        let mut bytes = room::list(needed).map_err(|_| Error::NoMemory)?;
        for record in records {
            bytes.extend_from_slice(duffos_abi::bytes_of(record));
        }
        copy_out(process, buffer, &bytes)?;
    }
    Ok(needed as u64)
}

/// Hands a record to the program that may grow in a later version of the
/// contract: as much of it as the program has room for, which is all it knew
/// of when it was built. Answers how long the whole record is.
pub(super) fn record_out<T: Plain>(process: &Process, record: &T, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let bytes = duffos_abi::bytes_of(record);
    let room = length(buffer_len)?.min(bytes.len());
    copy_out(process, buffer, &bytes[..room])?;
    Ok(bytes.len() as u64)
}

/// Copies a record out of the memory of the program that may have grown since the program was built, or
/// may grow until the kernel is: `length` says how long it is for the program. What the kernel does not know
/// has to be zero.
pub(super) fn record_in<T: Plain>(process: &Process, address: u64, length: u64) -> Result<T, Error> {
    let bytes = bytes_in(process, address, length, MAX_TEXT_BYTES)?;
    let (_, unknown) = bytes.split_at_checked(size_of::<T>()).ok_or(Error::BadArgument)?;
    if unknown.iter().any(|byte| *byte != 0) {
        return Err(Error::BadArgument);
    }
    duffos_abi::from_bytes(&bytes).ok_or(Error::BadArgument)
}

/// A path as a program has named it. It says nothing yet about where the file is, nor whether the
/// program may use it: that is for the judge to say ([`crate::rights::Judge`]), and what he answers is
/// what the file system is asked for. So that nobody forgets him, this is no text.
pub struct Named(String);

impl Named {
    /// The one that `text` is, seen from `folder`: a path that does not begin at the root is read from
    /// there. Both are as programs know them.
    pub fn from(folder: &str, text: &str) -> Result<Self, Error> {
        if text.is_empty() {
            return Err(Error::InvalidName);
        }
        Ok(Self(path::normalize(if text.starts_with(path::SEPARATOR) { path::ROOT } else { folder }, text)))
    }

    /// The absolute path, in its normal form, as the user and the programs know it.
    pub fn shown(&self) -> &str {
        &self.0
    }
}

/// Copies a path out of the program's memory. A path that does not begin at the root is
/// read from the current folder of the program.
pub(super) fn path_in(process: &Process, address: u64, length: u64) -> Result<Named, Error> {
    Named::from(&process.folder(), &text_in(process, address, length)?)
}
