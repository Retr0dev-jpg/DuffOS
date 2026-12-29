//! Calls 192 to 207: what the desktop has for programs beyond their one window:
//! more windows, how things are to look, telling the user something, and the size of the
//! screen.

use alloc::format;
use alloc::sync::Arc;

use duffos_abi::{Error, ScreenRecord, call, notify, screen};
use duffos_desk::notices::{Kind, Words};
use duffos_guard::rules::Need;
use duffos_kcore::display::{Size, Trouble};
use duffos_kcore::settings::AUTOMATIC;
use duffos_registry::Value;
use duffos_registry::system::SCREEN_SIZE;

use super::window::take_event;
use super::{Outcome, failed};
use crate::gui::desktop;
use crate::gui::desktop::resolution::{self, Unchanged};
use crate::gui::window::WindowEvent;
use crate::user::access::{record_out, records_out, text_in, unused};
use crate::user::{Process, windows};
use crate::{display, registry, rights, settings};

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
        call::SCREENS => unused(&a[2..]).and_then(|()| screens(process, a[0], a[1])),
        call::SCREEN_SET => unused(&a[3..]).and_then(|()| screen_set(process, a[0], a[1], a[2])),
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

/// The screens there are: one, or none.
fn screens(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let flags = if display::is_live() { screen::LIVE } else { 0 };
    let record = |size: Size| ScreenRecord { flags, width: size.width, height: size.height, ..ScreenRecord::default() };
    records_out(process, display::current().map(record).as_slice(), buffer, buffer_len)
}

/// Gives the screen another size and has the user asked whether it stays. Only then is it written down
/// for the next start.
fn screen_set(process: &Process, number: u64, width: u64, height: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    rights::key(process, SCREEN_SIZE, Need::Write)?;
    if !display::is_live() {
        return Err(Error::Unsupported);
    }
    let chosen = match (number, u32::try_from(width), u32::try_from(height)) {
        (0, Ok(0), Ok(0)) => None,
        (0, Ok(width), Ok(height)) => Some(Size::new(width, height)),
        _ => return Err(Error::BadArgument),
    };
    let size = match chosen {
        Some(size) => display::sizes().contains(&size).then_some(size),
        None => display::after_restart(None),
    }
    .ok_or(Error::BadArgument)?;
    // There is nothing to ask about the size that the screen has.
    if display::current() != Some(size) {
        let stays = resolution::try_size(size, &|| process.is_killed()).map_err(|why| match why {
            Unchanged::NotNow => Error::Busy,
            Unchanged::NoMemory => Error::NoMemory,
            Unchanged::Adapter(Trouble::NotOffered) => Error::BadArgument,
            Unchanged::Adapter(_) => Error::DeviceRefused,
        })?;
        if !stays {
            return Ok(0);
        }
    }
    let value = chosen.map_or(Value::from(AUTOMATIC), |size| Value::Text(format!("{size}")));
    let written = registry::write(SCREEN_SIZE, value).map_err(|_| Error::BranchFull)?;
    // The size is in use; what failed is the way to the disk.
    written.stored.map_err(|error| failed(process, error))?;
    Ok(1)
}
