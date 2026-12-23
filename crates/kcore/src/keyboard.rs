//! Keyboard input: scan code set 1, the key numbers of USB keyboards, and
//! the US keyboard layout.
//!
//! The PS/2 driver feeds the bytes it receives into a [`Keyboard`], the USB
//! keyboard driver the keys its reports name; the [`Keyboard`] turns both
//! into [`KeyEvent`]s. Everything here is plain logic without hardware
//! access, so it is tested on the host.

/// A key, named after what it does on a US keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A key that types a character. Holds the character the key gives
    /// without Shift (letters in lower case); the character actually typed
    /// is in [`KeyEvent::character`].
    Character(char),
    Enter,
    Backspace,
    Tab,
    Escape,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    /// A function key, F1 to F12.
    Function(u8),
    Shift,
    Ctrl,
    Alt,
    CapsLock,
    NumLock,
    ScrollLock,
    PrintScreen,
    Pause,
    /// The keys between Ctrl and Alt and the menu key next to them.
    System,
}

/// The modifier keys held down while a key was pressed or released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// One key press or release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    /// `true` for a press (including automatic repeats), `false` for a release.
    pub pressed: bool,
    pub modifiers: Modifiers,
    /// The character the key types with the current Shift, Caps Lock and
    /// Num Lock state, if it types one.
    pub character: Option<char>,
}

impl KeyEvent {
    /// Whether this is a press of the given letter together with Ctrl.
    pub fn is_ctrl(&self, letter: char) -> bool {
        self.pressed && self.modifiers.ctrl && !self.modifiers.alt && self.key == Key::Character(letter)
    }
}

/// The system key means two things: with another key it is a combination, and
/// pressed alone it opens the Menu. Which of the two it was is known when it
/// is let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemKey {
    #[default]
    Up,
    /// It is held down, and nothing else was pressed meanwhile.
    Alone,
    /// It is held down, and something else was pressed meanwhile: another
    /// key, or a button of the mouse.
    Used,
}

impl SystemKey {
    /// The key was pressed or let go. Returns whether that makes it a key
    /// that was pressed alone. (While it is held it repeats, which is not
    /// another press.)
    pub fn changed(&mut self, pressed: bool) -> bool {
        let before = *self;
        *self = match (pressed, before) {
            (true, SystemKey::Up) => SystemKey::Alone,
            (true, held) => held,
            (false, _) => SystemKey::Up,
        };
        !pressed && before == SystemKey::Alone
    }

    /// Something else was pressed.
    pub fn used(&mut self) {
        if *self == SystemKey::Alone {
            *self = SystemKey::Used;
        }
    }

    /// Whether the key is held down.
    pub fn is_held(self) -> bool {
        self != SystemKey::Up
    }
}

/// What a scan code stands for before the lock keys are taken into account.
#[derive(Clone, Copy)]
enum Code {
    Key(Key),
    /// A key of the numeric keypad: what it does with Num Lock off, and the
    /// character it types with Num Lock on.
    Keypad(Key, char),
    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    None,
}

/// Characters of the main block for scan codes 0x02 to 0x35: without Shift
/// and with Shift. A zero byte marks a code that types nothing.
const PLAIN: &[u8; 52] = b"1234567890-=\0\0qwertyuiop[]\0\0asdfghjkl;'`\0\\zxcvbnm,./";
const SHIFTED: &[u8; 52] = b"!@#$%^&*()_+\0\0QWERTYUIOP{}\0\0ASDFGHJKL:\"~\0|ZXCVBNM<>?";
const FIRST_CHARACTER_CODE: u8 = 0x02;

/// The character a main-block key types with Shift held.
fn shifted(plain: char) -> char {
    match PLAIN.iter().position(|&c| c != 0 && c as char == plain) {
        Some(index) => SHIFTED[index] as char,
        None => plain,
    }
}

