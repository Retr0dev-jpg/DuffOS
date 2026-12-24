//! The text console of the firmware.
//!
//! A computer has one while the firmware runs it: the screen and the keyboard, and on
//! some a serial port as well, which then shows the same.

use core::fmt::{self, Write};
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

/// Whether the firmware has a keyboard, and a screen. The functions of what it has not
/// must not be used.
fn devices() -> (bool, bool) {
    table::system_table_raw().map_or((false, false), |table| {
        // SAFETY: the firmware keeps its table where it says, and the services for
        // starting run: who calls this has not left them.
        let table = unsafe { table.as_ref() };
        let runs = !table.boot_services.is_null();
        (runs && !table.stdin.is_null(), runs && !table.stdout.is_null())
    })
}

/// Whether the firmware has a console that shows something and has keys. Its functions
/// must not be used otherwise.
fn is_there() -> bool {
    devices() == (true, true)
}

/// Hands a text to the console in pieces that it takes at once. It has no letters above
/// 65535, and what is no letter at all, in the name of another system for one, would
/// move what is on the screen.
fn in_pieces(text: &str, mut write: impl FnMut(&str)) {
    /// The library sends more letters than 128 one after the other, and does not go on
    /// if the console has said something about the first ones.
    const PIECE_BYTES: usize = 96;
    let mut piece = [0; PIECE_BYTES];
    let mut used = 0;
    // Whole letters are all that was put there.
    let mut send = |piece: &[u8]| write(str::from_utf8(piece).unwrap_or_default());
    for ch in text.chars() {
        let ch = match ch {
            '\u{10000}'.. => '?',
            ch if ch.is_control() => ' ',
            ch => ch,
        };
        if used + ch.len_utf8() > PIECE_BYTES {
            send(&piece[..used]);
            used = 0;
        }
        used += ch.encode_utf8(&mut piece[used..]).len();
    }
    send(&piece[..used]);
}

/// Writes a line of a log below what is there already.
///
/// What the console cannot show is left out, and all of it if there is none: unlike
/// `println!` of the library this never fails. A computer has to start without a screen
/// as well, and with one that does not know a letter.
pub fn say(line: fmt::Arguments<'_>) {
    struct Screen<'a>(&'a mut text::Output);

    impl Write for Screen<'_> {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            in_pieces(text, |piece| {
                let _ = self.0.write_str(piece);
            });
            Ok(())
        }
    }

    let (_, has_screen) = devices();
    if has_screen {
        system::with_stdout(|screen| {
            let _ = Screen(screen).write_fmt(line);
            let _ = screen.write_str("\n");
        });
    }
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
                in_pieces(text, |piece| {
                    let _ = screen.write_str(piece);
                });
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
    fn a_text_is_written_in_pieces_with_the_letters_the_console_has() {
        let pieces = |text: &str| {
            let mut pieces = Vec::new();
            in_pieces(text, |piece| pieces.push(String::from(piece)));
            pieces
        };
        assert_eq!(pieces("Modalit\u{e0} provvisoria"), ["Modalit\u{e0} provvisoria"]);
        // The name of another system can be anything.
        assert_eq!(pieces("a\r\n\u{1b}[2J \u{1F427} \u{4e2d}"), ["a   [2J ? \u{4e2d}"]);
        let long = "\u{20ac}x".repeat(100);
        assert_eq!(pieces(&long).concat(), long);
        assert!(pieces(&long).iter().all(|piece| piece.chars().count() < 100));
        assert_eq!(pieces(""), [""]);
    }

    #[test]
    fn a_keyboard_that_never_runs_out_of_keys_ends_nothing() {
        assert!(!is_among(|| Some(F9), || {}, LOOKS, |key| key == F8));
        assert!(is_among(|| Some(F8), || {}, LOOKS, |key| key == F8));
    }
}
