//! Which files the programs have open.
//!
//! None, ever: every call names the file it is about, and has let go of it when it returns.
//! Step 9.24 gives programs files that stay open, and answers this question then. Whoever
//! closes a volume asks it already.

use alloc::string::String;

/// The program that has a file open on the volume with this number, if there is one.
pub fn open_on(_volume: u32) -> Option<String> {
    None
}
