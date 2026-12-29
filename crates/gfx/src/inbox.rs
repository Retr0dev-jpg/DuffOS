//! What has happened to a window and has not been taken by its program yet.
//!
//! The desktop adds events at one end, and the program takes them from the
//! other. A program that does not keep up loses some of what the user did,
//! but nothing it cannot do without: that it is to end, that its window has
//! another size, how something ended that it was told the beginning of.
//!
//! A program can have several windows, each with a queue of its own. So that
//! it can still take things in the order in which they happened, every event
//! has a number that grows with each one, whichever window it is for.

use alloc::collections::VecDeque;
use alloc::string::String;

use duffos_abi::window::MAX_POSTED;

use crate::window::WindowEvent;

/// Events that wait at most; further ones are dropped. The values that the
/// threads of the program have posted have room of their own
/// ([`MAX_POSTED`]): neither side can fill the room of the other.
pub const MAX_EVENTS: usize = 64;

/// The events of one window that wait for its program.
pub struct Queue {
    /// Each with its number.
    events: VecDeque<(u64, WindowEvent)>,
}

/// Whether an event is one of those that a full queue does not lose, and
/// that are not given up for another one there.
fn never_lost(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::Close
            | WindowEvent::CloseRequest
            | WindowEvent::Resized
            | WindowEvent::Menu(_)
            | WindowEvent::DragLeave
            | WindowEvent::Drop { .. }
            | WindowEvent::DragEnd { .. }
            | WindowEvent::Again
            | WindowEvent::Appearance
            | WindowEvent::Posted(_)
    )
}

fn is_posted(event: &WindowEvent) -> bool {
    matches!(event, WindowEvent::Posted(_))
}

/// Ctrl+C, which asks a program to stop what it is doing.
fn is_interrupt(event: &WindowEvent) -> bool {
    matches!(event, WindowEvent::Key(key) if key.is_ctrl('c'))
}

/// A request to end the program, or to close its window.
fn is_end(event: &WindowEvent) -> bool {
    matches!(event, WindowEvent::Close | WindowEvent::CloseRequest)
}

impl Queue {
    /// An empty queue. It has room for everything it will ever hold, so that
    /// adding something takes no memory.
    pub fn new() -> Self {
        Self { events: VecDeque::with_capacity(MAX_EVENTS + MAX_POSTED) }
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Adds something that has happened, with the next `number`. Returns
    /// whether it stands in the queue now as an event of its own. It does not
    /// if it was dropped, or if one that waits says the same.
    pub fn add(&mut self, number: u64, event: WindowEvent) -> bool {
        // Only the newest position of the pointer matters, and one note
        // about a new size, or another look, is as good as several.
        match event {
            // The same goes for where something is carried over the window.
            WindowEvent::MouseMove { .. } | WindowEvent::DragOver { .. } => {
                if let Some((_, last)) = self.events.back_mut()
                    && core::mem::discriminant(last) == core::mem::discriminant(&event)
                {
                    *last = event;
                    return false;
                }
            }
            WindowEvent::Resized | WindowEvent::Appearance if self.events.iter().any(|(_, queued)| *queued == event) => {
                return false;
            }
            _ => {}
        }
        let posted = self.events.iter().filter(|(_, queued)| is_posted(queued)).count();
        if is_posted(&event) {
            if posted >= MAX_POSTED {
                return false;
            }
        } else if self.events.len() - posted >= MAX_EVENTS {
            // The program is not keeping up, and what it was sent is
            // lost. A few things it must not miss, though: the requests
            // to end, a new size, another look, how a drag went on that
            // it was told the beginning of, and Ctrl+C, which is the way
            // to stop whatever keeps it busy. Those take the place of
            // the newest event that can be done without.
            let urgent = never_lost(&event) || is_interrupt(&event);
            match self.events.iter().rposition(|(_, queued)| !never_lost(queued)) {
                Some(index) if urgent => {
                    self.events.remove(index);
                }
                _ => return false,
            }
        }
        self.events.push_back((number, event));
        true
    }

    /// The number of the event that has waited for the longest time.
    pub fn oldest(&self) -> Option<u64> {
        self.events.front().map(|(number, _)| *number)
    }

    /// Takes that event out of the queue.
    pub fn take(&mut self) -> Option<WindowEvent> {
        self.events.pop_front().map(|(_, event)| event)
    }

    /// Looks for a request to stop what the program is doing: Ctrl+C, or a
    /// request to end.
    ///
    /// Ctrl+C is taken out of the queue together with everything typed
    /// before it; a request to end stays, so that the program finds it when
    /// it next asks for an event. So does everything else that is not lost
    /// otherwise: a new size or a posted value is not something typed.
    pub fn take_interrupt(&mut self) -> bool {
        let Some(at) = self.events.iter().rposition(|(_, event)| is_interrupt(event)) else {
            return self.events.iter().any(|(_, event)| is_end(event));
        };
        let mut behind = at + 1;
        self.events.retain(|(_, event)| {
            let is_before = behind > 0;
            behind = behind.saturating_sub(1);
            !is_before || never_lost(event)
        });
        true
    }

    /// Whether [`Queue::take_interrupt`] would say yes. Takes nothing out of
    /// the queue.
    pub fn wants_interrupt(&self) -> bool {
        self.events.iter().any(|(_, event)| is_end(event) || is_interrupt(event))
    }
}

impl Default for Queue {
    fn default() -> Self {
        Self::new()
    }
}

/// What a program with a single window was to open when it was started again while that was there:
/// one text for each event [`WindowEvent::Again`], in the order in which it was asked for. Somebody who
/// opens three files at once wants all three.
#[derive(Default)]
pub struct Wishes {
    texts: VecDeque<String>,
}

impl Wishes {
    /// So many are kept: more than the File Explorer opens at once.
    pub const MOST: usize = 16;

