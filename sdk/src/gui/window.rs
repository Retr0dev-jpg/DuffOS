//! The window of a program.
//!
//! A program that says in its note that it has a window finds the window
//! made when it starts: [`Window::open`] hands it over. The window is a
//! rectangle of pixels (its *client area*) and a queue of the things the
//! user did to it. Where the window is on the screen, how large it is and
//! whether it is in front is the desktop's business: the program is told
//! when its client area has a new size and draws it again.
//!
//! The program draws into pixels of its own ([`Window::draw`]) and says
//! which rectangle changed; the system copies that rectangle into the
//! window. Nothing half drawn is ever on the screen, and the program
//! shares no memory with anybody.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use duffos_abi::{self as abi, Error, FOREVER, WindowInfo, call};
use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::color::{self, PixelLayout};
use duffos_gfx::menu::{self, MenuItem};
use duffos_gfx::window::RECORD_BYTES;
pub use duffos_gfx::window::{Cursor, MouseButton, WindowEvent};

use crate::sys;

/// The pixels the program draws into: its own copy of the client area.
struct Surface {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
}

impl Surface {
    /// Gives the copy the size the client area has now. What it showed
    /// stays in the top-left corner; new room has the colour of the
    /// background until the program has drawn there.
    fn fit(&mut self, width: usize, height: usize, background: u32) {
        if (self.width, self.height) == (width, height) {
            return;
        }
        let mut pixels = alloc::vec![background; width * height];
        let kept = self.width.min(width);
        for row in 0..self.height.min(height) {
            pixels[row * width..row * width + kept].copy_from_slice(&self.pixels[row * self.width..row * self.width + kept]);
        }
        self.pixels = pixels;
        self.width = width;
        self.height = height;
    }
}

/// The window of this program.
pub struct Window {
    id: u32,
    /// Colour of the client area where the program has not drawn yet.
    background: u32,
    surface: RefCell<Surface>,
    /// Events a part of the program put back for the program as a whole.
    put_back: RefCell<VecDeque<WindowEvent>>,
    title: RefCell<String>,
    unsaved: Cell<bool>,
    cursor: Cell<Cursor>,
}

/// Asks the system about the window of this program.
fn info() -> Result<WindowInfo, Error> {
    let mut info = WindowInfo::default();
    // SAFETY: the kernel writes one `WindowInfo` to the address, which is
    // that of a `WindowInfo` of this function.
    unsafe { sys::ask(call::WINDOW_INFO, [(&raw mut info) as u64, 0, 0, 0, 0, 0]) }?;
    Ok(info)
}

/// Makes a call that tells the system something about the window and has
/// nothing to answer. An error means that the program is being ended, or
/// has no window: there is nothing to do about either here.
fn tell(number: u64, arguments: [u64; 6]) {
    // SAFETY: the callers hand over numbers, or addresses of memory that
    // is theirs and that the kernel only reads.
    let _ = unsafe { sys::ask(number, arguments) };
}

impl Window {
    /// The window the system made for this program when it started.
    /// `None` if the program has none: its note names no window.
    pub fn open() -> Option<Rc<Self>> {
        let info = info().ok()?;
        color::set_layout(PixelLayout::unpack(info.layout));
        let (width, height) = (info.width as usize, info.height as usize);
        Some(Rc::new(Self {
            id: info.id,
            background: info.background,
            surface: RefCell::new(Surface {
                pixels: alloc::vec![info.background; width * height],
                width,
                height,
            }),
            put_back: RefCell::new(VecDeque::new()),
            // What the system wrote there is not the program's to know.
            title: RefCell::new(String::new()),
            unsaved: Cell::new(false),
            cursor: Cell::new(Cursor::Arrow),
        }))
    }

    /// The number of the window, as the log names it.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// What the program last made the title bar say; empty until it did.
    pub fn title(&self) -> String {
        self.title.borrow().clone()
    }

    /// Changes what the title bar says.
    pub fn set_title(&self, title: &str) {
        if *self.title.borrow() == title {
            return;
        }
        *self.title.borrow_mut() = String::from(title);
        let (at, length) = sys::span(title.as_bytes());
        tell(call::WINDOW_SET_TITLE, [at, length, 0, 0, 0, 0]);
    }

    /// Width and height of the client area in pixels, as it is now.
    pub fn size(&self) -> (usize, usize) {
        match info() {
            Ok(info) => (info.width as usize, info.height as usize),
            Err(_) => {
                let surface = self.surface.borrow();
                (surface.width, surface.height)
            }
        }
    }

    /// Says whether the program holds work that is not saved: the system
    /// asks before it ends such a program.
    pub fn set_unsaved(&self, unsaved: bool) {
        if self.unsaved.replace(unsaved) != unsaved {
            tell(call::WINDOW_SET, [abi::window::UNSAVED, unsaved as u64, 0, 0, 0, 0]);
        }
    }

    /// Whether the program has said that it holds unsaved work.
    pub fn has_unsaved(&self) -> bool {
        self.unsaved.get()
    }