/// Meaning of a scan code that came without a prefix.
fn plain_code(code: u8) -> Code {
    use Code::Keypad;
    let key = match code {
        0x01 => Key::Escape,
        0x0E => Key::Backspace,
        0x0F => Key::Tab,
        0x1C => Key::Enter,
        0x1D => return Code::LeftCtrl,
        0x2A => return Code::LeftShift,
        0x36 => return Code::RightShift,
        0x38 => return Code::LeftAlt,
        0x39 => Key::Character(' '),
        0x3A => Key::CapsLock,
        0x3B..=0x44 => Key::Function(code - 0x3B + 1),
        0x45 => Key::NumLock,
        0x46 => Key::ScrollLock,
        0x37 => Key::Character('*'),
        0x4A => Key::Character('-'),
        0x4E => Key::Character('+'),
        0x47 => return Keypad(Key::Home, '7'),
        0x48 => return Keypad(Key::Up, '8'),
        0x49 => return Keypad(Key::PageUp, '9'),
        0x4B => return Keypad(Key::Left, '4'),
        // The middle key of the keypad does nothing with Num Lock off.
        0x4C => return Keypad(Key::System, '5'),
        0x4D => return Keypad(Key::Right, '6'),
        0x4F => return Keypad(Key::End, '1'),
        0x50 => return Keypad(Key::Down, '2'),
        0x51 => return Keypad(Key::PageDown, '3'),
        0x52 => return Keypad(Key::Insert, '0'),
        0x53 => return Keypad(Key::Delete, '.'),
        0x54 => Key::PrintScreen,
        // The extra key of 102-key keyboards, next to the left Shift.
        0x56 => Key::Character('\\'),
        0x57 => Key::Function(11),
        0x58 => Key::Function(12),
        FIRST_CHARACTER_CODE..=0x35 => match PLAIN[(code - FIRST_CHARACTER_CODE) as usize] {
            0 => return Code::None,
            character => Key::Character(character as char),
        },
        _ => return Code::None,
    };
    Code::Key(key)
}

/// Meaning of a scan code that followed the prefix 0xE0.
fn extended_code(code: u8) -> Code {
    let key = match code {
        0x1C => Key::Enter,
        0x1D => return Code::RightCtrl,
        0x35 => Key::Character('/'),
        0x37 => Key::PrintScreen,
        0x38 => return Code::RightAlt,
        0x47 => Key::Home,
        0x48 => Key::Up,
        0x49 => Key::PageUp,
        0x4B => Key::Left,
        0x4D => Key::Right,
        0x4F => Key::End,
        0x50 => Key::Down,
        0x51 => Key::PageDown,
        0x52 => Key::Insert,
        0x53 => Key::Delete,
        0x5B..=0x5D => Key::System,
        // 0x2A and 0x36 are "fake shifts" some keys send along; they and
        // everything unknown are ignored.
        _ => return Code::None,
    };
    Code::Key(key)
}

