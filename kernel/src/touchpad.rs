//! Touchpads: from the reports of a pad to the pointer.
//!
//! What the reports say and what the fingers mean is found out by `duffos-hid`, which knows
//! nothing of a kernel. This module is what lies between that and the input queue: it is the same for
//! every pad, whatever bus it hangs on. Its driver has the pad set up
//! ([`duffos_hid::set_up`]), makes a [`Pad`] of it, and passes the reports on.
//!
//! What the user has chosen ([`prefer`]) holds from the next report on. The drivers ask for it where
//! they may wait for nobody, so it is a number and not behind a lock.
//!
//! The log says that there is a pad and what it can do. Where the fingers are and what they
//! do is in no log.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_hid::{Action, ContactMap, FrameReader, PadFacts, PadKind, Preferences, Touchpad};
use duffos_kcore::mouse::{Buttons, MousePacket};
use duffos_registry::system::{self, Settings};

use crate::input::{self, Event};
use crate::time;

/// What the user has chosen, in one number; see [`pack`].
static PREFERENCES: AtomicU32 = AtomicU32::new(pack(&Settings::DEFAULT.touchpad));
/// How many pads are in use.
static IN_USE: AtomicU32 = AtomicU32::new(0);

const TAP: u32 = 1 << 8;
const NATURAL: u32 = 1 << 9;
const IGNORE_WHILE_TYPING: u32 = 1 << 10;

/// The speed in the lowest byte, and a bit for each of the others.
const fn pack(chosen: &system::Touchpad) -> u32 {
    let mut packed = chosen.speed.number() as u32;
    if chosen.tap {
        packed |= TAP;
    }
    if chosen.natural {
        packed |= NATURAL;
    }
    if chosen.ignore_while_typing {
        packed |= IGNORE_WHILE_TYPING;
    }
    packed
}

/// The user has chosen this.
pub fn prefer(chosen: &system::Touchpad) {
    PREFERENCES.store(pack(chosen), Ordering::Relaxed);
}

fn preferences() -> Preferences {
    let packed = PREFERENCES.load(Ordering::Relaxed);
    Preferences {
        speed: packed as u8,
        tap: packed & TAP != 0,
        natural: packed & NATURAL != 0,
        ignore_while_typing: packed & IGNORE_WHILE_TYPING != 0,
    }
}

/// How many touchpads are in use.
pub fn count() -> u32 {
    IN_USE.load(Ordering::Relaxed)
}

/// What the log says about a pad: "5 fingers, 105 x 65 mm, one button".
pub fn abilities(map: &ContactMap, facts: &PadFacts) -> String {
    let fingers = match facts.most_fingers.unwrap_or(map.contacts.len() as u32) {
        1 => String::from("1 finger"),
        fingers => format!("{fingers} fingers"),
    };
    let millimetres = |hundredths: u32| (hundredths + 50) / 100;
    let size = map.size().map_or(String::new(), |(width, height)| format!(", {} x {} mm", millimetres(width), millimetres(height)));
    let buttons = match (facts.kind, map.buttons.iter().flatten().count()) {
        (PadKind::Whole, _) | (PadKind::Buttons, 1) => "one button",
        (PadKind::Buttons, 0) => "no buttons",
        (PadKind::Buttons, 2) => "two buttons",
        (PadKind::Buttons, _) => "three buttons",
    };
    format!("{fingers}{size}, {buttons}")
}

/// A touchpad that is in use.
pub struct Pad {
    reader: FrameReader,
    fingers: Box<Touchpad>,
    /// The buttons that are down.
    held: Buttons,
}

impl Pad {
    /// A pad that was told to say where the fingers are, and has said these things about itself.
    pub fn new(map: ContactMap, facts: &PadFacts) -> Self {
        let reader = FrameReader::new(map, facts.most_fingers);
        let fingers = Box::new(Touchpad::new(reader.size(), facts.kind, preferences()));
        IN_USE.fetch_add(1, Ordering::Relaxed);
        Self { reader, fingers, held: Buttons::NONE }
    }

    /// Takes a report, and does what the fingers mean.
    pub fn report(&mut self, report: &[u8]) {
        let Self { reader, fingers, held } = self;
        let (now, key) = (time::uptime_ms(), input::last_typed_ms());
        fingers.prefer(preferences());
        reader.report(report, &mut |frame| fingers.frame(frame, now, key, &mut |action| act(held, action)));
    }

    /// Time has passed: a click ends by that, and not by a report. Called by the system tick.
    pub fn tick(&mut self, now: u64) {
        let Self { fingers, held, .. } = self;
        fingers.tick(now, &mut |action| act(held, action));
    }

    /// Lets go of what is held down, for a pad that is not heard from any more.
    pub fn release_all(&mut self) {
        let Self { fingers, held, .. } = self;
        fingers.release_all(&mut |action| act(held, action));
    }
}

impl Drop for Pad {
    fn drop(&mut self) {
        IN_USE.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Puts what the fingers have done into the queue.
fn act(held: &mut Buttons, action: Action) {
    let mut packet = MousePacket::default();
    match action {
        Action::Move { dx, dy } => (packet.dx, packet.dy) = (dx, dy),
        Action::Wheel(steps) => packet.wheel = steps,
        // No window knows a wheel that turns to the side.
        Action::Pan(_) => return,
        Action::Press(button) => set(held, button, true),
        Action::Release(button) => set(held, button, false),
    }
    packet.buttons = *held;
    input::push(Event::Touchpad(packet));
}

fn set(held: &mut Buttons, button: u8, is_down: bool) {
    let button = Buttons::from_bits(button);
    for (held, named) in [(&mut held.left, button.left), (&mut held.right, button.right), (&mut held.middle, button.middle)] {
        if named {
            *held = is_down;
        }
    }
}
