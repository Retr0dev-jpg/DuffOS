//! Windows.
//!
//! A window is a rectangle of pixels (its *client area*) that belongs to one
//! program, plus a queue of the things the user did to it. The program draws
//! into the client area whenever it likes and tells the desktop which part
//! changed; the desktop puts a frame and a title bar around the client area
//! and copies everything to the screen. Where the window is on the screen,
//! how large it is, and whether it is in front, is the desktop's business:
//! the program is told when its client area has a new size and draws it
//! again.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use duffos_kcore::keyboard::{KeyEvent, Modifiers};

use super::canvas::{Canvas, Rect};
use super::desktop;
use super::icons::Icon;
use super::menu::MenuItem;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskId};
use crate::time;

/// Events that are queued for a window at most; further ones are dropped.
const MAX_EVENTS: usize = 64;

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
    /// The client area has a new size; see [`Window::size`].
    Resized,
    /// The window came to the front (`true`) or another one did.
    Focus(bool),
    /// The menu the program asked for with [`Window::popup_menu`] is gone:
    /// the user chose the item with this number, or none.
    Menu(Option<u16>),
    /// The user wants the window closed. The program ends, unless it has
    /// something to ask first.
    CloseRequest,
    /// The program has to end now.
    Close,
}

/// The shape of the pointer over a client area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    /// The bar that marks a place in text.
    Text,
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

    /// A small picture of the client area: `height` rows of `width` pixels.
    /// Each of its pixels is the mean of up to sixteen of the pixels it
    /// stands for. Empty if there is nothing to show, or no memory for it.
    pub(super) fn shrunk(&self, width: usize, height: usize) -> Vec<u32> {
        let mut picture = Vec::new();
        if self.width == 0
            || self.height == 0
            || width == 0
            || height == 0
            || picture.try_reserve_exact(width * height).is_err()
        {
            return picture;
        }
        for y in 0..height {
            let top = y * self.height / height;
            let bottom = ((y + 1) * self.height / height).clamp(top + 1, self.height);
            let step_y = (bottom - top).div_ceil(4);
            for x in 0..width {
                let left = x * self.width / width;
                let right = ((x + 1) * self.width / width).clamp(left + 1, self.width);
                let step_x = (right - left).div_ceil(4);
                // The four bytes of a pixel, each on its own: that is right
                // for every way of laying out a pixel in whole bytes.
                let (mut sums, mut count) = ([0u32; 4], 0u32);
                for row in (top..bottom).step_by(step_y) {
                    let start = row * self.width;
                    for pixel in self.pixels[start + left..start + right].iter().step_by(step_x) {
                        for (byte, sum) in sums.iter_mut().enumerate() {
                            *sum += (pixel >> (8 * byte)) & 0xFF;
                        }
                        count += 1;
                    }
                }
                let mean = sums
                    .iter()
                    .enumerate()
                    .fold(0, |pixel, (byte, sum)| pixel | ((sum / count) << (8 * byte)));
                picture.push(mean);
            }
        }
        picture
    }
}

struct Inbox {
    events: VecDeque<WindowEvent>,
    /// The task that waits for the events.
    owner: Option<TaskId>,
    /// The tick at which the program last took an event, or at which the
    /// first of the queued events arrived, whichever is later: since then
    /// the program has had something to do and has not come for it.
    idle_since: u64,
}

impl Inbox {
    /// The program has come for its events.
    fn taken(&mut self) {
        self.idle_since = time::ticks();
    }
}

/// Nobody has asked the program to close its window.
const CLOSE_IDLE: u8 = 0;
/// The program was asked and has not reacted yet.
const CLOSE_ASKED: u8 = 1;
/// The program is asking the user what to do with unsaved work.
const CLOSE_PROMPTING: u8 = 2;
/// The user decided to keep the window open.
const CLOSE_DECLINED: u8 = 3;

/// What became of a request to close a window; see [`Window::close_answer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseAnswer {
    /// The program has not reacted yet.
    Pending,
    /// The program is asking the user about unsaved work.
    Prompting,
    /// The user wants to keep the window.
    Declined,
}

/// Gives every window a number of its own, counted from 1.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// A window. Shared between the program that owns it and the desktop.
pub struct Window {
    id: u32,
    icon: Icon,
    /// Colour of the client area where the program has not drawn yet.
    background: u32,
    /// The smallest client area the program can work with.
    min_size: (usize, usize),
    title: Mutex<String>,
    /// Counts the changes of the title, so that the desktop notices them.
    title_version: AtomicU32,
    surface: Mutex<Surface>,
    inbox: SpinLock<Inbox>,
    /// The program holds work that is not saved.
    unsaved: AtomicBool,
    close: AtomicU8,
    cursor: AtomicU8,
}

