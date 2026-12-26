//! What programs ask for, and what was said to that.
//!
//! * [`asks`]: the words a program asks for permissions with, and what each of them is to the user,
//! * [`identity`]: who a program is, and where the answer about it is kept,
//! * [`records`]: all answers there are, as Settings shows and changes them, and the one that the Installer writes.
//!
//! What a program may do with that, file by file and call by call, the crate `duffos-guard` decides, which only
//! the kernel is made of. This one is for the Installer and for Settings as well. They must not read an answer in
//! another way than the kernel does.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod asks;
pub mod identity;
pub mod records;
