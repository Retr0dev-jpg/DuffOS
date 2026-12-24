//! Libraries: code that several programs use and that is on the disk and in memory once.
//!
//! What a library offers is a table of functions, which the contract of the system calls
//! describes ([`duffos_abi::library`]). [`open`] puts the library into the memory of the program and hands
//! out its table. That is for the module that makes something of it: a program that wants an
//! encrypted connection uses [`crate::web`], and does not see that there is a library behind it.
//!
//! A library is a file that somebody can have taken away, or an older one than the program was built for. So
//! whoever opens one has to be ready to do without it: [`Error::NotFound`] and [`Error::WrongVersion`] are
//! answers like others, and [`crate::process::describe`] has words for them.
//!
//! A library is made with the macro [`library!`](crate::library), from a crate that looks like a program: it has the
//! allocator of this SDK, asks the system for its own memory, and has the numbers and texts that change
//! in a copy of its own in each program. What it does not have is the beginning of a program: it knows no
//! arguments, and it speaks English, so what it has to say it says with numbers. It cannot tell the threads
//! of the program from each other either: if it panics, the program is over, also in a thread
//! whose panic would be its own end and nobody else's.

use duffos_abi::{Error, LibraryHead, TlsTable, call};

use crate::sys;

/// The table of a library.
///
/// # Safety
///
/// It begins with a [`LibraryHead`], and is what the library [`Table::NAME`] has from the version
/// [`Table::INTERFACE`] on.
pub unsafe trait Table: Sized + 'static {
    /// What the library is called: its file is `/System/Libraries/<name>.dlib`.
    const NAME: &'static str;
    /// The version of the table in which all of these functions are there.
    const INTERFACE: u32;
}

// SAFETY: the contract says so.
unsafe impl Table for TlsTable {
    const NAME: &'static str = "tls";
    const INTERFACE: u32 = 1;
}

/// Puts a library into the memory of the program, where it stays until the program ends, and answers its
/// table. Whoever asks again gets the same one, and quickly.
pub fn open<T: Table>() -> Result<&'static T, Error> {
    let (name, length) = sys::span(T::NAME.as_bytes());
    let table = sys::ask_plain(call::LIBRARY_OPEN, [name, length, T::INTERFACE.into(), 0, 0, 0])?;
    // SAFETY: the kernel has looked at the head there, and that the table is as long as it says, in
    // a part of the file in which nothing changes once it is loaded. It leaves it there until the program ends.
    let head = unsafe { &*(table as *const LibraryHead) };
    if (head.bytes as usize) < size_of::<T>() {
        return Err(Error::WrongVersion);
    }
    // SAFETY: the table is long enough, and of the version of `T` or a later one, which has all that the earlier
    // one has.
    Ok(unsafe { &*(table as *const T) })
}