/// Meaning of a usage of the keyboard page of USB human interface devices:
/// the numbers a USB keyboard names its keys by.
fn usage_code(usage: u8) -> Code {
    use Code::Keypad;
    /// Characters of the usages 0x1E to 0x38, in the same form as [`PLAIN`].
    const CHARACTERS: &[u8; 27] = b"1234567890\0\0\0\0 -=[]\\\\;'`,./";
    let key = match usage {
        0x04..=0x1D => Key::Character((b'a' + (usage - 0x04)) as char),
        0x28 => Key::Enter,
        0x29 => Key::Escape,
        0x2A => Key::Backspace,
        0x2B => Key::Tab,
        // 0x32 is the key that takes the place of the backslash key on
        // keyboards of other countries.
        0x1E..=0x38 => Key::Character(CHARACTERS[(usage - 0x1E) as usize] as char),
        0x39 => Key::CapsLock,
        0x3A..=0x45 => Key::Function(usage - 0x3A + 1),
        0x46 => Key::PrintScreen,
        0x47 => Key::ScrollLock,
        0x48 => Key::Pause,
        0x49 => Key::Insert,
        0x4A => Key::Home,
        0x4B => Key::PageUp,
        0x4C => Key::Delete,
        0x4D => Key::End,
        0x4E => Key::PageDown,
        0x4F => Key::Right,
        0x50 => Key::Left,
        0x51 => Key::Down,
        0x52 => Key::Up,
        0x53 => Key::NumLock,
        0x54 => Key::Character('/'),
        0x55 => Key::Character('*'),
        0x56 => Key::Character('-'),
        0x57 => Key::Character('+'),
        0x58 => Key::Enter,
        0x59 => return Keypad(Key::End, '1'),
        0x5A => return Keypad(Key::Down, '2'),
        0x5B => return Keypad(Key::PageDown, '3'),
        0x5C => return Keypad(Key::Left, '4'),
        0x5D => return Keypad(Key::System, '5'),
        0x5E => return Keypad(Key::Right, '6'),
        0x5F => return Keypad(Key::Home, '7'),
        0x60 => return Keypad(Key::Up, '8'),
        0x61 => return Keypad(Key::PageUp, '9'),
        0x62 => return Keypad(Key::Insert, '0'),
        0x63 => return Keypad(Key::Delete, '.'),
        // The extra key of 102-key keyboards, next to the left Shift.
        0x64 => Key::Character('\\'),
        0x65 | 0xE3 | 0xE7 => Key::System,
        0xE0 => return Code::LeftCtrl,
        0xE1 => return Code::LeftShift,
        0xE2 => return Code::LeftAlt,
        0xE4 => return Code::RightCtrl,
        0xE5 => return Code::RightShift,
        0xE6 => return Code::RightAlt,
        // Usages 1 to 3 report errors; the rest are keys a PC keyboard
        // does not have.
        _ => return Code::None,
    };
    Code::Key(key)
}

/// Where the decoder is inside a multi-byte scan code.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prefix {
    None,
    /// 0xE0 was received.
    Extended,
    /// 0xE1 was received; the Pause key sends two more bytes after it.
    Pause(u8),
}

/// Keyboard LED bits, as the "set LEDs" command of a PS/2 keyboard takes them.
pub mod led {
    pub const SCROLL_LOCK: u8 = 1 << 0;
    pub const NUM_LOCK: u8 = 1 << 1;
    pub const CAPS_LOCK: u8 = 1 << 2;
}