    /// Keeps one more. If the program takes none of them the oldest is given up.
    pub fn add(&mut self, text: String) {
        if self.texts.len() == Self::MOST {
            self.texts.pop_front();
        }
        self.texts.push_back(text);
    }

    /// Forgets the one that was added last: the program cannot be told of it.
    pub fn take_back(&mut self) {
        self.texts.pop_back();
    }

    /// The oldest one.
    pub fn first(&self) -> Option<&String> {
        self.texts.front()
    }

    /// The program has taken the oldest one.
    pub fn taken(&mut self) {
        self.texts.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};

    use super::*;

    fn typed(character: char) -> WindowEvent {
        WindowEvent::Key(KeyEvent {
            key: Key::Character(character),
            pressed: true,
            modifiers: Modifiers::default(),
            character: Some(character),
        })
    }

    fn ctrl_c() -> WindowEvent {
        WindowEvent::Key(KeyEvent {
            key: Key::Character('c'),
            pressed: true,
            modifiers: Modifiers { ctrl: true, ..Modifiers::default() },
            character: None,
        })
    }

    /// A queue with these events, numbered from one.
    fn with(events: &[WindowEvent]) -> Queue {
        let mut queue = Queue::new();
        for (number, event) in (1..).zip(events) {
            assert!(queue.add(number, *event), "{event:?}");
        }
        queue
    }

    fn all(mut queue: Queue) -> Vec<WindowEvent> {
        core::iter::from_fn(|| queue.take()).collect()
    }

    #[test]
    fn every_wish_is_kept_in_its_order() {
        let mut wishes = Wishes::default();
        assert_eq!(wishes.first(), None);
        for number in 0..3 {
            wishes.add(alloc::format!("/{number}.duff"));
        }
        for number in 0..3 {
            let wanted = alloc::format!("/{number}.duff");
            // To look is not to take.
            assert_eq!((wishes.first(), wishes.first()), (Some(&wanted), Some(&wanted)));
            wishes.taken();
        }
        assert_eq!(wishes.first(), None);
        // One that the program cannot be told of does not shift the others.
        wishes.add(String::from("told"));
        wishes.add(String::from("not told"));
        wishes.take_back();
        assert_eq!(wishes.first().map(String::as_str), Some("told"));
        wishes.taken();
        assert_eq!(wishes.first(), None);
        // A program that never asks does not get more and more of them.
        for number in 0..1000 {
            wishes.add(alloc::format!("{number}"));
        }
        let kept: Vec<String> = core::iter::from_fn(|| {
            let first = wishes.first().cloned();
            wishes.taken();
            first
        })
        .collect();
        assert_eq!((kept.len(), kept[0].as_str(), kept[Wishes::MOST - 1].as_str()), (Wishes::MOST, "984", "999"));
    }

    #[test]
    fn events_come_out_in_the_order_they_went_in() {
        let mut queue = with(&[typed('a'), WindowEvent::Focus(true), WindowEvent::Posted(7)]);
        assert_eq!(queue.oldest(), Some(1));
        assert_eq!(queue.take(), Some(typed('a')));
        assert_eq!(queue.oldest(), Some(2));
        assert_eq!(all(queue), [WindowEvent::Focus(true), WindowEvent::Posted(7)]);
        assert_eq!(Queue::new().oldest(), None);
    }

