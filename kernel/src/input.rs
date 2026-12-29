//! The input subsystem: one queue for everything the keyboard, the mouse and
//! what else there is report.
//!
//! The drivers put events in from their interrupt handlers; the desktop
//! takes them out and decides which window they belong to. Whatever hardware
//! the events come from (PS/2 or USB), nothing behind this queue has to know.
//!
//! What somebody types may be a password. So nothing of a key stays in the queue
//! once it was taken out: something else is written over it at once.

use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

pub use duffos_hid::Control;
use duffos_kcore::keyboard::{Key, KeyEvent, Keyboard, Modifiers, Special, led};
use duffos_kcore::mouse::{Buttons, MousePacket, PointerPacket, Turns};

#[cfg(feature = "test-mirror")]
use crate::gui::timing::Moment;
use crate::random;
use crate::sync::SpinLock;
use crate::task::{self, TaskId};
use crate::time;

/// Number of events the queue holds. Events that arrive while it is full are
/// dropped (and counted).
pub const CAPACITY: usize = 256;

/// Something the user did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A key was pressed or released.
    Key(KeyEvent),
    /// The mouse moved, its wheel turned or its buttons changed.
    Mouse(MousePacket),
    /// The same of a touchpad. How far the pointer goes for a finger is in it already, and so is
    /// which button is meant.
    Touchpad(MousePacket),
    /// The same of a tablet or a touch screen, which says where the pointer is
    /// and not how far it moved.
    Pointer(PointerPacket),
    /// A key that types nothing and is there for the whole computer: the volume,
    /// the brightness.
    Control(Control),
}

/// What stands in a place of the queue that no event is in. It is a key, so that
/// each part of a key that was there before has something else written over it.
const NOTHING: Event = Event::Key(KeyEvent {
    key: Key::Character('\0'),
    pressed: false,
    modifiers: Modifiers { shift: false, ctrl: false, alt: false },
    character: Some('\0'),
});

/// The lights of the keyboard that was used last, as the bits of [`led`].
static LIGHTS: AtomicU8 = AtomicU8::new(0);

/// Says which lights a keyboard is to have after a key. Called by its driver
/// before the key goes into the queue.
pub fn set_lights(lights: u8) {
    LIGHTS.store(lights, Ordering::Relaxed);
}

/// Whether Caps Lock is on, on the keyboard that was used last.
pub fn is_caps_lock_on() -> bool {
    LIGHTS.load(Ordering::Relaxed) & led::CAPS_LOCK != 0
}

/// When a key was last pressed with which somebody writes, and once more for each time it repeats;
/// zero before the first.
static TYPED: AtomicU64 = AtomicU64::new(0);

/// When somebody last typed, on whatever keyboard, by [`time::uptime_ms`].
pub fn last_typed_ms() -> Option<u64> {
    Some(TYPED.load(Ordering::Relaxed)).filter(|&typed| typed > 0)
}

impl Event {
    /// The buttons that are held down as of this event, if it is about them.
    fn buttons(&self) -> Option<Buttons> {
        match self {
            Event::Mouse(packet) | Event::Touchpad(packet) => Some(packet.buttons),
            Event::Pointer(packet) => Some(packet.buttons),
            Event::Key(_) | Event::Control(_) => None,
        }
    }
}

struct Queue {
    /// [`NOTHING`] where no event waits.
    events: [Event; CAPACITY],
    /// The tick at which each of them came.
    ticks: [u64; CAPACITY],
    /// How the movements went that were added up in each of them.
    turns: [Turns; CAPACITY],
    /// Test builds only: when that was, more exactly.
    #[cfg(feature = "test-mirror")]
    came: [Moment; CAPACITY],
    /// Index of the oldest event.
    head: usize,
    len: usize,
    /// The buttons of the mouse as of its newest report in the queue, or the
    /// last one taken out, and as of the one before that.
    buttons: Buttons,
    buttons_before: Buttons,
    /// The task to wake when an event arrives.
    consumer: Option<TaskId>,
    /// Whether events are taken at all; see [`start`] and [`stop`].
    accepting: bool,
    dropped: u64,
}

static QUEUE: SpinLock<Queue> = SpinLock::new(
    "input-queue",
    Queue {
        events: [NOTHING; CAPACITY],
        ticks: [0; CAPACITY],
        turns: [Turns::NONE; CAPACITY],
        #[cfg(feature = "test-mirror")]
        came: [Moment::NONE; CAPACITY],
        head: 0,
        len: 0,
        buttons: Buttons::NONE,
        buttons_before: Buttons::NONE,
        consumer: None,
        accepting: false,
        dropped: 0,
    },
);

