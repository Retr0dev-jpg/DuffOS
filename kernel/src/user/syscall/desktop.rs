//! Calls 192 to 207: what the desktop has for programs beyond their one window.
//! So far that is how things are to look, and telling the user something; the
//! other calls of the group are given out in `duffos-abi` and not built.

use alloc::sync::Arc;

use duffos_abi::{Error, call, notify};
use duffos_desk::notices::{Kind, Words};

use super::Outcome;
use crate::gui::desktop;
use crate::settings;
use crate::user::Process;
use crate::user::access::{record_out, text_in, unused};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::APPEARANCE => {
            if let Some(window) = process.window() {
                window.draws_by_theme();
            }
            record_out(process, &settings::appearance(), a[0], a[1])
        }
        call::NOTIFY => tell(process, a),
        call::NOTIFY_WITHDRAW => withdraw(process, a),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// Tells the user something for the program.
fn tell(process: &Arc<Process>, a: [u64; 6]) -> Result<u64, Error> {
    let [text, text_len, kind, argument, argument_len, _] = a;
    unused(&a[5..])?;
    let kind = match kind {
        notify::INFO => Kind::Info,
        notify::WARNING => Kind::Warning,
        notify::PROBLEM => Kind::Problem,
        _ => return Err(Error::BadArgument),
    };
    if text_len.max(argument_len) > notify::MAX_BYTES as u64 {
        return Err(Error::BadArgument);
    }
    let words = Words::read(&text_in(process, text, text_len)?).ok_or(Error::BadArgument)?;
    let argument = Some(text_in(process, argument, argument_len)?).filter(|argument| !argument.is_empty());
    // The argument is one: what starts a program ends each with a zero byte.
    if argument.as_ref().is_some_and(|argument| argument.contains('\0')) {
        return Err(Error::BadArgument);
    }
    desktop::notify_from(process, kind, words, argument).map(u64::from)
}

/// Takes back something the program has told the user.
fn withdraw(process: &Arc<Process>, a: [u64; 6]) -> Result<u64, Error> {
    unused(&a[1..])?;
    let number = u32::try_from(a[0]).map_err(|_| Error::NotFound)?;
    if desktop::withdraw(process, number) { Ok(0) } else { Err(Error::NotFound) }
}