    /// Chooses the shape of the pointer over the client area.
    pub fn set_cursor(&self, cursor: Cursor) {
        if self.cursor.replace(cursor) != cursor {
            tell(call::WINDOW_SET, [abi::window::CURSOR, cursor.number() as u64, 0, 0, 0, 0]);
        }
    }

    /// Lets the program draw. `paint` gets the whole client area and
    /// returns the rectangle it changed, which the system then brings to
    /// the screen.
    pub fn draw(&self, paint: impl FnOnce(&mut Canvas<'_>) -> Rect) {
        let (width, height) = self.size();
        let mut surface = self.surface.borrow_mut();
        surface.fit(width, height, self.background);
        let changed = {
            let (width, height) = (surface.width, surface.height);
            let mut canvas = Canvas::from_slice(&mut surface.pixels, width, height, width);
            let bounds = canvas.bounds();
            paint(&mut canvas).intersect(&bounds)
        };
        if changed.is_empty() {
            return;
        }
        let pixels = surface.pixels.as_ptr() as u64;
        tell(
            call::WINDOW_DRAW,
            [pixels, surface.width as u64, changed.x as u64, changed.y as u64, changed.w as u64, changed.h as u64],
        );
    }

    /// Asks the desktop to show a menu with its top-left corner at `(x, y)`
    /// of the client area. The answer arrives as [`WindowEvent::Menu`].
    pub fn popup_menu(&self, x: i32, y: i32, items: Vec<MenuItem>) {
        let bytes = menu::encode(&items);
        let (at, length) = sys::span(&bytes);
        tell(call::WINDOW_MENU, [x as i64 as u64, y as i64 as u64, at, length, 0, 0]);
    }

    /// Asks the program itself to close the window, the way the close
    /// button does: the request arrives as [`WindowEvent::CloseRequest`].
    pub fn request_close(&self) {
        tell(call::WINDOW_SET, [abi::window::CLOSE, abi::window::CLOSE_REQUEST, 0, 0, 0, 0]);
    }

    /// The program tells that it is asking the user what to do with unsaved
    /// work before it closes.
    pub fn close_prompting(&self) {
        tell(call::WINDOW_SET, [abi::window::CLOSE, abi::window::CLOSE_PROMPTING, 0, 0, 0, 0]);
    }

    /// The program tells that the user decided to keep the window open.
    pub fn close_declined(&self) {
        tell(call::WINDOW_SET, [abi::window::CLOSE, abi::window::CLOSE_DECLINED, 0, 0, 0, 0]);
    }

    /// Asks the system for the next event and waits up to `milliseconds`
    /// for one.
    fn ask_event(&self, milliseconds: u64) -> Option<WindowEvent> {
        loop {
            let mut record = [0u8; RECORD_BYTES];
            let (at, _) = sys::span_mut(&mut record);
            // SAFETY: the kernel writes one record to the address, which
            // is that of `record`.
            match unsafe { sys::ask(call::WINDOW_EVENT, [at, milliseconds, 0, 0, 0, 0]) } {
                Ok(_) => match WindowEvent::from_bytes(&record) {
                    Some(event) => return Some(event),
                    // An event of a kind this program does not know: the
                    // next one, then.
                    None => continue,
                },
                Err(Error::TimedOut) => return None,
                // No window any more, or the program is being ended.
                Err(_) => return Some(WindowEvent::Close),
            }
        }
    }

    /// Waits for the next event.
    pub fn next_event(&self) -> WindowEvent {
        if let Some(event) = self.put_back.borrow_mut().pop_front() {
            return event;
        }
        self.ask_event(FOREVER).unwrap_or(WindowEvent::Close)
    }

    /// Waits for the next event like [`Self::next_event`], but not longer
    /// than `timeout_ms` milliseconds.
    pub fn next_event_timeout(&self, timeout_ms: u64) -> Option<WindowEvent> {
        if let Some(event) = self.put_back.borrow_mut().pop_front() {
            return Some(event);
        }
        self.ask_event(timeout_ms.min(FOREVER - 1))
    }

    /// Takes the next event if one is queued already.
    pub fn poll_event(&self) -> Option<WindowEvent> {
        self.next_event_timeout(0)
    }

    /// Puts an event back, so that it is the next one the program gets. For
    /// a part of the program that came across an event which is for the
    /// program as a whole, such as the request to end.
    pub fn unread(&self, event: WindowEvent) {
        self.put_back.borrow_mut().push_front(event);
    }

    /// Looks through the queued events for a request to stop what the
    /// program is doing: Ctrl+C, or a request to end.
    ///
    /// Ctrl+C is taken out of the queue together with everything typed
    /// before it; a request to end stays, so that the program finds it when
    /// it next asks for an event.
    pub fn take_interrupt(&self) -> bool {
        let put_back = self
            .put_back
            .borrow()
            .iter()
            .any(|event| matches!(event, WindowEvent::Close | WindowEvent::CloseRequest));
        // SAFETY: the call takes no address.
        let queued = unsafe { sys::ask(call::WINDOW_INTERRUPT, [0; 6]) };
        put_back || !matches!(queued, Ok(0))
    }
}