impl Queue {
    /// The newest event, and what belongs to it if that is movement.
    fn newest(&mut self) -> Option<(&mut Event, &mut Turns)> {
        if self.len == 0 {
            return None;
        }
        let slot = (self.head + self.len - 1) % CAPACITY;
        Some((&mut self.events[slot], &mut self.turns[slot]))
    }

    /// Throws away whatever waits.
    fn clear(&mut self) {
        self.events = [NOTHING; CAPACITY];
        self.head = 0;
        self.len = 0;
    }
}

/// Starts taking events from the drivers. What they reported before is
/// not kept: nobody was there to act on it.
pub fn start() {
    let mut queue = QUEUE.lock();
    queue.clear();
    queue.buttons = Buttons::NONE;
    queue.buttons_before = Buttons::NONE;
    queue.accepting = true;
}

/// Stops taking events and throws away the ones that are still queued.
/// Returns how many events were dropped because the queue was full while
/// the subsystem ran.
pub fn stop() -> u64 {
    let mut queue = QUEUE.lock();
    queue.accepting = false;
    queue.clear();
    queue.consumer = None;
    queue.dropped
}

/// Names the task that takes the events out; it is woken whenever one
/// arrives.
pub fn set_consumer(consumer: Option<TaskId>) {
    QUEUE.lock().consumer = consumer;
}

/// Adds the event of the last key of a keyboard, if that was one for the whole computer.
/// Whoever asks a keyboard for its events calls this after it.
pub fn push_special(keyboard: &mut Keyboard) {
    if let Some(Special { usage, again }) = keyboard.take_special(time::uptime_ms())
        && let Some(control) = Control::of_key(usage).filter(|control| !again || control.repeats())
    {
        push(Event::Control(control));
    }
}

/// Adds an event. Called by the drivers, usually from an interrupt handler.
pub fn push(event: Event) {
    // When somebody presses a key is nothing a computer could know.
    random::stir(random::Event::Input);
    if let Event::Key(key) = &event
        && key.is_typing()
    {
        TYPED.store(time::uptime_ms(), Ordering::Relaxed);
    }
    #[cfg(feature = "test-mirror")]
    let came = Moment::now();
    let consumer = {
        let mut queue = QUEUE.lock();
        if !queue.accepting {
            return;
        }
        // Movement that nobody has looked at yet is added up instead of
        // queued, so that a fast mouse cannot fill the queue. How far it went
        // before it turned round is kept beside the sum: at the edge of the
        // screen that makes a difference.
        let before = queue.buttons_before;
        let merged = match (queue.newest(), &event) {
            (Some((Event::Mouse(last), turns)), Event::Mouse(new)) => last.add(turns, new, before),
            (Some((Event::Touchpad(last), turns)), Event::Touchpad(new)) => last.add(turns, new, before),
            (Some((Event::Pointer(last), _)), Event::Pointer(new)) => last.follow(new, before),
            _ => false,
        };
        if !merged {
            if queue.len == CAPACITY {
                queue.dropped += 1;
                return;
            }
            let slot = (queue.head + queue.len) % CAPACITY;
            queue.events[slot] = event;
            queue.ticks[slot] = time::ticks();
            queue.turns[slot] = Turns::NONE;
            #[cfg(feature = "test-mirror")]
            {
                queue.came[slot] = came;
            }
            queue.len += 1;
            if let Some(buttons) = event.buttons() {
                queue.buttons_before = queue.buttons;
                queue.buttons = buttons;
            }
        }
        queue.consumer
    };
    if let Some(consumer) = consumer {
        task::wake(consumer);
    }
}

/// Takes the oldest event out of the queue, with the tick at which it came: whoever takes it
/// may have been busy since. For a mouse and a touchpad there is with it how the movements went
/// that were added up in it.
pub fn pop() -> Option<(Event, u64, Turns)> {
    let mut queue = QUEUE.lock();
    if queue.len == 0 {
        return None;
    }
    let head = queue.head;
    let event = core::mem::replace(&mut queue.events[head], NOTHING);
    let (came, turns) = (queue.ticks[head], queue.turns[head]);
    #[cfg(feature = "test-mirror")]
    crate::gui::timing::looks_at(queue.came[head]);
    queue.head = (head + 1) % CAPACITY;
    queue.len -= 1;
    Some((event, came, turns))
}

