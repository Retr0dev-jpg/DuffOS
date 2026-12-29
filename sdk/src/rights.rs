//! Administrator rights: what a program of the system does for one user and what holds for all.
//!
//! On a computer with accounts, what is not the user's alone needs an administrator: the folders
//! of the system, the branch `system` of the registry, the network, the files of the others. The
//! system refuses it with [`Error::NotAllowed`]. A program of the system can have an administrator
//! asked, with a reason: the question comes in the panel of the system, over everything else, and
//! the password that is typed there reaches no program. A yes holds until the program ends or
//! gives the rights back ([`give_back`]).
//!
//! ```ignore
//! let reason = said!("Change the size of the screen");
//! rights::with_administrator(&reason, || registry::write(key, &value))?;
//! ```
//!
//! On a computer without accounts nobody is asked and nothing is refused, so a program need not
//! look which of the two it is on. A program that is not of the system is never given these
//! rights, and one that opens files of others for the user, as Notepad does, does not ask: what
//! it is given to open could ask through it.

use alloc::format;

use duffos_abi::{Error, call, user};
use duffos_lang::{Said, Say, shown};

use crate::{fs, sys};

/// Has an administrator asked whether the program may do what `reason` says ("Change the size
/// of the screen"), unless that was allowed already. Comes back with the answer:
/// [`Error::Cancelled`] if it is no. Whoever has said no knows why nothing happens, and is not to
/// be told. Any other error says that nobody could be asked.
///
/// The one who is asked reads the reason in the language in use, and the log has it in English.
/// Everybody can read the log: what the files of a user are called is nothing to say in English.
pub fn as_administrator(reason: &dyn Say) -> Result<(), Error> {
    elevate(&format!("{}", shown(reason)), &format!("{}", Said::of(reason)))
}

fn elevate(in_words: &str, in_english: &str) -> Result<(), Error> {
    let ((words_at, words_len), (english_at, english_len)) =
        (sys::span(in_words.as_bytes()), sys::span(in_english.as_bytes()));
    // SAFETY: the kernel only reads the two texts.
    unsafe { sys::ask(call::ELEVATE, [words_at, words_len, english_at, english_len, 0, 0]) }.map(|_| ())
}

/// Gives back what an administrator has allowed, once that is done: for a program that goes on with
/// something else, which nobody has said yes to.
pub fn give_back() {
    // It is refused to a program that never has them.
    let _ = elevate("", "");
}

/// Whether the call that has failed with `error` a moment ago would have gone well if an
/// administrator had allowed it. To be asked right after that call.
pub fn needs_administrator(error: Error) -> bool {
    error == Error::NotAllowed && fs::error_detail() == user::NEEDS_ADMINISTRATOR
}

/// Does something, and if that needs an administrator who has not been asked yet, has him asked
/// with `reason` and does it again. What was done by then is done a second time.
pub fn with_administrator<T>(reason: &dyn Say, mut what: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    match what() {
        Err(error) if needs_administrator(error) => {
            as_administrator(reason)?;
            what()
        }
        done => done,
    }
}
