//! Windows.
//!
//! A window is a rectangle of pixels (its *client area*) that belongs to one
//! program, plus a queue of the things the user did to it. The program draws
//! into the client area whenever it likes and tells the desktop which part
//! changed; the desktop puts a frame and a title bar around the client area
//! and copies everything to the screen. Where the window is on the screen,
//! and whether it is in front, is the desktop's business alone.

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_kcore::keyboard::KeyEvent;

use super::canvas::{Canvas, Rect};
use super::desktop;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskId};
use crate::time;

/// Events that are queued for a window at most; further ones are dropped.
const MAX_EVENTS: usize = 64;

/// Something that happened to a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowEvent {
    /// A key was pressed (or is repeating) while the window had the focus.
    Key(KeyEvent),
    /// The left mouse button was pressed inside the client area.
    MouseDown {
        /// Position relative to the top-left corner of the client area.
        x: i32,
        y: i32,
        /// Whether this is the second press of a double click.
        double: bool,
    },
    /// The mouse wheel was turned over the window. Positive numbers scroll
    /// down (towards the end of the contents).
    Wheel(i32),
    /// The system is shutting down: the program has to end.
    Close,
}

/// The pixels of a client area.
pub struct Surface {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    /// The part that changed since the desktop last copied it to the screen.
    dirty: Rect,
}

impl Surface {
    /// A canvas for drawing on the whole client area.
    pub fn canvas(&mut self) -> Canvas<'_> {
        Canvas::from_slice(&mut self.pixels, self.width, self.height, self.width)
    }

    /// Takes note that `rect` has to be copied to the screen.
    pub fn mark_dirty(&mut self, rect: Rect) {
        let bounds = Rect::new(0, 0, self.width as i32, self.height as i32);
        self.dirty = self.dirty.union(&rect.intersect(&bounds));
    }

    /// Returns the part that has to be copied to the screen and forgets it.
    pub fn take_dirty(&mut self) -> Rect {
        core::mem::take(&mut self.dirty)
    }
}

struct Inbox {
    events: VecDeque<WindowEvent>,
    /// The task that waits for the events.
    owner: Option<TaskId>,
}

/// A window. Shared between the program that owns it and the desktop.
pub struct Window {
    title: &'static str,
    width: usize,
    height: usize,
    surface: Mutex<Surface>,
    inbox: SpinLock<Inbox>,
}

impl Window {
    /// Creates a window whose client area is `width` by `height` pixels,
    /// filled with `background` (a native pixel value). Returns `None` if
    /// there is not enough memory for the pixels.
    pub fn new(title: &'static str, width: usize, height: usize, background: u32) -> Option<Arc<Self>> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(width.checked_mul(height)?).ok()?;
        pixels.resize(width * height, background);
        Some(Arc::new(Self {
            title,
            width,
            height,
            surface: Mutex::new(
                "window-surface",
                Surface {
                    pixels,
                    width,
                    height,
                    dirty: Rect::new(0, 0, width as i32, height as i32),
                },
            ),
            inbox: SpinLock::new(
                "window-inbox",
                Inbox {
                    // Never grows beyond this, so adding an event does not
                    // allocate while the lock masks interrupts.
                    events: VecDeque::with_capacity(MAX_EVENTS),
                    owner: None,
                },
            ),
        }))
    }

    /// The text in the title bar.
    pub fn title(&self) -> &'static str {
        self.title
    }

    /// Width of the client area in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height of the client area in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Lets the program draw. `paint` returns the rectangle it changed,
    /// which the desktop then brings to the screen.
    pub fn draw(&self, paint: impl FnOnce(&mut Canvas<'_>) -> Rect) {
        let changed = {
            let mut surface = self.surface.lock();
            let changed = paint(&mut surface.canvas());
            surface.mark_dirty(changed);
            changed
        };
        if !changed.is_empty() {
            desktop::request_redraw();
        }
    }

    /// Gives the desktop access to the pixels.
    pub(super) fn with_surface<R>(&self, f: impl FnOnce(&mut Surface) -> R) -> R {
        f(&mut self.surface.lock())
    }

    /// Queues an event for the program and wakes it. Called by the desktop.
    pub fn send(&self, event: WindowEvent) {
        let owner = {
            let mut inbox = self.inbox.lock();
            if inbox.events.len() >= MAX_EVENTS {
                // The program is not keeping up, and what it was sent is
                // lost. Two things it must not miss, though: the request to
                // end, and Ctrl+C, which is the way to stop whatever keeps
                // it busy. Those take the place of the newest event that is
                // not a request to end itself.
                let urgent = match &event {
                    WindowEvent::Close => true,
                    WindowEvent::Key(key) => key.is_ctrl('c'),
                    _ => false,
                };
                let replaced = inbox.events.iter().rposition(|queued| *queued != WindowEvent::Close);
                match replaced {
                    Some(index) if urgent => {
                        inbox.events.remove(index);
                    }
                    _ => return,
                }
            }
            inbox.events.push_back(event);
            inbox.owner
        };
        if let Some(owner) = owner {
            task::wake(owner);
        }
    }

    /// Waits for the next event. The calling task becomes the one that is
    /// woken when events arrive.
    pub fn next_event(&self) -> WindowEvent {
        loop {
            {
                let mut inbox = self.inbox.lock();
                if let Some(event) = inbox.events.pop_front() {
                    return event;
                }
                inbox.owner = Some(task::current());
            }
            task::wait();
        }
    }

    /// Waits for the next event like [`Self::next_event`], but not longer
    /// than `timeout_ms` milliseconds.
    pub fn next_event_timeout(&self, timeout_ms: u64) -> Option<WindowEvent> {
        let end = time::ticks().saturating_add(timeout_ms.div_ceil(time::MS_PER_TICK));
        loop {
            {
                let mut inbox = self.inbox.lock();
                if let Some(event) = inbox.events.pop_front() {
                    return Some(event);
                }
                inbox.owner = Some(task::current());
            }
            let now = time::ticks();
            if now >= end {
                return None;
            }
            task::wait_timeout((end - now) * time::MS_PER_TICK);
        }
    }

    /// Looks through the queued events for a request to stop what the
    /// program is doing: Ctrl+C, or the request to end altogether.
    ///
    /// Ctrl+C is taken out of the queue together with everything typed
    /// before it; a request to end stays, so that the program finds it when
    /// it next asks for an event.
    pub fn take_interrupt(&self) -> bool {
        let mut inbox = self.inbox.lock();
        let ctrl_c = inbox
            .events
            .iter()
            .rposition(|event| matches!(event, WindowEvent::Key(key) if key.is_ctrl('c')));
        if let Some(index) = ctrl_c {
            inbox.events.drain(..=index);
        }
        ctrl_c.is_some() || inbox.events.contains(&WindowEvent::Close)
    }
}