/// The state of a keyboard: decodes scan codes and tracks the modifier and
/// lock keys.
pub struct Keyboard {
    prefix: Prefix,
    left_shift: bool,
    right_shift: bool,
    left_ctrl: bool,
    right_ctrl: bool,
    left_alt: bool,
    right_alt: bool,
    caps_lock: bool,
    num_lock: bool,
    scroll_lock: bool,
    /// Lock keys that are held down, so that their automatic repeat does not
    /// toggle the lock again: bits as in [`led`].
    locks_held: u8,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Keyboard {
    /// A keyboard with no key held, Num Lock on and the other locks off.
    pub const fn new() -> Self {
        Self {
            prefix: Prefix::None,
            left_shift: false,
            right_shift: false,
            left_ctrl: false,
            right_ctrl: false,
            left_alt: false,
            right_alt: false,
            caps_lock: false,
            num_lock: true,
            scroll_lock: false,
            locks_held: 0,
        }
    }

    /// The modifier keys that are held down right now.
    pub fn modifiers(&self) -> Modifiers {
        Modifiers {
            shift: self.left_shift || self.right_shift,
            ctrl: self.left_ctrl || self.right_ctrl,
            alt: self.left_alt || self.right_alt,
        }
    }

    /// The LEDs that should be lit, as a combination of the [`led`] bits.
    pub fn leds(&self) -> u8 {
        (if self.scroll_lock { led::SCROLL_LOCK } else { 0 })
            | (if self.num_lock { led::NUM_LOCK } else { 0 })
            | (if self.caps_lock { led::CAPS_LOCK } else { 0 })
    }

    /// Takes the next byte from the keyboard (scan code set 1) and returns
    /// the key event it completes, if any.
    pub fn feed(&mut self, byte: u8) -> Option<KeyEvent> {
        let prefix = core::mem::replace(&mut self.prefix, Prefix::None);
        match (prefix, byte) {
            (Prefix::None, 0xE0) => {
                self.prefix = Prefix::Extended;
                None
            }
            (Prefix::None, 0xE1) => {
                self.prefix = Prefix::Pause(2);
                None
            }
            // Pause sends E1 1D 45 when pressed and E1 9D C5 right after.
            (Prefix::Pause(2), _) => {
                self.prefix = Prefix::Pause(1);
                None
            }
            (Prefix::Pause(_), last) => Some(self.event(Key::Pause, last & 0x80 == 0, None)),
            // Not scan codes: buffer overrun, echo, command acknowledgement,
            // self-test failure and resend request. (The "self-test passed"
            // byte 0xAA is also the release of the left Shift key; it only
            // follows a reset, which the driver handles before it starts
            // feeding bytes into this decoder.)
            (Prefix::None, 0x00 | 0xEE | 0xFA | 0xFC | 0xFD | 0xFE | 0xFF) => None,
            (Prefix::None, code) => self.key(plain_code(code & 0x7F), code & 0x80 == 0),
            (Prefix::Extended, code) => self.key(extended_code(code & 0x7F), code & 0x80 == 0),
        }
    }

    /// Takes a key press or release as a USB keyboard reports it: by the
    /// usage of the key (keyboard page of the HID usage tables). The layout
    /// and the modifier and lock keys work as they do for scan codes.
    pub fn key_by_usage(&mut self, usage: u8, pressed: bool) -> Option<KeyEvent> {
        self.key(usage_code(usage), pressed)
    }

    fn event(&self, key: Key, pressed: bool, character: Option<char>) -> KeyEvent {
        KeyEvent {
            key,
            pressed,
            modifiers: self.modifiers(),
            character,
        }
    }

    fn key(&mut self, code: Code, pressed: bool) -> Option<KeyEvent> {
        let key = match code {
            Code::None => return None,
            Code::LeftShift => {
                self.left_shift = pressed;
                Key::Shift
            }
            Code::RightShift => {
                self.right_shift = pressed;
                Key::Shift
            }
            Code::LeftCtrl => {
                self.left_ctrl = pressed;
                Key::Ctrl
            }
            Code::RightCtrl => {
                self.right_ctrl = pressed;
                Key::Ctrl
            }
            Code::LeftAlt => {
                self.left_alt = pressed;
                Key::Alt
            }
            Code::RightAlt => {
                self.right_alt = pressed;
                Key::Alt
            }
            Code::Keypad(navigation, digit) => {
                // Shift turns the meaning around, as on a PC keyboard.
                if self.num_lock != self.modifiers().shift {
                    return Some(self.event(Key::Character(digit), pressed, Some(digit)));
                }
                if navigation == Key::System {
                    return None;
                }
                navigation
            }
            Code::Key(key) => key,
        };

        let lock = match key {
            Key::CapsLock => led::CAPS_LOCK,
            Key::NumLock => led::NUM_LOCK,
            Key::ScrollLock => led::SCROLL_LOCK,
            _ => 0,
        };
        if lock != 0 {
            if pressed && self.locks_held & lock == 0 {
                match key {
                    Key::CapsLock => self.caps_lock = !self.caps_lock,
                    Key::NumLock => self.num_lock = !self.num_lock,
                    _ => self.scroll_lock = !self.scroll_lock,
                }
            }
            self.locks_held = if pressed { self.locks_held | lock } else { self.locks_held & !lock };
        }

        let character = match key {
            Key::Character(plain) => {
                let shift = self.modifiers().shift;
                Some(if plain.is_ascii_lowercase() {
                    // Caps Lock affects letters only, and Shift undoes it.
                    if shift != self.caps_lock { plain.to_ascii_uppercase() } else { plain }
                } else if shift {
                    shifted(plain)
                } else {
                    plain
                })
            }
            _ => None,
        };
        Some(self.event(key, pressed, character))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(keyboard: &mut Keyboard, bytes: &[u8]) -> Vec<KeyEvent> {
        bytes.iter().filter_map(|&byte| keyboard.feed(byte)).collect()
    }

    fn typed(keyboard: &mut Keyboard, bytes: &[u8]) -> String {
        feed_all(keyboard, bytes)
            .into_iter()
            .filter(|event| event.pressed)
            .filter_map(|event| event.character)
            .collect()
    }

    #[test]
    fn the_system_key_counts_when_it_is_let_go() {
        let mut key = SystemKey::default();
        assert!(!key.is_held());
        assert!(!key.changed(true));
        assert!(key.is_held());
        // Held down, it repeats, and is still one press.
        assert!(!key.changed(true) && !key.changed(true));
        assert!(key.changed(false));
        assert!(!key.is_held());
        // Let go again without a press, as two of these keys do that were
        // held at the same time.
        assert!(!key.changed(false));
    }

    #[test]
    fn the_system_key_with_something_else_is_a_combination() {
        let mut key = SystemKey::default();
        // What was pressed before does not count.
        key.used();
        assert!(!key.changed(true));
        key.used();
        assert!(key.is_held());
        // It stays one, also for the next key and when it repeats.
        assert!(!key.changed(true));
        key.used();
        assert!(!key.changed(false));
        assert!(!key.is_held());
        // The next press is another one.
        assert!(!key.changed(true));
        assert!(key.changed(false));
    }

    #[test]
    fn letters_digits_and_punctuation() {
        let mut keyboard = Keyboard::new();
        // h e l l o , space w o r l d . with releases in between
        let codes = [0x23, 0xA3, 0x12, 0x92, 0x26, 0xA6, 0x26, 0xA6, 0x18, 0x98, 0x33, 0x39, 0x11, 0x18, 0x13, 0x26, 0x20, 0x34];
        assert_eq!(typed(&mut keyboard, &codes), "hello, world.");
        assert_eq!(typed(&mut keyboard, &[0x02, 0x0B, 0x0C, 0x0D, 0x1A, 0x1B, 0x2B, 0x27, 0x28, 0x29, 0x35]), "10-=[]\\;'`/");
    }

    #[test]
    fn shift_selects_the_upper_characters() {
        let mut keyboard = Keyboard::new();
        // Left shift down, "a1/", shift up, "a".
        assert_eq!(typed(&mut keyboard, &[0x2A, 0x1E, 0x02, 0x35, 0xAA, 0x1E]), "A!?a");
        // Right shift works the same way.
        assert_eq!(typed(&mut keyboard, &[0x36, 0x27, 0x28, 0x29, 0x2B, 0xB6]), ":\"~|");
        assert_eq!(keyboard.modifiers(), Modifiers::default());
    }

    #[test]
    fn every_shifted_character_differs_from_the_plain_one() {
        for (plain, shifted) in PLAIN.iter().zip(SHIFTED.iter()) {
            assert_eq!(*plain == 0, *shifted == 0);
            if *plain != 0 {
                assert_ne!(plain, shifted);
                assert_eq!(super::shifted(*plain as char), *shifted as char);
            }
        }
    }

    #[test]
    fn caps_lock_affects_letters_only() {
        let mut keyboard = Keyboard::new();
        assert_eq!(typed(&mut keyboard, &[0x3A, 0xBA, 0x1E, 0x02]), "A1");
        assert_eq!(keyboard.leds() & led::CAPS_LOCK, led::CAPS_LOCK);
        // Shift undoes Caps Lock for letters and still shifts digits.
        assert_eq!(typed(&mut keyboard, &[0x2A, 0x1E, 0x02, 0xAA]), "a!");
        // Holding the key repeats the scan code but toggles only once.
        assert_eq!(typed(&mut keyboard, &[0x3A, 0x3A, 0x3A, 0xBA, 0x1E]), "a");
        assert_eq!(keyboard.leds() & led::CAPS_LOCK, 0);
    }

    #[test]
    fn modifiers_are_reported_with_the_key() {
        let mut keyboard = Keyboard::new();
        let events = feed_all(&mut keyboard, &[0x1D, 0x2E, 0xAE, 0x9D, 0x2E]);
        assert_eq!(events[0].key, Key::Ctrl);
        assert!(events[1].is_ctrl('c'));
        assert!(!events[2].is_ctrl('c'), "a release is not a Ctrl+C");
        assert!(!events[4].is_ctrl('c'), "Ctrl was released");
        assert_eq!(events[4].character, Some('c'));

        // The right-hand Ctrl and Alt keys come with the 0xE0 prefix.
        let events = feed_all(&mut keyboard, &[0xE0, 0x1D, 0xE0, 0x38, 0x1E]);
        assert_eq!(events[2].modifiers, Modifiers { shift: false, ctrl: true, alt: true });
        assert!(!events[2].is_ctrl('a'), "Ctrl+Alt is not Ctrl");
        feed_all(&mut keyboard, &[0xE0, 0x9D, 0xE0, 0xB8]);
        assert_eq!(keyboard.modifiers(), Modifiers::default());
    }

    #[test]
    fn navigation_keys() {
        let mut keyboard = Keyboard::new();
        let keys: Vec<Key> = feed_all(
            &mut keyboard,
            &[0xE0, 0x48, 0xE0, 0x50, 0xE0, 0x4B, 0xE0, 0x4D, 0xE0, 0x47, 0xE0, 0x4F, 0xE0, 0x49, 0xE0, 0x51, 0xE0, 0x52, 0xE0, 0x53],
        )
        .into_iter()
        .map(|event| event.key)
        .collect();
        assert_eq!(
            keys,
            [Key::Up, Key::Down, Key::Left, Key::Right, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Insert, Key::Delete]
        );
        let keys: Vec<Key> = feed_all(&mut keyboard, &[0x01, 0x0E, 0x0F, 0x1C, 0xE0, 0x1C, 0x3B, 0x44, 0x57, 0x58])
            .into_iter()
            .map(|event| event.key)
            .collect();
        assert_eq!(
            keys,
            [
                Key::Escape,
                Key::Backspace,
                Key::Tab,
                Key::Enter,
                Key::Enter,
                Key::Function(1),
                Key::Function(10),
                Key::Function(11),
                Key::Function(12)
            ]
        );
    }

    #[test]
    fn fake_shifts_and_unknown_codes_are_ignored() {
        let mut keyboard = Keyboard::new();
        // Print Screen is sent as E0 2A E0 37; the first half is a fake shift.
        let events = feed_all(&mut keyboard, &[0xE0, 0x2A, 0xE0, 0x37, 0xE0, 0xB7, 0xE0, 0xAA]);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].key, Key::PrintScreen);
        assert!(!events[0].modifiers.shift, "a fake shift is not Shift");
        assert!(feed_all(&mut keyboard, &[0x00, 0xFA, 0xFE, 0xEE, 0xFF, 0x7F, 0x59, 0xE0, 0x7E]).is_empty());
        // The decoder is back in its normal state afterwards.
        assert_eq!(typed(&mut keyboard, &[0x1E]), "a");
    }

