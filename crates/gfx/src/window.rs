//! What a window and its program tell each other.
//!
//! The desktop, which is part of the kernel, queues an event for a window
//! whenever the user did something to it; the program takes the events one
//! by one. The types are the same on both sides, and so is the way an event
//! is written as six numbers to cross the border between them
//! ([`WindowEvent::to_record`], [`WindowEvent::from_record`]).

use duffos_abi::event;
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};

/// A button of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Something that happened to a window. Positions are relative to the
/// top-left corner of the client area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowEvent {
    /// A key was pressed (or is repeating) while the window had the focus.
    Key(KeyEvent),
    /// A mouse button was pressed inside the client area.
    MouseDown {
        x: i32,
        y: i32,
        button: MouseButton,
        /// 1 for a single press, 2 for the second press of a double click,
        /// 3 for the third press in a row.
        clicks: u8,
        /// The modifier keys that were held.
        modifiers: Modifiers,
    },
    /// A mouse button that was pressed inside the client area was released,
    /// wherever the pointer is by now.
    MouseUp { x: i32, y: i32, button: MouseButton },
    /// The pointer moved over the client area, or anywhere while a button
    /// that was pressed inside the client area is held.
    MouseMove { x: i32, y: i32 },
    /// The pointer left the client area.
    MouseLeave,
    /// The mouse wheel was turned over the window. Positive numbers scroll
    /// down (towards the end of the contents).
    Wheel { x: i32, y: i32, delta: i32 },
    /// The client area has a new size.
    Resized,
    /// The window came to the front (`true`) or another one did.
    Focus(bool),
    /// The menu the program asked for is gone: the user chose the item with
    /// this number, or none.
    Menu(Option<u16>),
    /// The user wants the window closed. The program ends, unless it has
    /// something to ask first.
    CloseRequest,
    /// The program has to end now.
    Close,
    /// Something is carried over the client area with the mouse: the
    /// pointer has come over it, has moved there, or Ctrl, Shift or Alt
    /// changed. The program says what letting go here would do; until it
    /// does, the answer is that nothing would be taken.
    DragOver {
        x: i32,
        y: i32,
        /// The modifier keys that are held.
        modifiers: Modifiers,
        /// The drag began in this very window.
        own: bool,
    },
    /// What was carried over the client area is there no more: the pointer
    /// has left, or the drag is over without anything being let go here.
    DragLeave,
    /// What was carried was let go over the client area: the program does
    /// with it what the place and the keys call for.
    Drop {
        x: i32,
        y: i32,
        /// The modifier keys that were held.
        modifiers: Modifiers,
        /// The drag began in this very window.
        own: bool,
    },
    /// The drag that began in this window is over: the button was let go,
    /// or the drag was called off. It stands for the release of the button,
    /// which the window is not told of otherwise.
    DragEnd {
        /// A window was given what was carried.
        taken: bool,
    },
    /// The program has one window at most, and it was started again with
    /// something to open while that window was there: the window came to
    /// the front, and what was to be opened is asked for
    /// (`Window::asked` of the SDK).
    Again,
    /// The user has changed how things are to look. The SDK takes this one
    /// itself: it asks what is chosen now, and hands the program
    /// [`WindowEvent::Resized`], to which every program answers by drawing
    /// everything again (and by giving up a drag or a name that is being
    /// typed, where it does that when its window has another size).
    Appearance,
    /// Another thread of the program has something to say to the one that
    /// looks after the window (`Poster::post` of the SDK): this value.
    Posted(u64),
    /// A key for music was pressed, whatever window had the focus. The program
    /// that played something last is told, whether it does so now or not.
    Media(Media),
}

/// What the keys for music ask for. Keyboards have one for the first two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    /// Stop for a while, or go on.
    PlayPause,
    Next,
    Previous,
    Stop,
}

impl Media {
    /// All of them, in the order of their numbers, which begin with 1.
    const ALL: [Self; 4] = [Self::PlayPause, Self::Next, Self::Previous, Self::Stop];

