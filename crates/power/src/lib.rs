//! What the system says about its power: how full the batteries are, whether the
//! computer is plugged in, how warm it is and how bright its screen.
//!
//! The kernel reads all that from the firmware (`duffos-aml` knows how) and
//! keeps it as the records that programs are given ([`duffos_abi::PowerInfo`]).
//! Here is what those records mean ([`Status`], [`Battery`]) and how it is put
//! into words, so that the sign in the taskbar, the page in the settings and the
//! command at the prompt say the same thing in the same way. The words are in
//! the language in use; a `Display` is English, for the log.
//!
//! When nobody can say yet how long a battery lasts is decided here as well
//! ([`Minutes`]).

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod minutes;
mod status;
mod words;

pub use minutes::Minutes;
pub use status::{Battery, Charge, LOW_PERCENT, Speed, Status};
pub use words::{Contents, Degrees, Level, MadeBy, Span};