    #[test]
    fn pause_is_one_event_per_sequence() {
        let mut keyboard = Keyboard::new();
        let events = feed_all(&mut keyboard, &[0xE1, 0x1D, 0x45, 0xE1, 0x9D, 0xC5, 0x1E]);
        assert_eq!(events.len(), 3);
        assert_eq!((events[0].key, events[0].pressed), (Key::Pause, true));
        assert_eq!((events[1].key, events[1].pressed), (Key::Pause, false));
        assert_eq!(events[2].character, Some('a'));
        // The Ctrl code inside the sequence must not leave Ctrl held.
        assert!(!events[2].modifiers.ctrl);
    }

    #[test]
    fn keypad_follows_num_lock() {
        let mut keyboard = Keyboard::new();
        assert_eq!(keyboard.leds(), led::NUM_LOCK);
        assert_eq!(typed(&mut keyboard, &[0x47, 0x48, 0x49, 0x4C, 0x52, 0x53, 0x37, 0x4A, 0x4E, 0xE0, 0x35]), "78950.*-+/");

        // Num Lock off: the same keys move the cursor.
        feed_all(&mut keyboard, &[0x45, 0xC5]);
        assert_eq!(keyboard.leds(), 0);
        let keys: Vec<Key> = feed_all(&mut keyboard, &[0x47, 0x4F, 0x48, 0x50, 0x4B, 0x4D, 0x53, 0x4C])
            .into_iter()
            .map(|event| event.key)
            .collect();
        assert_eq!(keys, [Key::Home, Key::End, Key::Up, Key::Down, Key::Left, Key::Right, Key::Delete]);
        // The operator keys type their characters either way.
        assert_eq!(typed(&mut keyboard, &[0x37, 0x4A, 0x4E]), "*-+");
        // Shift gives digits back while Num Lock is off.
        assert_eq!(typed(&mut keyboard, &[0x2A, 0x47, 0xAA]), "7");
    }

