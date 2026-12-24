//! Carrying things from one window to another with the mouse.
//!
//! The system carries them; a program takes part in three ways.
//!
//! **Beginning a drag.** The user presses the left button on something and
//! moves the pointer with the button held. [`Start`] says when the pointer
//! has gone far enough for the thing to go with it; the program then hands
//! over what is to be carried ([`begin`]): files and folders by their
//! paths, or text, with the picture and the one line that the system shows
//! beside the pointer. From then on the window hears no more of the mouse
//! for this hold. `WindowEvent::DragEnd` says how it ended: it stands for
//! the release of the button.
//!
//! **Saying what letting go would do.** While something is carried over
//! the window, the program gets `WindowEvent::DragOver` with the place of
//! the pointer and the keys that are held. It looks at what is carried
//! ([`carried`]) and answers with `Window::answer_drop`: nothing, a move, a
//! copy, or a use that leaves the things where they are. The system shows
//! the sign for the answer beside the pointer. Until the program answers,
//! and again each time the pointer comes over the window, the answer is
//! [`Effect::Nothing`]: a program that does nothing takes nothing.
//! `WindowEvent::DragLeave` says that the pointer has left, or that the
//! drag is over without anything being let go here.
//!
//! **Taking what is let go.** `WindowEvent::Drop` says that the button was
//! let go over the window, which has come to the front. The program
//! decides again from the place and the keys of that event (its last
//! answer may be older than the last move of the pointer), reads what was
//! carried ([`carried`]) and does the work, with its own rights and its
//! own questions. A window in which the drag began gets the event whatever
//! it last answered.
//!
//! Only the program whose window the pointer is over, and after the button
//! was let go the one that was given the things, can read what is carried.
//!
//! The functions here are about the main window of a program. One with several
//! windows asks each of them (`Window::begin_drag`, `Window::carried`).

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{call, drag as kind};
/// What a window says letting go over it would do with what is carried.
pub use duffos_kcore::drag::Effect;

use crate::sys;

/// The most that can be carried, in bytes: the text, or the paths with a
/// zero byte after each.
pub const MAX_BYTES: usize = kind::MAX_BYTES;

/// How far the pointer goes with the button held, in pixels, before what
/// was pressed on goes with it: further than this, across or down.
pub const START_DISTANCE: i32 = 6;

/// Something that is carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Carried {
    /// Files and folders, by their absolute paths.
    Files(Vec<String>),
    Text(String),
}

impl Carried {
    /// What it is, as the system numbers the kinds.
    #[cfg(feature = "gui")]
    fn kind(&self) -> u64 {
        match self {
            Carried::Files(_) => kind::FILES,
            Carried::Text(_) => kind::TEXT,
        }
    }

    /// The bytes it crosses the border as: the text, or the paths, each
    /// ended by a zero byte.
    #[cfg(any(feature = "gui", test))]
    pub(crate) fn bytes(&self) -> Vec<u8> {
        match self {
            Carried::Text(text) => Vec::from(text.as_bytes()),
            Carried::Files(paths) => {
                let mut bytes = Vec::new();
                for path in paths.iter().filter(|path| !path.is_empty()) {
                    bytes.extend_from_slice(path.as_bytes());
                    bytes.push(0);
                }
                bytes
            }
        }
    }

    /// What bytes of a kind stand for; `None` for a kind there is none of,
    /// and for nothing at all.
    pub(crate) fn from_bytes(what: u64, bytes: &[u8]) -> Option<Self> {
        match what {
            kind::TEXT => core::str::from_utf8(bytes)
                .ok()
                .filter(|text| !text.is_empty())
                .map(|text| Carried::Text(String::from(text))),
            kind::FILES => {
                let paths: Vec<String> = bytes
                    .split(|&byte| byte == 0)
                    .filter(|path| !path.is_empty())
                    .filter_map(|path| core::str::from_utf8(path).ok())
                    .map(String::from)
                    .collect();
                (!paths.is_empty()).then_some(Carried::Files(paths))
            }
            _ => None,
        }
    }
}

/// The number the system knows an effect by.
#[cfg(any(feature = "gui", test))]
pub(crate) fn effect_number(effect: Effect) -> u64 {
    match effect {
        Effect::Nothing => kind::NOTHING,
        Effect::Move => kind::MOVE,
        Effect::Copy => kind::COPY,
        Effect::Use => kind::USE,
    }
}