    fn number(self) -> u32 {
        self as u32 + 1
    }

    fn from_number(number: u32) -> Option<Self> {
        Self::ALL.get(number.checked_sub(1)? as usize).copied()
    }
}

/// The shape of the pointer over a client area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    /// The bar that marks a place in text.
    Text,
    /// None: whoever looks at a picture on the whole screen wants to see nothing else.
    Hidden,
}

impl Cursor {
    /// The shape as a number, for the border between a program and the
    /// kernel.
    pub const fn number(self) -> u8 {
        match self {
            Cursor::Arrow => 0,
            Cursor::Text => 1,
            Cursor::Hidden => 2,
        }
    }

    /// The shape a number stands for; the arrow for a number that stands
    /// for none.
    pub const fn from_number(number: u8) -> Self {
        match number {
            1 => Cursor::Text,
            2 => Cursor::Hidden,
            _ => Cursor::Arrow,
        }
    }
}

/// An event as it crosses the border between the kernel and a program: what
/// happened, and up to five numbers about it.
pub type Record = [u32; RECORD_NUMBERS];
/// The numbers an event is written as.
pub const RECORD_NUMBERS: usize = 6;
/// The bytes of a [`Record`].
pub const RECORD_BYTES: usize = RECORD_NUMBERS * 4;

const KIND_KEY: u32 = 1;
const KIND_MOUSE_DOWN: u32 = 2;
const KIND_MOUSE_UP: u32 = 3;
const KIND_MOUSE_MOVE: u32 = 4;
const KIND_MOUSE_LEAVE: u32 = 5;
const KIND_WHEEL: u32 = 6;
const KIND_RESIZED: u32 = 7;
const KIND_FOCUS: u32 = 8;
const KIND_MENU: u32 = 9;
const KIND_CLOSE_REQUEST: u32 = 10;
const KIND_CLOSE: u32 = 11;
const KIND_DRAG_OVER: u32 = 12;
const KIND_DRAG_LEAVE: u32 = 13;
const KIND_DROP: u32 = 14;
const KIND_DRAG_END: u32 = 15;
const KIND_AGAIN: u32 = 16;
// The numbers after these are given out in the crate `duffos-abi`.
const KIND_APPEARANCE: u32 = event::APPEARANCE;
const KIND_POSTED: u32 = event::POSTED;
const KIND_MEDIA: u32 = event::MEDIA;

// A key is written as its group in the highest byte and a number in the
// rest: a character, a function key, or one of the named keys.
const KEY_CHARACTER: u32 = 1 << 24;
const KEY_FUNCTION: u32 = 2 << 24;
const KEY_NAMED: u32 = 3 << 24;
const KEY_GROUP: u32 = 0xFF << 24;

/// The keys that have a name, in the order of their numbers.
const NAMED_KEYS: [Key; 22] = [
    Key::Enter,
    Key::Backspace,
    Key::Tab,
    Key::Escape,
    Key::Insert,
    Key::Delete,
    Key::Home,
    Key::End,
    Key::PageUp,
    Key::PageDown,
    Key::Up,
    Key::Down,
    Key::Left,
    Key::Right,
    Key::Shift,
    Key::Ctrl,
    Key::Alt,
    Key::CapsLock,
    Key::NumLock,
    Key::ScrollLock,
    Key::PrintScreen,
    Key::Pause,
];
/// The number of [`Key::System`], which comes after the named keys of the
/// table.
const KEY_SYSTEM: u32 = KEY_NAMED | NAMED_KEYS.len() as u32;

const FLAG_PRESSED: u32 = 1;
const FLAG_SHIFT: u32 = 1 << 1;
const FLAG_CTRL: u32 = 1 << 2;
const FLAG_ALT: u32 = 1 << 3;
const FLAG_CHARACTER: u32 = 1 << 4;