    /// Presses and releases each usage in turn.
    fn typed_by_usage(keyboard: &mut Keyboard, usages: &[u8]) -> String {
        let mut text = String::new();
        for &usage in usages {
            text.extend(keyboard.key_by_usage(usage, true).and_then(|event| event.character));
            keyboard.key_by_usage(usage, false);
        }
        text
    }

    #[test]
    fn usages_type_the_same_characters_as_scan_codes() {
        // Every character key of the main block, by usage and by scan code,
        // without and with Shift.
        let pairs: [(u8, u8); 48] = [
            (0x04, 0x1E), (0x05, 0x30), (0x06, 0x2E), (0x07, 0x20), (0x08, 0x12), (0x09, 0x21),
            (0x0A, 0x22), (0x0B, 0x23), (0x0C, 0x17), (0x0D, 0x24), (0x0E, 0x25), (0x0F, 0x26),
            (0x10, 0x32), (0x11, 0x31), (0x12, 0x18), (0x13, 0x19), (0x14, 0x10), (0x15, 0x13),
            (0x16, 0x1F), (0x17, 0x14), (0x18, 0x16), (0x19, 0x2F), (0x1A, 0x11), (0x1B, 0x2D),
            (0x1C, 0x15), (0x1D, 0x2C), (0x1E, 0x02), (0x1F, 0x03), (0x20, 0x04), (0x21, 0x05),
            (0x22, 0x06), (0x23, 0x07), (0x24, 0x08), (0x25, 0x09), (0x26, 0x0A), (0x27, 0x0B),
            (0x2C, 0x39), (0x2D, 0x0C), (0x2E, 0x0D), (0x2F, 0x1A), (0x30, 0x1B), (0x31, 0x2B),
            (0x33, 0x27), (0x34, 0x28), (0x35, 0x29), (0x36, 0x33), (0x37, 0x34), (0x38, 0x35),
        ];
        for shift in [false, true] {
            let mut by_usage = Keyboard::new();
            let mut by_code = Keyboard::new();
            if shift {
                by_usage.key_by_usage(0xE1, true);
                by_code.feed(0x2A);
            }
            for (usage, code) in pairs {
                let from_usage = by_usage.key_by_usage(usage, true).unwrap();
                let from_code = by_code.feed(code).unwrap();
                assert_eq!(from_usage, from_code, "usage {usage:#04x}, scan code {code:#04x}");
                assert!(from_usage.character.is_some());
                assert_eq!(by_usage.key_by_usage(usage, false), by_code.feed(code | 0x80));
            }
        }
    }

