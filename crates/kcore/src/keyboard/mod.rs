//! Keyboard input: from the keys of a keyboard to what they type.
//!
//! The PS/2 driver feeds the bytes it receives into a [`Keyboard`], the USB
//! keyboard driver the keys its reports name; the [`Keyboard`] turns both
//! into [`KeyEvent`]s. A key has one name behind that border, its *usage*, the
//! number that USB keyboards have for it: [`scan`] turns the bytes of a PS/2
//! keyboard into usages. What a key types is the business of its [`layout`].
//!
//! Everything here is plain logic without hardware access, so it is tested on
//! the host.

pub mod layout;
mod layouts;
mod scan;

use self::layout::{ALT_GR, Layout, SHIFT, SPACE, compose};

/// A key, named after what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A key that types a character. Holds the character the key gives
    /// without Shift (letters in lower case) in the layout in use, so that
    /// Ctrl+Z is the key that says Z; the character actually typed is in
    /// [`KeyEvent::character`].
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

/// The modifier keys held down while a key was pressed or released. AltGr is
/// none of them: what it does is in the character already.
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
    /// Whether somebody writes with it, or goes through what is written: not a key that is held
    /// for another one or for the mouse, and none that is there for a command.
    pub fn is_typing(&self) -> bool {
        let is_for_text = match self.key {
            Key::Character(_) | Key::Enter | Key::Backspace | Key::Tab | Key::Insert | Key::Delete => true,
            Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Up | Key::Down | Key::Left | Key::Right => true,
            Key::Escape | Key::Function(_) | Key::PrintScreen | Key::Pause | Key::System => false,
            Key::Shift | Key::Ctrl | Key::Alt | Key::CapsLock | Key::NumLock | Key::ScrollLock => false,
        };
        self.pressed && is_for_text && !self.modifiers.ctrl && !self.modifiers.alt
    }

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

/// What a key is, whatever the layout.
#[derive(Clone, Copy)]
enum Meaning {
    Key(Key),
    /// A key of the number pad: what it does with Num Lock off (the one in the
    /// middle does nothing), and the character it types with Num Lock on.
    Keypad(Option<Key>, char),
    /// A key that types what the layout says, if it says anything.
    Text,
}

/// What the key with this usage is: a number of the keyboard page of USB human
/// interface devices.
fn meaning(usage: u8) -> Meaning {
    use Meaning::Keypad;
    let key = match usage {
        0x28 | 0x58 => Key::Enter,
        0x29 => Key::Escape,
        0x2A => Key::Backspace,
        0x2B => Key::Tab,
        0x39 => Key::CapsLock,
        0x3A..=0x45 => Key::Function(usage - 0x3A + 1),
        0x46 => Key::PrintScreen,
        0x47 => Key::ScrollLock,
        scan::PAUSE => Key::Pause,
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
        // The number pads of some makers have this one beside the others.
        0x67 => Key::Character('='),
        0x59 => return Keypad(Some(Key::End), '1'),
        0x5A => return Keypad(Some(Key::Down), '2'),
        0x5B => return Keypad(Some(Key::PageDown), '3'),
        0x5C => return Keypad(Some(Key::Left), '4'),
        0x5D => return Keypad(None, '5'),
        0x5E => return Keypad(Some(Key::Right), '6'),
        0x5F => return Keypad(Some(Key::Home), '7'),
        0x60 => return Keypad(Some(Key::Up), '8'),
        0x61 => return Keypad(Some(Key::PageUp), '9'),
        0x62 => return Keypad(Some(Key::Insert), '0'),
        DECIMAL => return Keypad(Some(Key::Delete), '.'),
        0xE0 | 0xE4 => Key::Ctrl,
        0xE1 | 0xE5 => Key::Shift,
        0xE2 | RIGHT_ALT => Key::Alt,
        0x65 | 0xE3 | 0xE7 => Key::System,
        // Usages 1 to 3 report errors; what is none of these is a key that a PC
        // keyboard does not have, and the layouts do not know it either.
        _ => return Meaning::Text,
    };
    Meaning::Key(key)
}

/// The key beside the zero of the number pad, whose character is another one in
/// other countries.
const DECIMAL: u8 = 0x63;
/// The number pad of Brazil and that of some makers has a second one, with the sign that the
/// first does not have.
const OTHER_DECIMAL: u8 = 0x85;
/// The first of the eight modifier keys. They stand in the order Ctrl, Shift,
/// Alt and system key, those on the left first.
const FIRST_MODIFIER: u8 = 0xE0;
const RIGHT_ALT: u8 = 0xE6;

/// Whether the key with this usage types nothing and is there for the whole computer: the
/// volume, and what stops and changes the music. What each of them asks for is known by
/// `duffos-hid`, together with such keys on devices of other kinds.
fn is_special(usage: u8) -> bool {
    matches!(usage, 0x7F..=0x81 | 0xE8..=0xEB)
}