fn key_number(key: Key) -> u32 {
    match key {
        Key::Character(character) => KEY_CHARACTER | character as u32,
        Key::Function(number) => KEY_FUNCTION | number as u32,
        Key::System => KEY_SYSTEM,
        named => {
            let index = NAMED_KEYS
                .iter()
                .position(|other| *other == named)
                .unwrap_or(NAMED_KEYS.len());
            KEY_NAMED | index as u32
        }
    }
}

fn key_of(number: u32) -> Option<Key> {
    let rest = number & !KEY_GROUP;
    match number & KEY_GROUP {
        KEY_CHARACTER => char::from_u32(rest).map(Key::Character),
        KEY_FUNCTION => u8::try_from(rest).ok().map(Key::Function),
        KEY_NAMED if number == KEY_SYSTEM => Some(Key::System),
        KEY_NAMED => NAMED_KEYS.get(rest as usize).copied(),
        _ => None,
    }
}

fn modifier_flags(modifiers: Modifiers) -> u32 {
    (if modifiers.shift { FLAG_SHIFT } else { 0 })
        | (if modifiers.ctrl { FLAG_CTRL } else { 0 })
        | (if modifiers.alt { FLAG_ALT } else { 0 })
}

fn modifiers_of(flags: u32) -> Modifiers {
    Modifiers {
        shift: flags & FLAG_SHIFT != 0,
        ctrl: flags & FLAG_CTRL != 0,
        alt: flags & FLAG_ALT != 0,
    }
}

fn button_number(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
    }
}

fn button_of(number: u32) -> Option<MouseButton> {
    match number {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Right),
        2 => Some(MouseButton::Middle),
        _ => None,
    }
}