impl Window {
    /// Creates a window whose client area is `width` by `height` pixels,
    /// filled with `background` (a native pixel value). Returns `None` if
    /// there is not enough memory for the pixels.
    pub fn new(
        title: &str,
        icon: Icon,
        (width, height): (usize, usize),
        min_size: (usize, usize),
        background: u32,
    ) -> Option<Arc<Self>> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(width.checked_mul(height)?).ok()?;
        pixels.resize(width * height, background);
        Some(Arc::new(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            icon,
            background,
            min_size,
            title: Mutex::new("window-title", String::from(title)),
            title_version: AtomicU32::new(0),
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
                    idle_since: 0,
                },
            ),
            unsaved: AtomicBool::new(false),
            close: AtomicU8::new(CLOSE_IDLE),
            cursor: AtomicU8::new(0),
        }))
    }

    /// The number of the window, which no other window ever had.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The picture that stands for the window in its title bar and on the
    /// taskbar.
    pub fn icon(&self) -> Icon {
        self.icon
    }

    /// The smallest client area the program can work with.
    pub fn min_size(&self) -> (usize, usize) {
        self.min_size
    }

    /// The text in the title bar.
    pub fn title(&self) -> String {
        self.title.lock().clone()
    }

    /// Changes the text in the title bar.
    pub fn set_title(&self, title: &str) {
        {
            let mut current = self.title.lock();
            if *current == title {
                return;
            }
            *current = String::from(title);
        }
        self.title_version.fetch_add(1, Ordering::Release);
        desktop::request_redraw();
    }

    /// A number that changes whenever the title does.
    pub(super) fn title_version(&self) -> u32 {
        self.title_version.load(Ordering::Acquire)
    }

    /// Size of the client area in pixels: width and height.
    pub fn size(&self) -> (usize, usize) {
        let surface = self.surface.lock();
        (surface.width, surface.height)
    }

    /// Says whether the program holds work that would be lost if it ended.
    pub fn set_unsaved(&self, unsaved: bool) {
        self.unsaved.store(unsaved, Ordering::Release);
    }

    /// Whether the program holds work that would be lost if it ended.
    pub fn has_unsaved(&self) -> bool {
        self.unsaved.load(Ordering::Acquire)
    }

    /// Sets the shape of the pointer while it is over the client area.
    pub fn set_cursor(&self, cursor: Cursor) {
        let value = match cursor {
            Cursor::Arrow => 0,
            Cursor::Text => 1,
        };
        if self.cursor.swap(value, Ordering::AcqRel) != value {
            desktop::request_redraw();
        }
    }

    /// The shape of the pointer over the client area.
    pub(super) fn cursor(&self) -> Cursor {
        match self.cursor.load(Ordering::Acquire) {
            1 => Cursor::Text,
            _ => Cursor::Arrow,
        }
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

    /// Gives the client area a new size and tells the program. What the
    /// window showed stays in the top-left corner; new room is filled with
    /// the background until the program has drawn again. Returns `false`,
    /// and leaves the window as it is, if there is no memory for it.
    pub(super) fn resize(&self, width: usize, height: usize) -> bool {
        {
            let mut surface = self.surface.lock();
            if (surface.width, surface.height) == (width, height) {
                return true;
            }
            let Some(count) = width.checked_mul(height) else {
                return false;
            };
            let mut pixels = Vec::new();
            if pixels.try_reserve_exact(count).is_err() {
                return false;
            }
            pixels.resize(count, self.background);
            let kept_width = surface.width.min(width);
            for row in 0..surface.height.min(height) {
                pixels[row * width..row * width + kept_width]
                    .copy_from_slice(&surface.pixels[row * surface.width..row * surface.width + kept_width]);
            }
            surface.pixels = pixels;
            surface.width = width;
            surface.height = height;
            surface.dirty = Rect::new(0, 0, width as i32, height as i32);
        }
        self.send(WindowEvent::Resized);
        true
    }

    /// Asks the desktop to show a menu with its top-left corner at `(x, y)`
    /// of the client area. The answer arrives as [`WindowEvent::Menu`].
    pub fn popup_menu(&self, x: i32, y: i32, items: Vec<MenuItem>) {
        desktop::post(desktop::Command::Menu {
            window: self.id,
            x,
            y,
            items,
        });
    }

    /// Asks the program to close the window, the way the close button does.
    pub fn request_close(&self) {
        // A program that is already asking the user is not asked again.
        if self.close.load(Ordering::Acquire) != CLOSE_PROMPTING {
            self.close.store(CLOSE_ASKED, Ordering::Release);
            self.send(WindowEvent::CloseRequest);
        }
    }

    /// The program tells that it is asking the user what to do with unsaved
    /// work before it closes.
    pub fn close_prompting(&self) {
        self.close.store(CLOSE_PROMPTING, Ordering::Release);
    }

    /// The program tells that the user decided to keep the window open.
    pub fn close_declined(&self) {
        self.close.store(CLOSE_DECLINED, Ordering::Release);
        task::wake(TaskId::KERNEL);
    }

    /// What became of the last [`Self::request_close`]. A program that
    /// agrees simply ends, so there is no answer for that.
    pub fn close_answer(&self) -> CloseAnswer {
        match self.close.load(Ordering::Acquire) {
            CLOSE_PROMPTING => CloseAnswer::Prompting,
            CLOSE_DECLINED => CloseAnswer::Declined,
            _ => CloseAnswer::Pending,
        }
    }

    /// Forgets the answer to the last request to close.
    pub fn close_reset(&self) {
        self.close.store(CLOSE_IDLE, Ordering::Release);
    }

    /// Queues an event for the program and wakes it. Called by the desktop.
    pub fn send(&self, event: WindowEvent) {
        let owner = {
            let mut inbox = self.inbox.lock();
            // Only the newest position of the pointer matters, and one note
            // about a new size is as good as several.
            match event {
                WindowEvent::MouseMove { .. } => {
                    if let Some(last @ WindowEvent::MouseMove { .. }) = inbox.events.back_mut() {
                        *last = event;
                        return;
                    }
                }
                WindowEvent::Resized if inbox.events.contains(&WindowEvent::Resized) => return,
                _ => {}
            }
            if inbox.events.len() >= MAX_EVENTS {
                // The program is not keeping up, and what it was sent is
                // lost. A few things it must not miss, though: the requests
                // to end, a new size, and Ctrl+C, which is the way to stop
                // whatever keeps it busy. Those take the place of the newest
                // event that can be done without.
                let urgent = match &event {
                    WindowEvent::Close | WindowEvent::CloseRequest | WindowEvent::Resized | WindowEvent::Menu(_) => {
                        true
                    }
                    WindowEvent::Key(key) => key.is_ctrl('c'),
                    _ => false,
                };
                let replaced = inbox.events.iter().rposition(|queued| {
                    !matches!(
                        queued,
                        WindowEvent::Close | WindowEvent::CloseRequest | WindowEvent::Resized | WindowEvent::Menu(_)
                    )
                });
                match replaced {
                    Some(index) if urgent => {
                        inbox.events.remove(index);
                    }
                    _ => return,
                }
            }
            if inbox.events.is_empty() {
                inbox.idle_since = time::ticks();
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
                inbox.taken();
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
                inbox.taken();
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

    /// Puts an event back, so that it is the next one the program gets. For
    /// a part of the program that came across an event which is for the
    /// program as a whole, such as the request to end.
    pub fn unread(&self, event: WindowEvent) {
        let mut inbox = self.inbox.lock();
        // The queue must not grow: see `Window::new`.
        if inbox.events.len() >= MAX_EVENTS {
            inbox.events.pop_back();
        }
        inbox.events.push_front(event);
    }

    /// Takes the next event if one is queued already.
    pub fn poll_event(&self) -> Option<WindowEvent> {
        let mut inbox = self.inbox.lock();
        inbox.taken();
        inbox.events.pop_front()
    }

    /// How long the program has left events waiting, in milliseconds; zero
    /// if nothing waits for it. A program that is busy looks at its events
    /// now and then all the same; one that does not for seconds on end has
    /// most likely stopped working.
    pub fn unanswered_ms(&self) -> u64 {
        let inbox = self.inbox.lock();
        if inbox.events.is_empty() {
            0
        } else {
            time::ticks().saturating_sub(inbox.idle_since) * time::MS_PER_TICK
        }
    }

    /// Gives back the memory of the client area. For a window whose program
    /// was ended by force and will never draw again.
    pub fn release_surface(&self) {
        // The program does not hold the lock: it would not have been ended
        // if it did. Whoever else holds it gives it back in a moment.
        let mut surface = self.surface.lock();
        surface.pixels = Vec::new();
        surface.width = 0;
        surface.height = 0;
        surface.dirty = Rect::default();
    }

    /// Looks through the queued events for a request to stop what the
    /// program is doing: Ctrl+C, or a request to end.
    ///
    /// Ctrl+C is taken out of the queue together with everything typed
    /// before it; a request to end stays, so that the program finds it when
    /// it next asks for an event.
    pub fn take_interrupt(&self) -> bool {
        let mut inbox = self.inbox.lock();
        inbox.taken();
        let ctrl_c = inbox
            .events
            .iter()
            .rposition(|event| matches!(event, WindowEvent::Key(key) if key.is_ctrl('c')));
        if let Some(index) = ctrl_c {
            // A new size is not something typed: the note about it stays.
            let resized = inbox.events.iter().take(index + 1).any(|event| *event == WindowEvent::Resized);
            inbox.events.drain(..=index);
            if resized {
                inbox.events.push_front(WindowEvent::Resized);
            }
        }
        ctrl_c.is_some()
            || inbox
                .events
                .iter()
                .any(|event| matches!(event, WindowEvent::Close | WindowEvent::CloseRequest))
    }
}