/// As much of a label as the system takes: whole characters of it.
#[cfg(any(feature = "gui", test))]
pub(crate) fn fitted_label(label: &str) -> &str {
    let mut end = label.len().min(kind::MAX_LABEL);
    while !label.is_char_boundary(end) {
        end -= 1;
    }
    &label[..end]
}

/// Begins to carry something from the window of this program, with the
/// picture and the one line the system shows of it beside the pointer (a
/// picture of the program's own drawing is shown as a plain file).
///
/// The system takes it only while the user holds the left button of the
/// mouse down in the window: a drag is begun by the user's hand. Returns
/// whether it took it. If it did, the window hears no more of the mouse
/// for this hold, neither that the pointer moves nor that the button is
/// let go, and `WindowEvent::DragEnd` says how the drag ended. If it did
/// not, everything is as it was.
#[cfg(feature = "gui")]
pub fn begin(carried: &Carried, icon: duffos_gfx::icons::Icon, label: &str) -> bool {
    begin_from(0, carried, icon, label)
}

/// Begins to carry something from the window that the calls name `window`.
#[cfg(feature = "gui")]
pub(crate) fn begin_from(window: u32, carried: &Carried, icon: duffos_gfx::icons::Icon, label: &str) -> bool {
    let bytes = carried.bytes();
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return false;
    }
    let (at, length) = sys::span(&bytes);
    let (label_at, label_length) = sys::span(fitted_label(label).as_bytes());
    let arguments = [carried.kind(), at, length, u64::from(icon.number()), label_at, label_length];
    // SAFETY: the kernel only reads the bytes and the label.
    unsafe { sys::ask(sys::about_window(call::DRAG_BEGIN, window), arguments) }.is_ok()
}

/// What is carried over the window of this program, or was last let go on
/// it. `None` if that is nothing, as it is for every program whose window
/// the pointer is not over.
pub fn carried() -> Option<Carried> {
    carried_over(0)
}

/// What is carried over the window that the calls name `window`.
pub(crate) fn carried_over(window: u32) -> Option<Carried> {
    let what = sys::ask_plain(sys::about_window(call::DRAG_KIND, window), [0; 6]).unwrap_or(kind::NONE);
    if what == kind::NONE {
        return None;
    }
    let mut buffer = alloc::vec![0u8; 256];
    loop {
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's.
        let length = unsafe { sys::ask(sys::about_window(call::DRAG_READ, window), [buffer_at, buffer_len, 0, 0, 0, 0]) }.ok()? as usize;
        if length <= buffer.len() {
            buffer.truncate(length);
            return Carried::from_bytes(what, &buffer);
        }
        // Something longer may be carried by the next call: ask again as
        // often as it takes.
        buffer.resize(length, 0);
    }
}

/// Remembers where the left button went down on something that can be
/// carried, and says when the pointer has gone far enough from there for
/// the thing to go with it. Every program begins a drag the same way with
/// it:
///
/// * the button goes down on such a thing: [`Start::press`];
/// * the pointer moves: if [`Start::moved`] says so, [`begin`];
/// * the button is let go, or something else ends the hold:
///   [`Start::release`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Start {
    from: Option<(i32, i32)>,
}

impl Start {
    pub const fn new() -> Self {
        Self { from: None }
    }

    /// The button went down at this point, on something that can be
    /// carried.
    pub fn press(&mut self, x: i32, y: i32) {
        self.from = Some((x, y));
    }

    /// Whether the button is down on something that has not begun to go
    /// with the pointer.
    pub fn is_pressed(&self) -> bool {
        self.from.is_some()
    }

    /// The pointer is at this point now. Returns `true` when it has gone
    /// far enough for the thing to go with it: once for each press.
    pub fn moved(&mut self, x: i32, y: i32) -> bool {
        match self.from {
            Some((from_x, from_y)) if (x - from_x).abs() > START_DISTANCE || (y - from_y).abs() > START_DISTANCE => {
                self.from = None;
                true
            }
            _ => false,
        }
    }

    /// The button was let go, or the hold is over for another reason.
    pub fn release(&mut self) {
        self.from = None;
    }
}