impl WindowEvent {
    /// The event as six numbers: what happened, then what it is about.
    pub fn to_record(&self) -> Record {
        match *self {
            WindowEvent::Key(key) => [
                KIND_KEY,
                key_number(key.key),
                0,
                0,
                (if key.pressed { FLAG_PRESSED } else { 0 })
                    | modifier_flags(key.modifiers)
                    | (if key.character.is_some() {
                        FLAG_CHARACTER
                    } else {
                        0
                    }),
                key.character.map_or(0, |character| character as u32),
            ],
            WindowEvent::MouseDown {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => [
                KIND_MOUSE_DOWN,
                button_number(button),
                x as u32,
                y as u32,
                modifier_flags(modifiers),
                clicks as u32,
            ],
            WindowEvent::MouseUp { x, y, button } => [
                KIND_MOUSE_UP,
                button_number(button),
                x as u32,
                y as u32,
                0,
                0,
            ],
            WindowEvent::MouseMove { x, y } => [KIND_MOUSE_MOVE, 0, x as u32, y as u32, 0, 0],
            WindowEvent::MouseLeave => [KIND_MOUSE_LEAVE, 0, 0, 0, 0, 0],
            WindowEvent::Wheel { x, y, delta } => {
                [KIND_WHEEL, delta as u32, x as u32, y as u32, 0, 0]
            }
            WindowEvent::Resized => [KIND_RESIZED, 0, 0, 0, 0, 0],
            WindowEvent::Focus(focused) => [KIND_FOCUS, focused as u32, 0, 0, 0, 0],
            WindowEvent::Menu(chosen) => [
                KIND_MENU,
                chosen.is_some() as u32,
                0,
                0,
                0,
                chosen.unwrap_or(0) as u32,
            ],
            WindowEvent::CloseRequest => [KIND_CLOSE_REQUEST, 0, 0, 0, 0, 0],
            WindowEvent::Close => [KIND_CLOSE, 0, 0, 0, 0, 0],
            WindowEvent::DragOver {
                x,
                y,
                modifiers,
                own,
            } => [
                KIND_DRAG_OVER,
                own as u32,
                x as u32,
                y as u32,
                modifier_flags(modifiers),
                0,
            ],
            WindowEvent::DragLeave => [KIND_DRAG_LEAVE, 0, 0, 0, 0, 0],
            WindowEvent::Drop {
                x,
                y,
                modifiers,
                own,
            } => [
                KIND_DROP,
                own as u32,
                x as u32,
                y as u32,
                modifier_flags(modifiers),
                0,
            ],
            WindowEvent::DragEnd { taken } => [KIND_DRAG_END, taken as u32, 0, 0, 0, 0],
            WindowEvent::Again => [KIND_AGAIN, 0, 0, 0, 0, 0],
            WindowEvent::Appearance => [KIND_APPEARANCE, 0, 0, 0, 0, 0],
            WindowEvent::Posted(value) => {
                [KIND_POSTED, value as u32, 0, 0, 0, (value >> 32) as u32]
            }
            WindowEvent::Media(media) => [KIND_MEDIA, media.number(), 0, 0, 0, 0],
        }
    }

    /// The event six numbers stand for, or `None` if they stand for none.
    pub fn from_record(record: &Record) -> Option<Self> {
        let [kind, first, x, y, flags, last] = *record;
        let (x, y) = (x as i32, y as i32);
        Some(match kind {
            KIND_KEY => WindowEvent::Key(KeyEvent {
                key: key_of(first)?,
                pressed: flags & FLAG_PRESSED != 0,
                modifiers: modifiers_of(flags),
                character: if flags & FLAG_CHARACTER != 0 {
                    Some(char::from_u32(last)?)
                } else {
                    None
                },
            }),
            KIND_MOUSE_DOWN => WindowEvent::MouseDown {
                x,
                y,
                button: button_of(first)?,
                clicks: u8::try_from(last).ok()?,
                modifiers: modifiers_of(flags),
            },
            KIND_MOUSE_UP => WindowEvent::MouseUp {
                x,
                y,
                button: button_of(first)?,
            },
            KIND_MOUSE_MOVE => WindowEvent::MouseMove { x, y },
            KIND_MOUSE_LEAVE => WindowEvent::MouseLeave,
            KIND_WHEEL => WindowEvent::Wheel {
                x,
                y,
                delta: first as i32,
            },
            KIND_RESIZED => WindowEvent::Resized,
            KIND_FOCUS => WindowEvent::Focus(first != 0),
            KIND_MENU => WindowEvent::Menu(if first != 0 {
                Some(u16::try_from(last).ok()?)
            } else {
                None
            }),
            KIND_CLOSE_REQUEST => WindowEvent::CloseRequest,
            KIND_CLOSE => WindowEvent::Close,
            KIND_DRAG_OVER => WindowEvent::DragOver {
                x,
                y,
                modifiers: modifiers_of(flags),
                own: first != 0,
            },
            KIND_DRAG_LEAVE => WindowEvent::DragLeave,
            KIND_DROP => WindowEvent::Drop {
                x,
                y,
                modifiers: modifiers_of(flags),
                own: first != 0,
            },
            KIND_DRAG_END => WindowEvent::DragEnd { taken: first != 0 },
            KIND_AGAIN => WindowEvent::Again,
            KIND_APPEARANCE => WindowEvent::Appearance,
            KIND_POSTED => WindowEvent::Posted(u64::from(last) << 32 | u64::from(first)),
            KIND_MEDIA => WindowEvent::Media(Media::from_number(first)?),
            _ => return None,
        })
    }

    /// The record as bytes, as it lies in the memory of a program.
    pub fn to_bytes(&self) -> [u8; RECORD_BYTES] {
        let mut bytes = [0; RECORD_BYTES];
        for (number, place) in self.to_record().iter().zip(bytes.as_chunks_mut::<4>().0) {
            *place = number.to_le_bytes();
        }
        bytes
    }

    /// The event the bytes of a record stand for.
    pub fn from_bytes(bytes: &[u8; RECORD_BYTES]) -> Option<Self> {
        let mut record = [0; RECORD_NUMBERS];
        for (number, place) in record.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *number = u32::from_le_bytes(*place);
        }
        Self::from_record(&record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, character: Option<char>, pressed: bool, modifiers: Modifiers) -> WindowEvent {
        WindowEvent::Key(KeyEvent {
            key,
            pressed,
            modifiers,
            character,
        })
    }

    #[test]
    fn every_event_comes_back_from_its_record() {
        let none = Modifiers::default();
        let all = Modifiers {
            shift: true,
            ctrl: true,
            alt: true,
        };
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let mut events = alloc::vec![
            key(Key::Character('a'), Some('A'), true, shift),
            key(
                Key::Character('c'),
                None,
                true,
                Modifiers { ctrl: true, ..none }
            ),
            key(Key::Character('\u{20ac}'), Some('\u{20ac}'), false, none),
            key(Key::Function(1), None, true, none),
            key(Key::Function(12), None, false, all),
            key(Key::System, None, true, none),
            WindowEvent::MouseDown {
                x: 12,
                y: -3,
                button: MouseButton::Left,
                clicks: 2,
                modifiers: shift,
            },
            WindowEvent::MouseDown {
                x: i32::MAX,
                y: i32::MIN,
                button: MouseButton::Middle,
                clicks: 3,
                modifiers: all,
            },
            WindowEvent::MouseUp {
                x: -1,
                y: 700,
                button: MouseButton::Right,
            },
            WindowEvent::MouseMove { x: -40, y: 9 },
            WindowEvent::MouseLeave,
            WindowEvent::Wheel {
                x: 5,
                y: 6,
                delta: -3
            },
            WindowEvent::Wheel {
                x: 5,
                y: 6,
                delta: 1
            },
            WindowEvent::Resized,
            WindowEvent::Focus(true),
            WindowEvent::Focus(false),
            WindowEvent::Menu(None),
            WindowEvent::Menu(Some(0)),
            WindowEvent::Menu(Some(0xFF05)),
            WindowEvent::CloseRequest,
            WindowEvent::Close,
            WindowEvent::DragOver {
                x: 40,
                y: -7,
                modifiers: none,
                own: false,
            },
            WindowEvent::DragOver {
                x: i32::MIN,
                y: i32::MAX,
                modifiers: Modifiers { ctrl: true, ..none },
                own: true,
            },
            WindowEvent::DragLeave,
            WindowEvent::Drop {
                x: 3,
                y: 900,
                modifiers: all,
                own: false,
            },
            WindowEvent::Drop {
                x: -2,
                y: 0,
                modifiers: shift,
                own: true,
            },
            WindowEvent::DragEnd { taken: true },
            WindowEvent::DragEnd { taken: false },
            WindowEvent::Again,
            WindowEvent::Appearance,
            WindowEvent::Posted(0),
            WindowEvent::Posted(u64::MAX - 5),
            WindowEvent::Media(Media::PlayPause),
            WindowEvent::Media(Media::Next),
            WindowEvent::Media(Media::Previous),
            WindowEvent::Media(Media::Stop),
        ];
        for named in NAMED_KEYS {
            events.push(key(named, None, true, none));
        }
        for event in events {
            assert_eq!(WindowEvent::from_record(&event.to_record()), Some(event));
            assert_eq!(WindowEvent::from_bytes(&event.to_bytes()), Some(event));
        }
    }

    #[test]
    fn numbers_that_stand_for_nothing_are_no_event() {
        assert_eq!(WindowEvent::from_record(&[0, 0, 0, 0, 0, 0]), None);
        assert_eq!(WindowEvent::from_record(&[20, 0, 0, 0, 0, 0]), None);
        assert_eq!(WindowEvent::from_record(&[u32::MAX; 6]), None);
        // A key of no group, a named key behind the last one, a character
        // that is none, a function key that does not fit.
        assert_eq!(
            WindowEvent::from_record(&[KIND_KEY, 5, 0, 0, FLAG_PRESSED, 0]),
            None
        );
        assert_eq!(
            WindowEvent::from_record(&[KIND_KEY, KEY_SYSTEM + 1, 0, 0, FLAG_PRESSED, 0]),
            None
        );
        assert_eq!(
            WindowEvent::from_record(&[KIND_KEY, KEY_CHARACTER | 0xD800, 0, 0, FLAG_PRESSED, 0]),
            None
        );
        assert_eq!(
            WindowEvent::from_record(&[KIND_KEY, KEY_FUNCTION | 300, 0, 0, FLAG_PRESSED, 0]),
            None
        );
        assert_eq!(
            WindowEvent::from_record(&[
                KIND_KEY,
                KEY_CHARACTER | 'a' as u32,
                0,
                0,
                FLAG_CHARACTER,
                0x11_0000
            ]),
            None
        );
        // A button there is none of, more clicks than fit, a menu item
        // with a number that is too large.
        assert_eq!(
            WindowEvent::from_record(&[KIND_MOUSE_DOWN, 3, 0, 0, 0, 1]),
            None
        );
        assert_eq!(
            WindowEvent::from_record(&[KIND_MOUSE_DOWN, 0, 0, 0, 0, 256]),
            None
        );
        assert_eq!(
            WindowEvent::from_record(&[KIND_MOUSE_UP, 9, 0, 0, 0, 0]),
            None
        );
        assert_eq!(
            WindowEvent::from_record(&[KIND_MENU, 1, 0, 0, 0, 0x1_0000]),
            None
        );
    }

    #[test]
    fn later_events_are_the_kinds_after_the_older_ones() {
        // A program built before there was dragging passes over kinds it
        // does not know: these must stay the numbers behind the last one
        // it knows.
        let none = Modifiers::default();
        let over = WindowEvent::DragOver {
            x: 1,
            y: 2,
            modifiers: Modifiers { ctrl: true, ..none },
            own: true,
        };
        assert_eq!(over.to_record(), [12, 1, 1, 2, FLAG_CTRL, 0]);
        assert_eq!(WindowEvent::DragLeave.to_record(), [13, 0, 0, 0, 0, 0]);
        let drop = WindowEvent::Drop {
            x: 5,
            y: 6,
            modifiers: none,
            own: false,
        };
        assert_eq!(drop.to_record(), [14, 0, 5, 6, 0, 0]);
        assert_eq!(
            WindowEvent::DragEnd { taken: true }.to_record(),
            [15, 1, 0, 0, 0, 0]
        );
        assert_eq!(
            WindowEvent::DragEnd { taken: false }.to_record(),
            [15, 0, 0, 0, 0, 0]
        );
        assert_eq!(WindowEvent::Appearance.to_record(), [17, 0, 0, 0, 0, 0]);
        assert_eq!(WindowEvent::Posted(0x1_0000_0002).to_record(), [18, 2, 0, 0, 0, 1]);
        assert_eq!(WindowEvent::Media(Media::Stop).to_record(), [19, 4, 0, 0, 0, 0]);
        assert_eq!([0, 5].map(|number| WindowEvent::from_record(&[19, number, 0, 0, 0, 0])), [None; 2]);
    }

    #[test]
    fn every_named_key_has_a_number_of_its_own() {
        for (index, named) in NAMED_KEYS.iter().enumerate() {
            assert_eq!(key_number(*named), KEY_NAMED | index as u32);
            assert_eq!(key_of(key_number(*named)), Some(*named));
        }
        assert_eq!(key_of(key_number(Key::System)), Some(Key::System));
    }

    #[test]
    fn the_pointer_shapes_have_numbers() {
        for cursor in [Cursor::Arrow, Cursor::Text, Cursor::Hidden] {
            assert_eq!(Cursor::from_number(cursor.number()), cursor);
        }
        assert_eq!(Cursor::from_number(200), Cursor::Arrow);
    }
}