/// A keyboard that says a key again and again while it is held does so within this time: the
/// longest it waits before the first is a second.
const REPEATS_WITHIN_MS: u64 = 1_200;

/// The bits of the modifier keys that are held, in the order of their usages.
const CTRL_KEYS: u8 = 1 << 0 | 1 << 4;
const SHIFT_KEYS: u8 = 1 << 1 | 1 << 5;
const LEFT_ALT_KEY: u8 = 1 << 2;
const RIGHT_ALT_KEY: u8 = 1 << 6;

/// What becomes of one key: no event, one, or two if an accent was waiting for a
/// letter and got something it cannot go onto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Events([Option<KeyEvent>; 2]);

impl Events {
    const NONE: Self = Self([None, None]);

    fn one(event: KeyEvent) -> Self {
        Self([Some(event), None])
    }
}

impl Iterator for Events {
    type Item = KeyEvent;

    fn next(&mut self) -> Option<KeyEvent> {
        let [first, second] = &mut self.0;
        first.take().or_else(|| second.take())
    }
}

/// Whether a key is pressed for what it does together with Ctrl or Alt, and not to
/// type something.
fn is_command(event: &KeyEvent) -> bool {
    event.modifiers.ctrl || event.modifiers.alt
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

/// The state of a keyboard: decodes scan codes, tracks the modifier and lock
/// keys, and puts accents onto letters.
pub struct Keyboard {
    /// The layout of this keyboard alone; `None` for the one that is in use.
    layout: Option<&'static Layout>,
    prefix: Prefix,
    /// The modifier keys that are held down: a bit for each, in the order of
    /// their usages.
    held: u8,
    caps_lock: bool,
    num_lock: bool,
    scroll_lock: bool,
    /// Lock keys that are held down, so that their automatic repeat does not
    /// toggle the lock again: bits as in [`led`].
    locks_held: u8,
    /// An accent that waits for its letter.
    accent: Option<char>,
    /// The key of the last accent while it is held down, so that its automatic
    /// repeat is not another accent.
    accent_key: u8,
    /// The special key that is held down, what was not taken yet of the last one that went
    /// down ([`Keyboard::take_special`]), and when that was done last.
    special_key: u8,
    special: Option<Special>,
    special_at: u64,
}

/// A key that types nothing and is there for the whole computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Special {
    pub usage: u8,
    /// It is still held down, and this is its automatic repeat.
    pub again: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Keyboard {
    /// A keyboard with no key held, Num Lock on and the other locks off. It has
    /// the layout that is in use, also when that becomes another one.
    pub const fn new() -> Self {
        Self {
            layout: None,
            prefix: Prefix::None,
            held: 0,
            caps_lock: false,
            num_lock: true,
            scroll_lock: false,
            locks_held: 0,
            accent: None,
            accent_key: scan::NO_KEY,
            special_key: scan::NO_KEY,
            special: None,
            special_at: 0,
        }
    }

    /// The same with a layout of its own, whichever is in use.
    pub const fn with_layout(layout: &'static Layout) -> Self {
        let mut keyboard = Self::new();
        keyboard.layout = Some(layout);
        keyboard
    }

    fn layout(&self) -> &'static Layout {
        self.layout.unwrap_or_else(layout::in_use)
    }

    /// Whether the right Alt key is held and chooses the third character of a
    /// key.
    fn alt_gr(&self) -> bool {
        self.held & RIGHT_ALT_KEY != 0 && self.layout().has_alt_gr()
    }

    /// The modifier keys that are held down right now. AltGr is none of them: it
    /// chooses a character, and a program that leaves alone what is typed with Alt
    /// would leave alone the `@` of an Italian keyboard.
    pub fn modifiers(&self) -> Modifiers {
        let alt_keys = if self.alt_gr() { LEFT_ALT_KEY } else { LEFT_ALT_KEY | RIGHT_ALT_KEY };
        Modifiers {
            shift: self.held & SHIFT_KEYS != 0,
            ctrl: self.held & CTRL_KEYS != 0,
            alt: self.held & alt_keys != 0,
        }
    }

    /// The LEDs that should be lit, as a combination of the [`led`] bits.
    pub fn leds(&self) -> u8 {
        (if self.scroll_lock { led::SCROLL_LOCK } else { 0 })
            | (if self.num_lock { led::NUM_LOCK } else { 0 })
            | (if self.caps_lock { led::CAPS_LOCK } else { 0 })
    }

    /// Takes the next byte from the keyboard (scan code set 1) and returns
    /// what comes of the key it completes, if any.
    pub fn feed(&mut self, byte: u8) -> Events {
        let prefix = core::mem::replace(&mut self.prefix, Prefix::None);
        let (code, pressed) = (byte & 0x7F, byte & 0x80 == 0);
        match (prefix, byte) {
            (Prefix::None, 0xE0) => {
                self.prefix = Prefix::Extended;
                Events::NONE
            }
            (Prefix::None, 0xE1) => {
                self.prefix = Prefix::Pause(2);
                Events::NONE
            }
            // Pause sends E1 1D 45 when pressed and E1 9D C5 right after.
            (Prefix::Pause(2), _) => {
                self.prefix = Prefix::Pause(1);
                Events::NONE
            }
            (Prefix::Pause(_), _) => self.key_by_usage(scan::PAUSE, pressed),
            // Not scan codes: buffer overrun, echo, command acknowledgement,
            // self-test failure and resend request. (The "self-test passed"
            // byte 0xAA is also the release of the left Shift key; it only
            // follows a reset, which the driver handles before it starts
            // feeding bytes into this decoder.)
            (Prefix::None, 0x00 | 0xEE | 0xFA | 0xFC | 0xFD | 0xFE | 0xFF) => Events::NONE,
            (Prefix::None, _) => self.key_by_usage(scan::plain(code), pressed),
            (Prefix::Extended, _) => self.key_by_usage(scan::extended(code), pressed),
        }
    }

    fn event(&self, key: Key, pressed: bool, character: Option<char>) -> KeyEvent {
        KeyEvent {
            key,
            pressed,
            modifiers: self.modifiers(),
            character,
        }
    }

    /// Takes a key press or release by the usage of the key (keyboard page of the
    /// HID usage tables), as a USB keyboard reports it, and returns what comes of
    /// it.
    pub fn key_by_usage(&mut self, usage: u8, pressed: bool) -> Events {
        if usage >= FIRST_MODIFIER
            && let Some(key) = 1u8.checked_shl((usage - FIRST_MODIFIER).into())
        {
            self.held = if pressed { self.held | key } else { self.held & !key };
        }
        if usage == self.accent_key && usage != scan::NO_KEY {
            if pressed {
                return Events::NONE;
            }
            self.accent_key = scan::NO_KEY;
        }
        if is_special(usage) {
            if pressed {
                let before = core::mem::replace(&mut self.special_key, usage);
                self.special = Some(Special { usage, again: before == usage });
            } else if self.special_key == usage {
                self.special_key = scan::NO_KEY;
            }
            return Events::NONE;
        }
        match meaning(usage) {
            Meaning::Key(key @ Key::Character(character)) => self.text(key, pressed, character),
            Meaning::Key(key) => self.other_key(key, pressed),
            Meaning::Keypad(navigation, digit) => {
                // Shift turns the meaning around, as on a PC keyboard.
                if self.num_lock != self.modifiers().shift {
                    let character = if usage == DECIMAL { self.layout().decimal } else { digit };
                    return self.text(Key::Character(character), pressed, character);
                }
                navigation.map_or(Events::NONE, |key| self.other_key(key, pressed))
            }
            Meaning::Text if usage == SPACE => self.text(Key::Character(' '), pressed, ' '),
            Meaning::Text if usage == OTHER_DECIMAL => {
                let character = if self.layout().decimal == ',' { '.' } else { ',' };
                self.text(Key::Character(character), pressed, character)
            }
            Meaning::Text => self.layout_key(usage, pressed),
        }
    }

    /// The special key that the last byte or the last report was about, if it went down. It
    /// is said once. Such a key makes no event: it is for no window.
    ///
    /// `now_ms` is the time, in milliseconds. Many laptops never say that such a key was let
    /// go. If one goes down that seems to be down, and it was not said for a while, it was
    /// pressed another time: else the silence that a key has made could not be ended with it.
    pub fn take_special(&mut self, now_ms: u64) -> Option<Special> {
        let Special { usage, again } = self.special.take()?;
        let before = core::mem::replace(&mut self.special_at, now_ms);
        Some(Special { usage, again: again && now_ms.saturating_sub(before) <= REPEATS_WITHIN_MS })
    }

    /// A key whose characters are those of the layout.
    fn layout_key(&mut self, usage: u8, pressed: bool) -> Events {
        let layout = self.layout();
        let Some(plain) = layout.character(usage, 0) else {
            return Events::NONE;
        };
        let key = Key::Character(plain);
        let modifiers = self.modifiers();
        let level = (if modifiers.shift { SHIFT } else { 0 }) | (if self.alt_gr() { ALT_GR } else { 0 });
        let character = if self.caps_lock { layout.with_caps_lock(usage, level) } else { layout.character(usage, level) };
        let Some(character) = character else {
            return Events::one(self.event(key, pressed, None));
        };
        if !layout.is_dead(level, character) || modifiers.ctrl || modifiers.alt {
            return self.text(key, pressed, character);
        }
        if pressed {
            self.accent_key = usage;
            if self.accent.is_none() {
                // Nothing is typed until the next key says what becomes of it.
                self.accent = Some(character);
                return Events::one(self.event(key, pressed, None));
            }
        }
        self.text(key, pressed, character)
    }

    /// A key that types a character: with the accent that waits for one, if they
    /// go together. A blank gives the accent alone; anything else comes after the
    /// accent, so that nothing is lost that was typed.
    fn text(&mut self, key: Key, pressed: bool, character: char) -> Events {
        let event = self.event(key, pressed, Some(character));
        if !pressed {
            return Events::one(event);
        }
        let Some(accent) = self.accent.take() else {
            return Events::one(event);
        };
        // With Ctrl or Alt it is a command, and the accent is off the table.
        if is_command(&event) {
            return Events::one(event);
        }
        let composed = if character == ' ' { Some(accent) } else { compose(accent, character) };
        match composed {
            Some(composed) => Events::one(KeyEvent { character: Some(composed), ..event }),
            None => self.after_accent(accent, event),
        }
    }

    /// The accent as a character of its own, and then the key that it cannot go
    /// onto.
    fn after_accent(&self, accent: char, event: KeyEvent) -> Events {
        Events([Some(self.event(Key::Character(accent), true, Some(accent))), Some(event)])
    }

    /// A key that types no character.
    fn other_key(&mut self, key: Key, pressed: bool) -> Events {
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
        let event = self.event(key, pressed, None);
        // The keys that only change what others mean leave an accent waiting: the
        // letter may be a large one.
        if !pressed || lock != 0 || matches!(key, Key::Shift | Key::Ctrl | Key::Alt) {
            return Events::one(event);
        }
        match self.accent.take() {
            // The end of a line, a tab, and the key that takes back what was typed
            // last: what was typed last is the accent.
            Some(accent) if matches!(key, Key::Enter | Key::Tab | Key::Backspace) && !is_command(&event) => {
                self.after_accent(accent, event)
            }
            // Any other key calls the accent off, and so does a command: Alt+Tab.
            _ => Events::one(event),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(keyboard: &mut Keyboard, bytes: &[u8]) -> Vec<KeyEvent> {
        bytes.iter().flat_map(|&byte| keyboard.feed(byte)).collect()
    }

    /// The event of a key that makes one.
    fn one(events: Events) -> KeyEvent {
        let events: Vec<KeyEvent> = events.collect();
        assert_eq!(events.len(), 1, "{events:?}");
        events[0]
    }

    fn typed(keyboard: &mut Keyboard, bytes: &[u8]) -> String {
        feed_all(keyboard, bytes)
            .into_iter()
            .filter(|event| event.pressed)
            .filter_map(|event| event.character)
            .collect()
    }

    #[test]
    fn keys_for_the_whole_computer_type_nothing_and_are_told_apart() {
        let mut keyboard = Keyboard::new();
        let mut fed = |bytes: &[u8]| {
            assert_eq!(feed_all(&mut keyboard, bytes), []);
            keyboard.take_special(5_000).map(|Special { usage, again }| (usage, again))
        };
        // Louder, held down: the keyboard says it again and again.
        assert_eq!([fed(&[0xE0, 0x30]), fed(&[0xE0, 0x30]), fed(&[])], [Some((0x80, false)), Some((0x80, true)), None]);
        // Quieter meanwhile, both let go, and once more.
        assert_eq!([fed(&[0xE0, 0x2E]), fed(&[0xE0, 0xB0]), fed(&[0xE0, 0xAE])], [Some((0x81, false)), None, None]);
        assert_eq!([fed(&[0xE0, 0x30]), fed(&[0xE0, 0xB0])], [Some((0x80, false)), None]);
        for (code, usage) in [(0x20, 0x7F), (0x22, 0xE8), (0x24, 0xE9), (0x10, 0xEA), (0x19, 0xEB)] {
            assert_eq!(fed(&[0xE0, code]), Some((usage, false)));
            // A letter in between is a letter.
            assert_eq!(fed(&[0xE0, code | 0x80]), None);
        }
        // They hold nothing down that others go by.
        assert_eq!(keyboard.modifiers(), Modifiers::default());
        assert_eq!(typed(&mut keyboard, &[0x1E, 0x9E]), "a");
    }

    #[test]
    fn a_key_that_never_says_it_was_let_go_works_every_time() {
        let mut keyboard = Keyboard::new();
        let mut mute_at = |now_ms| {
            assert_eq!(feed_all(&mut keyboard, &[0xE0, 0x20]), []);
            keyboard.take_special(now_ms).map(|special| special.again)
        };
        // Held down, it is said after a second at the latest, and then many times a second.
        assert_eq!([0, 1_000, 1_030, 1_060].map(&mut mute_at), [Some(false), Some(true), Some(true), Some(true)]);
        assert_eq!([4_000, 6_000, 6_500].map(mute_at), [Some(false), Some(false), Some(true)]);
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
    fn what_is_typing() {
        let types = |codes: &[u8]| feed_all(&mut Keyboard::new(), codes).iter().any(KeyEvent::is_typing);
        // A letter, also a large one, a space, Enter, Backspace and an arrow.
        for codes in [&[0x1E][..], &[0x2A, 0x1E], &[0x39], &[0x1C], &[0x0E], &[0xE0, 0x48]] {
            assert!(types(codes), "{codes:X?}");
        }
        // Ctrl and Shift alone, letting go of a letter, Ctrl+C, Alt+F4, F5 and Caps Lock.
        for codes in [&[0x1D][..], &[0x2A], &[0x9E], &[0x1D, 0x2E, 0xAE], &[0x38, 0x3E], &[0x3F], &[0x3A]] {
            assert!(!types(codes), "{codes:X?}");
        }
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
            text.extend(keyboard.key_by_usage(usage, true).filter_map(|event| event.character));
            keyboard.key_by_usage(usage, false);
        }
        text
    }

    #[test]
    fn usages_type_the_same_characters_as_scan_codes() {
        // Every character key of the main block, by usage and by scan code,
        // without and with Shift.
        let pairs: [(u8, u8); 49] = [
            (0x04, 0x1E), (0x05, 0x30), (0x06, 0x2E), (0x07, 0x20), (0x08, 0x12), (0x09, 0x21),
            (0x0A, 0x22), (0x0B, 0x23), (0x0C, 0x17), (0x0D, 0x24), (0x0E, 0x25), (0x0F, 0x26),
            (0x10, 0x32), (0x11, 0x31), (0x12, 0x18), (0x13, 0x19), (0x14, 0x10), (0x15, 0x13),
            (0x16, 0x1F), (0x17, 0x14), (0x18, 0x16), (0x19, 0x2F), (0x1A, 0x11), (0x1B, 0x2D),
            (0x1C, 0x15), (0x1D, 0x2C), (0x1E, 0x02), (0x1F, 0x03), (0x20, 0x04), (0x21, 0x05),
            (0x22, 0x06), (0x23, 0x07), (0x24, 0x08), (0x25, 0x09), (0x26, 0x0A), (0x27, 0x0B),
            (0x2C, 0x39), (0x2D, 0x0C), (0x2E, 0x0D), (0x2F, 0x1A), (0x30, 0x1B), (0x31, 0x2B),
            (0x33, 0x27), (0x34, 0x28), (0x35, 0x29), (0x36, 0x33), (0x37, 0x34), (0x38, 0x35),
            (0x64, 0x56),
        ];
        for shift in [false, true] {
            let mut by_usage = Keyboard::new();
            let mut by_code = Keyboard::new();
            if shift {
                by_usage.key_by_usage(0xE1, true);
                by_code.feed(0x2A);
            }
            for (usage, code) in pairs {
                let from_usage = one(by_usage.key_by_usage(usage, true));
                let from_code = one(by_code.feed(code));
                assert_eq!(from_usage, from_code, "usage {usage:#04x}, scan code {code:#04x}");
                assert!(from_usage.character.is_some());
                assert_eq!(by_usage.key_by_usage(usage, false), by_code.feed(code | 0x80));
            }
        }
    }

    /// Table 10.1 of the HID Usage Tables 1.5: what stands on each key of an American keyboard, in the order
    /// of the usages from 0x04 on.
    #[test]
    fn an_american_keyboard_types_what_the_usage_tables_say() {
        let mut keyboard = layout_named("us");
        let keys: Vec<u8> = (0x04..=0x27).chain(0x2C..=0x38).collect();
        let small = r"abcdefghijklmnopqrstuvwxyz1234567890 -=[]\\;'`,./";
        let large = r#"ABCDEFGHIJKLMNOPQRSTUVWXYZ!@#$%^&*() _+{}||:"~<>?"#;
        assert_eq!(typed_by_usage(&mut keyboard, &keys), small);
        assert_eq!(typed_with(&mut keyboard, &[0xE5], &keys), large);
        // F1 to F12, and the number pad from its slash on, with Num Lock.
        for (usage, number) in (0x3A..=0x45).zip(1..) {
            assert_eq!(one(keyboard.key_by_usage(usage, true)).key, Key::Function(number));
        }
        assert_eq!(typed_by_usage(&mut keyboard, &(0x54..=0x57).chain(0x59..=0x63).collect::<Vec<_>>()), "/*-+1234567890.");
        // The key beside the left Shift that this keyboard does not have, and Enter on the number pad.
        assert_eq!(typed_by_usage(&mut keyboard, &[0x64]), "\\");
        assert_eq!(one(keyboard.key_by_usage(0x58, true)).key, Key::Enter);
        // In the footnotes: what the two keys that only others have are in other countries.
        for (id, usage, characters) in [("uk", 0x32, "#~"), ("uk", 0x64, "\\|"), ("it", 0x64, "<>"), ("de", 0x64, "<>"), ("fr", 0x64, "<>"), ("es", 0x64, "<>")] {
            let mut keyboard = layout_named(id);
            let typed = [typed_by_usage(&mut keyboard, &[usage]), typed_with(&mut keyboard, &[0xE1], &[usage])].concat();
            assert_eq!(typed, characters, "{id}");
        }
    }

    #[test]
    fn usages_of_keys_without_characters() {
        let mut keyboard = Keyboard::new();
        let usages = [
            0x28, 0x29, 0x2A, 0x2B, 0x3A, 0x45, 0x46, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, 0x50, 0x51, 0x52, 0x58, 0x65, 0xE3,
        ];
        let keys: Vec<Key> = usages.iter().map(|&usage| one(keyboard.key_by_usage(usage, true)).key).collect();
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
            assert_eq!(keyboard.key_by_usage(usage, true), Events::NONE, "usage {usage:#04x}");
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
        assert!(one(keyboard.key_by_usage(0x06, true)).is_ctrl('c'));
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
        let keys: Vec<Key> = keypad[..11].iter().flat_map(|&usage| keyboard.key_by_usage(usage, true)).map(|event| event.key).collect();
        assert_eq!(
            keys,
            [Key::Home, Key::Up, Key::PageUp, Key::Left, Key::Right, Key::End, Key::Down, Key::PageDown, Key::Insert, Key::Delete]
        );
    }

    fn layout_named(id: &str) -> Keyboard {
        Keyboard::with_layout(layout::by_id(id).unwrap())
    }

    const LEFT_SHIFT: u8 = 0xE1;
    const CAPS: u8 = 0x39;
    const ENTER: u8 = 0x28;

    /// Types with a key held down.
    fn typed_with(keyboard: &mut Keyboard, held: &[u8], usages: &[u8]) -> String {
        for &usage in held {
            keyboard.key_by_usage(usage, true);
        }
        let text = typed_by_usage(keyboard, usages);
        for &usage in held {
            keyboard.key_by_usage(usage, false);
        }
        text
    }

    #[test]
    fn an_italian_keyboard_types_what_is_printed_on_it() {
        let mut keyboard = layout_named("it");
        // The keys at the right of the letters, by scan code, as PS/2 has them.
        assert_eq!(typed(&mut keyboard, &[0x29, 0x0C, 0x0D, 0x1A, 0x1B, 0x27, 0x28, 0x2B, 0x56, 0x33, 0x34, 0x35]), "\\'ìè+òàù<,.-");
        assert_eq!(typed_with(&mut keyboard, &[LEFT_SHIFT], &[0x35, 0x1F, 0x20, 0x24, 0x2D, 0x2E, 0x2F, 0x33, 0x34, 0x32, 0x64]), "|\"£/?^éç°§>");
        assert_eq!(typed_with(&mut keyboard, &[RIGHT_ALT], &[0x33, 0x34, 0x2F, 0x30, 0x08, 0x22, 0x2D, 0x2E]), "@#[]€€`~");
        assert_eq!(typed_with(&mut keyboard, &[RIGHT_ALT, LEFT_SHIFT], &[0x2F, 0x30]), "{}");
        // The number pad has the sign for decimals that the country has.
        assert_eq!(typed_by_usage(&mut keyboard, &[0x59, DECIMAL, 0x5D]), "1,5");
        assert_eq!(typed_by_usage(&mut Keyboard::new(), &[0x59, DECIMAL, 0x5D]), "1.5");
        // Some have both signs there, and one to see what comes of it.
        assert_eq!(typed_by_usage(&mut keyboard, &[0x59, OTHER_DECIMAL, 0x5D, 0x67]), "1.5=");
        assert_eq!(typed_by_usage(&mut Keyboard::new(), &[0x59, OTHER_DECIMAL, 0x5D, 0x67]), "1,5=");
    }

    #[test]
    fn alt_gr_is_no_modifier_for_a_program() {
        let mut keyboard = layout_named("it");
        let alt_gr = one(keyboard.key_by_usage(RIGHT_ALT, true));
        assert_eq!((alt_gr.key, alt_gr.modifiers), (Key::Alt, Modifiers::default()));
        let at = one(keyboard.key_by_usage(0x33, true));
        assert_eq!((at.key, at.character, at.modifiers), (Key::Character('ò'), Some('@'), Modifiers::default()));
        // A key without a third character types nothing with it.
        let nothing = one(keyboard.key_by_usage(0x04, true));
        assert_eq!((nothing.key, nothing.character), (Key::Character('a'), None));
        keyboard.key_by_usage(RIGHT_ALT, false);
        // The left one stays Alt; and so does the right one where no key has a
        // third character.
        keyboard.key_by_usage(0xE2, true);
        assert!(keyboard.modifiers().alt);
        let mut american = Keyboard::new();
        american.key_by_usage(RIGHT_ALT, true);
        let event = one(american.key_by_usage(0x04, true));
        assert_eq!((event.character, event.modifiers.alt), (Some('a'), true));
    }

    #[test]
    fn a_command_goes_by_the_letter_on_the_key() {
        // Where Americans have Z, Germans have Y and the French W.
        for (id, usage, letter) in [("us", 0x1D, 'z'), ("de", 0x1C, 'z'), ("fr", 0x1A, 'z'), ("fr", 0x14, 'a'), ("it", 0x1D, 'z')] {
            let mut keyboard = layout_named(id);
            keyboard.key_by_usage(0xE0, true);
            assert!(one(keyboard.key_by_usage(usage, true)).is_ctrl(letter), "{id}: {letter}");
        }
    }

    #[test]
    fn caps_lock_makes_every_letter_large() {
        let mut keyboard = layout_named("it");
        typed_by_usage(&mut keyboard, &[CAPS]);
        // a è ì ò à ù 1, and with Shift, which has é and ç on keys of small letters.
        assert_eq!(typed_by_usage(&mut keyboard, &[0x04, 0x2F, 0x2E, 0x33, 0x34, 0x31, 0x1E]), "AÈÌÒÀÙ1");
        assert_eq!(typed_with(&mut keyboard, &[LEFT_SHIFT], &[0x04, 0x2F, 0x2E, 0x33, 0x34, 0x31, 0x1E]), "aÉ^Ç°§!");
        assert_eq!(typed_with(&mut keyboard, &[RIGHT_ALT], &[0x08, 0x33]), "€@");
        // Where both sizes are on one key, Shift undoes it.
        let mut keyboard = layout_named("de");
        typed_by_usage(&mut keyboard, &[CAPS]);
        assert_eq!(typed_by_usage(&mut keyboard, &[0x34, 0x2F, 0x2D]), "ÄÜß");
        assert_eq!(typed_with(&mut keyboard, &[LEFT_SHIFT], &[0x34, 0x2F, 0x2D]), "äü?");
        let mut keyboard = layout_named("us-intl");
        typed_by_usage(&mut keyboard, &[CAPS]);
        assert_eq!(typed_with(&mut keyboard, &[RIGHT_ALT], &[0x04, 0x11]), "ÁÑ");
        assert_eq!(typed_with(&mut keyboard, &[RIGHT_ALT, LEFT_SHIFT], &[0x04, 0x11]), "áñ");
    }

    /// The key of the quotes, which is the accent of US International.
    const QUOTE: u8 = 0x34;

    #[test]
    fn an_accent_goes_onto_the_next_letter() {
        let mut keyboard = layout_named("us-intl");
        let accent = one(keyboard.key_by_usage(QUOTE, true));
        assert_eq!((accent.key, accent.character), (Key::Character('\''), None));
        keyboard.key_by_usage(QUOTE, false);
        let letter = one(keyboard.key_by_usage(0x08, true));
        assert_eq!((letter.key, letter.character), (Key::Character('e'), Some('é')));
        // It is used up by that; and a large letter takes one as well.
        assert_eq!(typed_by_usage(&mut keyboard, &[0x08, QUOTE]), "e");
        assert_eq!(typed_with(&mut keyboard, &[LEFT_SHIFT], &[0x08]), "É");
        assert_eq!(typed_by_usage(&mut keyboard, &[QUOTE, CAPS, 0x04, CAPS]), "Á");
    }

    #[test]
    fn an_accent_without_a_letter_is_not_lost() {
        let mut keyboard = layout_named("us-intl");
        // A blank gives it alone; what it cannot go onto comes after it.
        assert_eq!(typed_by_usage(&mut keyboard, &[QUOTE, SPACE, 0x04]), "'a");
        assert_eq!(typed_by_usage(&mut keyboard, &[QUOTE, 0x1B, 0x1B]), "'xx");
        assert_eq!(typed_by_usage(&mut keyboard, &[QUOTE, QUOTE, 0x08]), "''e");
        let both: Vec<KeyEvent> = {
            keyboard.key_by_usage(QUOTE, true);
            keyboard.key_by_usage(QUOTE, false);
            keyboard.key_by_usage(ENTER, true).collect()
        };
        assert_eq!(both.iter().map(|event| event.key).collect::<Vec<_>>(), [Key::Character('\''), Key::Enter]);
        assert_eq!(both[0].character, Some('\''));
        // Every other key calls it off, and so does a command.
        for key in [0x29, 0x3A, 0x50, 0x4C, 0xE3] {
            assert_eq!(typed_by_usage(&mut keyboard, &[QUOTE, key, 0x08]), "e", "{key:#04x}");
        }
        typed_by_usage(&mut keyboard, &[QUOTE]);
        keyboard.key_by_usage(0xE0, true);
        assert!(one(keyboard.key_by_usage(0x06, true)).is_ctrl('c'));
        // With Ctrl the key is a command of its own and waits for nothing.
        assert_eq!(one(keyboard.key_by_usage(QUOTE, true)).character, Some('\''));
        keyboard.key_by_usage(QUOTE, false);
        keyboard.key_by_usage(0xE0, false);
        assert_eq!(typed_by_usage(&mut keyboard, &[0x08]), "e");
    }

    #[test]
    fn an_accent_that_is_held_down_is_one_accent() {
        let mut keyboard = layout_named("de");
        assert_eq!(keyboard.key_by_usage(0x35, true).count(), 1);
        for _ in 0..3 {
            assert_eq!(keyboard.key_by_usage(0x35, true), Events::NONE);
        }
        assert_eq!(keyboard.key_by_usage(0x35, false).count(), 1);
        assert_eq!(typed_by_usage(&mut keyboard, &[0x12]), "ô");
        // The same goes for the second of two: they are two signs, and nothing
        // waits for the letter behind them.
        assert_eq!(typed_by_usage(&mut keyboard, &[0x35]), "");
        assert_eq!(keyboard.key_by_usage(0x35, true).count(), 2);
        for _ in 0..3 {
            assert_eq!(keyboard.key_by_usage(0x35, true), Events::NONE);
        }
        keyboard.key_by_usage(0x35, false);
        assert_eq!(typed_by_usage(&mut keyboard, &[0x12]), "o");
    }

    #[test]
    fn a_command_calls_an_accent_off() {
        const LEFT_CTRL: u8 = 0xE0;
        const LEFT_ALT: u8 = 0xE2;
        const TAB: u8 = 0x2B;
        // Alt+Tab, Ctrl+Backspace and the like: an accent that was typed with them
        // would be a command itself, and go to the window that is left.
        for (held, key) in [(LEFT_ALT, TAB), (LEFT_CTRL, TAB), (LEFT_CTRL, 0x2A), (LEFT_CTRL, ENTER), (LEFT_ALT, 0x3D)] {
            let mut keyboard = layout_named("us-intl");
            assert_eq!(typed_by_usage(&mut keyboard, &[QUOTE]), "");
            keyboard.key_by_usage(held, true);
            let event = one(keyboard.key_by_usage(key, true));
            assert_eq!(event.character, None, "{held:#04x} {key:#04x}");
            keyboard.key_by_usage(key, false);
            keyboard.key_by_usage(held, false);
            assert_eq!(typed_by_usage(&mut keyboard, &[0x08]), "e", "{held:#04x} {key:#04x}");
        }
        // Shift makes no command of them.
        let mut keyboard = layout_named("us-intl");
        typed_by_usage(&mut keyboard, &[QUOTE]);
        assert_eq!(typed_with(&mut keyboard, &[LEFT_SHIFT], &[ENTER]), "'");
    }

    #[test]
    fn two_keyboards_have_their_accents_for_themselves() {
        let (mut one, mut other) = (layout_named("fr"), layout_named("fr"));
        // The key at the right of P.
        assert_eq!(typed_by_usage(&mut one, &[0x2F]), "");
        assert_eq!(typed_by_usage(&mut other, &[0x08]), "e");
        assert_eq!(typed_by_usage(&mut one, &[0x08]), "ê");
    }

    #[test]
    fn what_a_layout_says_about_a_character_types_it() {
        for layout in &layout::ALL {
            for character in (' '..='~').chain('\u{A1}'..='ÿ').chain(['€', '‘', '’']) {
                let Some(strokes) = layout.key_for(character) else {
                    continue;
                };
                let mut keyboard = Keyboard::with_layout(layout);
                let mut text = String::new();
                for stroke in strokes.accent.into_iter().chain([strokes.key]) {
                    let held: Vec<u8> =
                        [(stroke.shift, LEFT_SHIFT), (stroke.alt_gr, RIGHT_ALT)].into_iter().filter(|(held, _)| *held).map(|(_, key)| key).collect();
                    text += &typed_with(&mut keyboard, &held, &[stroke.usage]);
                }
                assert_eq!(text, character.to_string(), "{}: {strokes:?}", layout.id);
            }
        }
    }
}