    #[test]
    fn usages_of_keys_without_characters() {
        let mut keyboard = Keyboard::new();
        let usages = [
            0x28, 0x29, 0x2A, 0x2B, 0x3A, 0x45, 0x46, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, 0x50, 0x51, 0x52, 0x58, 0x65, 0xE3,
        ];
        let keys: Vec<Key> = usages.iter().map(|&usage| keyboard.key_by_usage(usage, true).unwrap().key).collect();
        assert_eq!(
            keys,
            [
                Key::Enter,
                Key::Escape,
                Key::Backspace,
                Key::Tab,
                Key::Function(1),
                Key::Function(12),
                Key::PrintScreen,
                Key::Pause,
                Key::Insert,
                Key::Home,
                Key::PageUp,
                Key::Delete,
                Key::End,
                Key::PageDown,
                Key::Right,
                Key::Left,
                Key::Down,
                Key::Up,
                Key::Enter,
                Key::System,
                Key::System
            ]
        );
        // Error codes and keys a PC keyboard does not have give nothing.
        for usage in [0x00, 0x01, 0x02, 0x03, 0x66, 0x90, 0xDF, 0xE8, 0xFF] {
            assert_eq!(keyboard.key_by_usage(usage, true), None, "usage {usage:#04x}");
        }
    }