    #[test]
    fn only_the_newest_position_waits_and_one_note_is_enough() {
        let mut queue = with(&[WindowEvent::Resized, WindowEvent::MouseMove { x: 1, y: 1 }]);
        assert!(!queue.add(3, WindowEvent::MouseMove { x: 2, y: 2 }));
        assert!(!queue.add(4, WindowEvent::Resized));
        // Behind something else the pointer is told of again.
        assert!(queue.add(5, typed('a')));
        assert!(queue.add(6, WindowEvent::MouseMove { x: 3, y: 3 }));
        let over = |x| WindowEvent::DragOver { x, y: 0, modifiers: Modifiers::default(), own: false };
        assert!(queue.add(7, over(1)));
        assert!(!queue.add(8, over(2)));
        // Two values are two, even if they are the same.
        assert!(queue.add(9, WindowEvent::Posted(1)));
        assert!(queue.add(10, WindowEvent::Posted(1)));
        assert_eq!(
            all(queue),
            [
                WindowEvent::Resized,
                WindowEvent::MouseMove { x: 2, y: 2 },
                typed('a'),
                WindowEvent::MouseMove { x: 3, y: 3 },
                over(2),
                WindowEvent::Posted(1),
                WindowEvent::Posted(1),
            ]
        );
    }

    #[test]
    fn a_full_queue_loses_what_can_be_done_without() {
        let mut queue = with(&[typed('a'); MAX_EVENTS]);
        assert!(!queue.add(100, typed('b')));
        assert!(queue.add(101, WindowEvent::CloseRequest));
        assert!(queue.add(102, ctrl_c()));
        let events = all(queue);
        assert_eq!(events.len(), MAX_EVENTS);
        assert_eq!(events[MAX_EVENTS - 2..], [WindowEvent::CloseRequest, ctrl_c()]);

        // Of nothing but such things not one makes room for another.
        let mut queue = with(&[WindowEvent::CloseRequest; MAX_EVENTS]);
        assert!(!queue.add(100, WindowEvent::Close));
        assert_eq!(all(queue).len(), MAX_EVENTS);
    }

    #[test]
    fn what_the_threads_post_and_what_the_user_does_have_room_of_their_own() {
        let mut queue = Queue::new();
        let room = queue.events.capacity();
        for value in 0..MAX_POSTED as u64 {
            assert!(queue.add(value, WindowEvent::Posted(value)));
        }
        assert!(!queue.add(100, WindowEvent::Posted(100)), "one more than there is room for");
        for number in 0..MAX_EVENTS as u64 {
            assert!(queue.add(200 + number, typed('a')));
        }
        assert!(!queue.add(300, typed('b')));
        // The request to end takes the place of a key, and not of a value.
        assert!(queue.add(301, WindowEvent::Close));
        assert_eq!(queue.events.capacity(), room, "the queue has grown");
        assert_eq!(queue.take(), Some(WindowEvent::Posted(0)));
        assert!(queue.add(302, WindowEvent::Posted(100)));
        assert!(!queue.add(303, typed('b')));
        let events = all(queue);
        assert_eq!(events.iter().filter(|event| is_posted(event)).count(), MAX_POSTED);
        assert!(events.contains(&WindowEvent::Close));
    }

    #[test]
    fn ctrl_c_goes_with_what_was_typed_before_it() {
        let mut queue = with(&[
            typed('a'),
            WindowEvent::Resized,
            WindowEvent::Posted(5),
            WindowEvent::CloseRequest,
            WindowEvent::MouseLeave,
            ctrl_c(),
            typed('b'),
            WindowEvent::MouseLeave,
        ]);
        assert!(queue.wants_interrupt());
        assert!(queue.take_interrupt());
        // The request to end is still there, and asks again.
        assert!(queue.wants_interrupt() && queue.take_interrupt());
        assert_eq!(queue.oldest(), Some(2));
        assert_eq!(
            all(queue),
            [
                WindowEvent::Resized,
                WindowEvent::Posted(5),
                WindowEvent::CloseRequest,
                typed('b'),
                WindowEvent::MouseLeave,
            ]
        );

        let mut queue = with(&[typed('c'), WindowEvent::Focus(false), WindowEvent::Posted(1)]);
        assert!(!queue.wants_interrupt() && !queue.take_interrupt());
        assert_eq!(all(queue).len(), 3);
        // Of two the later one counts.
        let mut queue = with(&[ctrl_c(), typed('a'), ctrl_c()]);
        assert!(queue.take_interrupt());
        assert!(queue.is_empty());
    }
}
