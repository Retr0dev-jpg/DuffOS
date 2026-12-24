//! The text console of the firmware.
//!
//! A computer has one while the firmware runs it: the screen and the keyboard, and on
//! some a serial port as well, which then shows the same.

use core::fmt::Write;
use core::time::Duration;

use uefi::proto::console::text::{self, Color, ScanCode};
use uefi::{Char16, boot, system, table};

use crate::menu::{Console, Key, Look};

/// How often the keyboard is asked for a key while somebody waits for one.
const POLL: Duration = Duration::from_millis(20);
/// How often that is in a second.
const POLLS_A_SECOND: u32 = 50;
/// What the Enter key sends.
const ENTER: Char16 = uefi::char16!('\r');

/// Whether the firmware has a console that shows something and has keys. Its functions
/// must not be used otherwise.
fn is_there() -> bool {
    table::system_table_raw().is_some_and(|table| {
        // SAFETY: the firmware keeps its table where it says, and the services for
        // starting run: who calls this has not left them.
        let table = unsafe { table.as_ref() };
        !table.boot_services.is_null() && !table.stdin.is_null() && !table.stdout.is_null()
    })
}

/// The next key that was pressed and that nobody has asked for yet.
fn next_key() -> Option<text::Key> {
    // A keyboard that reports an error has no key either.
    system::with_stdin(|keys| keys.read_key().ok().flatten())
}

/// Waits until somebody presses a key. Comes back at once if there is no keyboard to do
/// that with.
pub fn wait_for_key() {
    while is_there() && next_key().is_none() {
        boot::stall(POLL);
    }
}

/// Whether F8 is held down, or was pressed since the firmware began to read what it has
/// started. All other keys are forgotten.
///
/// If it is not, this takes [`LOOKS`] times [`POLL`], an eighth of a second. The firmware
/// fetches keys from the keyboard now and then, and does not come to it while it reads
/// from a disk: what was pressed meanwhile arrives up to 35 ms after that. And of a key
/// that is held down a keyboard says so again and again: half a second after it went down
/// for the first time, and then 11 times a second if it is one of the slowest. So one that
/// was down for that long is found however fast the disk is.
pub fn is_asked_for() -> bool {
    is_there() && is_among(next_key, || boot::stall(POLL), LOOKS, |key| key == F8)
}

/// The same for the boot manager, which waits for half a second: long enough to press a
/// key when something shows on the screen. The space bar will do as well, because on some
/// keyboards F8 is something else until another key is held down with it.
pub fn is_asked_for_in_half_a_second() -> bool {
    is_there() && is_among(next_key, || boot::stall(POLL), POLLS_A_SECOND / 2, |key| key == F8 || key == SPACE)
}

const F8: text::Key = text::Key::Special(ScanCode::FUNCTION_8);
const SPACE: text::Key = text::Key::Printable(uefi::char16!(' '));

/// How often the keyboard is asked for F8, besides the first time.
const LOOKS: u32 = 6;

/// Whether a key that `is_wanted` is among those that `next` has, or that come while this
/// waits `looks` times.
fn is_among(
    mut next: impl FnMut() -> Option<text::Key>,
    mut wait: impl FnMut(),
    looks: u32,
    is_wanted: impl Fn(text::Key) -> bool,
) -> bool {
    /// More keys than the firmware keeps. One that never runs out of them does not work.
    const MOST_KEYS: usize = 256;
    for look in 0..=looks {
        if look > 0 {
            wait();
        }
        // All keys are taken and not only those up to the first that is wanted: what is
        // left would choose something in the list.
        if core::iter::from_fn(&mut next).take(MOST_KEYS).filter(|key| is_wanted(*key)).count() > 0 {
            return true;
        }
    }
    false
}

/// The console of the firmware, for as long as something is asked there.
pub struct FirmwareConsole {
    columns: usize,
}

impl FirmwareConsole {
    /// `None` if the firmware has none.
    pub fn open() -> Option<Self> {
        if !is_there() {
            return None;
        }
        let mode = system::with_stdout(|screen| screen.current_mode()).ok()??;
        // Whoever stands in front of a question must not be thrown out: the firmware
        // starts the computer again if nothing has started within five minutes.
        let _ = boot::set_watchdog_timer(0, 0, None);
        let _ = system::with_stdout(|screen| screen.enable_cursor(false));
        Some(Self { columns: mode.columns() })
    }
}

impl Drop for FirmwareConsole {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Console for FirmwareConsole {
    fn columns(&self) -> usize {
        self.columns
    }

    fn clear(&mut self) {
        system::with_stdout(|screen| {
            // What a console cannot do it leaves out, and there is nobody to tell.
            let _ = screen.set_color(Color::LightGray, Color::Black);
            let _ = screen.clear();
        });
    }

    fn line(&mut self, row: usize, text: &str, look: Look) {
        let (letters, ground) = match look {
            Look::Plain => (Color::LightGray, Color::Black),
            Look::Bright => (Color::White, Color::Black),
            Look::Marked => (Color::White, Color::Blue),
        };
        system::with_stdout(|screen| {
            let _ = screen.set_color(letters, ground);
            if screen.set_cursor_position(0, row).is_ok() {
                let _ = screen.write_str(text);
            }
        });
    }

    fn key(&mut self) -> Option<Key> {
        for _ in 0..POLLS_A_SECOND {
            if let Some(key) = next_key() {
                return Some(match key {
                    text::Key::Special(ScanCode::UP) => Key::Up,
                    text::Key::Special(ScanCode::DOWN) => Key::Down,
                    text::Key::Special(ScanCode::HOME) => Key::First,
                    text::Key::Special(ScanCode::END) => Key::Last,
                    text::Key::Printable(ENTER) => Key::Enter,
                    _ => Key::Other,
                });
            }
            boot::stall(POLL);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use super::*;

    const F9: text::Key = text::Key::Special(ScanCode::FUNCTION_9);

    /// Looks for F8 where the firmware has these keys, each after so many waits. Says
    /// whether it was found, how often was waited, and how many keys are left.
    fn looked(keys: &[(u32, text::Key)]) -> (bool, u32, usize) {
        let (waits, taken) = (Cell::new(0), Cell::new(0));
        let next = || {
            let (_, key) = keys.get(taken.get()).filter(|(at, _)| *at <= waits.get())?;
            taken.set(taken.get() + 1);
            Some(*key)
        };
        let found = is_among(next, || waits.set(waits.get() + 1), LOOKS, |key| key == F8);
        (found, waits.get(), keys.len() - taken.get())
    }

    #[test]
    fn a_key_that_is_there_or_on_its_way_is_found() {
        // At once, with all that came with it.
        assert_eq!(looked(&[(0, F9), (0, F8), (0, text::Key::Printable(ENTER))]), (true, 0, 0));
        assert_eq!(looked(&[(0, F9), (2, F8), (4, F9)]), (true, 2, 1));
        assert_eq!(looked(&[(LOOKS, F8)]), (true, LOOKS, 0));
        // Later than that nobody waits for it.
        assert_eq!(looked(&[(0, F9), (LOOKS + 1, F8)]), (false, LOOKS, 1));
        assert_eq!(looked(&[]), (false, LOOKS, 0));
        // Somebody who holds the key down on a slow keyboard: once in 92 ms.
        assert!(POLL * LOOKS > Duration::from_millis(92 + 20));
    }

    #[test]
    fn a_keyboard_that_never_runs_out_of_keys_ends_nothing() {
        assert!(!is_among(|| Some(F9), || {}, LOOKS, |key| key == F8));
        assert!(is_among(|| Some(F8), || {}, LOOKS, |key| key == F8));
    }
}
