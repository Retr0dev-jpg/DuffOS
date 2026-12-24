//! Calls 192 to 207: what the desktop has for programs beyond their one window:
//! more windows, how things are to look, and telling the user something. The other
//! calls of the group are given out in `duffos-abi` and not built.

use alloc::sync::Arc;

use duffos_abi::{Error, call, notify};
use duffos_desk::notices::{Kind, Words};

use super::Outcome;
use super::window::take_event;
use crate::gui::desktop;
use crate::gui::window::WindowEvent;
use crate::settings;
use crate::user::access::{record_out, text_in, unused};
use crate::user::{Process, windows};

/// Answers a call. Where it is about one window, that is the one with the number
/// `window`.
pub(super) fn call(process: &Arc<Process>, number: u64, window: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::WINDOW_OPEN => unused(&a[2..]).and_then(|()| windows::open(process, a[0], a[1])),
        call::WINDOW_CLOSE => unused(&a).and_then(|()| windows::close(process, window)),
        call::WINDOW_EVENT_ANY => unused(&a[2..]).and_then(|()| event_any(process, a[0], a[1])),
        call::WINDOW_POST => unused(&a[1..]).and_then(|()| post(process, window, a[0])),
        call::APPEARANCE => {
            process.windows.all().for_each(|window| window.draws_by_theme());
            record_out(process, &settings::appearance(), a[0], a[1])
        }
        call::NOTIFY => tell(process, a),
        call::NOTIFY_WITHDRAW => withdraw(process, a),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// Hands the program what has happened first to any of its windows, and answers the number
/// of that window.
fn event_any(process: &Process, record: u64, milliseconds: u64) -> Result<u64, Error> {
    let main = process.windows.main().ok_or(Error::NoWindow)?;
    take_event(process, record, milliseconds, |timeout, stop| {
        main.next_event_of_all(|| process.windows.all(), timeout, stop)
    })
    .map(u64::from)
}

/// Puts a value among the events of a window of the program.
fn post(process: &Process, window: u64, value: u64) -> Result<u64, Error> {
    let window = process.windows.named(window)?;
    if window.send(WindowEvent::Posted(value)) { Ok(0) } else { Err(Error::Busy) }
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
