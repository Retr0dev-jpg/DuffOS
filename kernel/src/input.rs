//! The input subsystem: one queue for everything the keyboard, the mouse and
//! what else there is report.
//!
//! The drivers put events in from their interrupt handlers; the desktop
//! takes them out and decides which window they belong to. Whatever hardware
//! the events come from (PS/2 or USB), nothing behind this queue has to know.

pub use duffos_hid::Control;
use duffos_kcore::keyboard::KeyEvent;
use duffos_kcore::mouse::{Buttons, MousePacket, PointerPacket};

use crate::random;
use crate::sync::SpinLock;
use crate::task::{self, TaskId};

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
    /// The same of a tablet or a touch screen, which says where the pointer is
    /// and not how far it moved.
    Pointer(PointerPacket),
    /// A key that types nothing and is there for the whole computer: the volume,
    /// the brightness.
    Control(Control),
}

impl Event {
    /// The buttons that are held down as of this event, if it is about them.
    fn buttons(&self) -> Option<Buttons> {
        match self {
            Event::Mouse(packet) => Some(packet.buttons),
            Event::Pointer(packet) => Some(packet.buttons),
            Event::Key(_) | Event::Control(_) => None,
        }
    }
}

struct Queue {
    events: [Option<Event>; CAPACITY],
    /// Test builds only: when each of them came.
    #[cfg(feature = "test-mirror")]
    came: [u64; CAPACITY],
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
        events: [None; CAPACITY],
        #[cfg(feature = "test-mirror")]
        came: [0; CAPACITY],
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
    fn newest(&mut self) -> Option<&mut Event> {
        if self.len == 0 {
            return None;
        }
        self.events[(self.head + self.len - 1) % CAPACITY].as_mut()
    }
}

/// Starts taking events from the drivers. What they reported before is
/// not kept: nobody was there to act on it.
pub fn start() {
    let mut queue = QUEUE.lock();
    queue.head = 0;
    queue.len = 0;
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
    queue.head = 0;
    queue.len = 0;
    queue.consumer = None;
    queue.dropped
}

/// Names the task that takes the events out; it is woken whenever one
/// arrives.
pub fn set_consumer(consumer: Option<TaskId>) {
    QUEUE.lock().consumer = consumer;
}

/// Adds an event. Called by the drivers, usually from an interrupt handler.
pub fn push(event: Event) {
    // When somebody presses a key is nothing a computer could know.
    random::stir(random::Event::Input);
    let consumer = {
        let mut queue = QUEUE.lock();
        if !queue.accepting {
            return;
        }
        // Movement that nobody has looked at yet is added up instead of
        // queued, so that a fast mouse cannot fill the queue.
        let before = queue.buttons_before;
        let merged = match (queue.newest(), &event) {
            (Some(Event::Mouse(last)), Event::Mouse(new)) => last.add(new, before),
            (Some(Event::Pointer(last)), Event::Pointer(new)) => last.follow(new, before),
            _ => false,
        };
        if !merged {
            if queue.len == CAPACITY {
                queue.dropped += 1;
                return;
            }
            let slot = (queue.head + queue.len) % CAPACITY;
            queue.events[slot] = Some(event);
            #[cfg(feature = "test-mirror")]
            {
                queue.came[slot] = crate::gui::timing::now();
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

/// Takes the oldest event out of the queue.
pub fn pop() -> Option<Event> {
    let mut queue = QUEUE.lock();
    if queue.len == 0 {
        return None;
    }
    let head = queue.head;
    let event = queue.events[head].take();
    #[cfg(feature = "test-mirror")]
    crate::gui::timing::looks_at(queue.came[head]);
    queue.head = (head + 1) % CAPACITY;
    queue.len -= 1;
    event
}

