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

/// Whether F8 was pressed since the computer was switched on. This waits for nothing, and
/// all other keys that were pressed are forgotten.
pub fn is_asked_for() -> bool {
    /// More keys than the firmware keeps. One that never runs out of them does not work.
    const MOST_KEYS: usize = 256;
    if !is_there() {
        return false;
    }
    // All keys are taken and not only those up to the first F8: what is left would
    // choose something in the list.
    let pressed = core::iter::from_fn(next_key).take(MOST_KEYS);
    pressed.filter(|key| *key == text::Key::Special(ScanCode::FUNCTION_8)).count() > 0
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
