//! The catalogue: which programs can be had for DuffOS, and which DuffOS.
//!
//! It is a text on any web server, with its signature in a file beside it and
//! the packages in folders around it:
//!
//! ```text
//! DuffOS catalogue 1
//! date = 2027-01-15
//! system = 0.8.0, DuffOS-0.8.0.dsu, 7443210, <SHA-256 as 64 digits>
//!
//! [words]
//! name = Words
//! version = 1.2.0
//! about = Writes letters.
//! file = words-1.2.0/words-1.2.0.duff, 412233, <SHA-256 as 64 digits>
//! needs = dictionary >= 1.0, system >= 0.8.0
//! asks = network, documents
//! reaches = api.example.com, *.example.com:443
//! ```
//!
//! * Empty lines and lines that begin with `#` say nothing. A key that is not
//!   known here is passed over: a later DuffOS may read more. What an older one
//!   must not pass over needs another number in the first line.
//! * `date` is when the catalogue was made. With a time of day behind it
//!   (`2027-01-15 14:30`) two of one day can be told apart.
//! * `system` is the newest DuffOS. It may be missing.
//! * A program has its id in brackets. `about` and `needs` may be missing.
//! * `file` is where the package is, seen from the folder the catalogue is in,
//!   how long it is, and its sum.
//! * `needs` names what has to be there before the program is of any use: other
//!   programs, or packages with data. "At least this version" is the only thing
//!   that can be said about a version. `system` is DuffOS itself.
//! * `asks` and `reaches` are what the note of the program says about its
//!   permissions and its servers, word for word: whoever wants it sees that before
//!   it is fetched. They may be missing. The package says the same once more, and
//!   that is what counts.
//!
//! # What comes from the network and what comes from the maker
//!
//! Whoever is between this computer and the server can put anything in the place
//! of the catalogue, and plain HTTP lets everybody do it. So the first question is
//! the signature, and it cannot be forgotten: a [`Catalogue`] is only made of a
//! [`Signed`] text, and [`Signed::check`] is the only way to one. The sums in the
//! catalogue then stand for the packages, wherever those come from.
//!
//! A signature stays right for ever. Somebody could go on showing the catalogue
//! of last year and so hide that a program has a fault that is mended. That is
//! why [`Catalogue::read`] wants to know the date of the last one that was seen,
//! and refuses an older one.
//!
//! What the maker has signed can still be wrong. Nothing in it is believed that
//! can be looked at, and the first thing that is wrong is named with its line:
//! half a catalogue is not used.
//!
//! # What has to be installed
//!
//! [`resolve`] says what has to be installed for one program, in the order of
//! installing, or why it cannot be. [`updates`](Catalogue::updates) are the
//! installed programs with a newer version, [`gone`](Catalogue::gone) the ones
//! that cannot be had any more, [`update_all`] what has to be installed for all of
//! them.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod read;
mod resolve;
mod signed;

pub use duffos_pack::needs::{MAX_NEEDS, Need, SYSTEM};
pub use read::{
    Catalogue, Download, FORMAT, MAX_BYTES, MAX_DOWNLOAD_BYTES, MAX_PATH_BYTES, MAX_PROGRAMS, Program, Refused, SystemVersion,
    date_text, read_date,
};
pub use resolve::{Item, Trouble, Update, resolve, update_all};
pub use signed::{Keys, Signed};