    #[test]
    fn usages_follow_modifiers_and_locks() {
        let mut keyboard = Keyboard::new();
        // Left and right Shift, the non-US keys and the 102nd key.
        assert_eq!(typed_by_usage(&mut keyboard, &[0x32, 0x64]), "\\\\");
        keyboard.key_by_usage(0xE5, true);
        assert_eq!(typed_by_usage(&mut keyboard, &[0x04, 0x1E, 0x38, 0x32]), "A!?|");
        keyboard.key_by_usage(0xE5, false);
        assert_eq!(keyboard.modifiers(), Modifiers::default());

        // Ctrl and Alt on both sides.
        keyboard.key_by_usage(0xE0, true);
        assert!(keyboard.key_by_usage(0x06, true).unwrap().is_ctrl('c'));
        keyboard.key_by_usage(0xE6, true);
        assert_eq!(keyboard.modifiers(), Modifiers { shift: false, ctrl: true, alt: true });
        keyboard.key_by_usage(0xE0, false);
        keyboard.key_by_usage(0xE6, false);
        keyboard.key_by_usage(0xE4, true);
        keyboard.key_by_usage(0xE2, true);
        assert_eq!(keyboard.modifiers(), Modifiers { shift: false, ctrl: true, alt: true });
        keyboard.key_by_usage(0xE4, false);
        keyboard.key_by_usage(0xE2, false);
        assert_eq!(keyboard.modifiers(), Modifiers::default());

        // Caps Lock, with a repeated press that must not toggle it back.
        keyboard.key_by_usage(0x39, true);
        keyboard.key_by_usage(0x39, true);
        keyboard.key_by_usage(0x39, false);
        assert_eq!(keyboard.leds(), led::NUM_LOCK | led::CAPS_LOCK);
        assert_eq!(typed_by_usage(&mut keyboard, &[0x04, 0x1E]), "A1");
        keyboard.key_by_usage(0x47, true);
        keyboard.key_by_usage(0x47, false);
        assert_eq!(keyboard.leds(), led::NUM_LOCK | led::CAPS_LOCK | led::SCROLL_LOCK);

        // The keypad types digits with Num Lock on and moves the cursor
        // with it off.
        let keypad = [0x5F, 0x60, 0x61, 0x5C, 0x5D, 0x5E, 0x59, 0x5A, 0x5B, 0x62, 0x63, 0x54, 0x55, 0x56, 0x57];
        assert_eq!(typed_by_usage(&mut keyboard, &keypad), "7894561230./*-+");
        keyboard.key_by_usage(0x53, true);
        keyboard.key_by_usage(0x53, false);
        let keys: Vec<Key> = keypad[..11].iter().filter_map(|&usage| keyboard.key_by_usage(usage, true)).map(|event| event.key).collect();
        assert_eq!(
            keys,
            [Key::Home, Key::Up, Key::PageUp, Key::Left, Key::Right, Key::End, Key::Down, Key::PageDown, Key::Insert, Key::Delete]
        );
    }
}
