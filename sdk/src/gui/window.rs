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
//! shares no memory with anybody. A program whose window is very large and
//! changes in small places can do without a picture of all of it
//! ([`Window::draw_part`]).

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use duffos_abi::{self as abi, Error, FOREVER, WindowInfo, call};
use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::color::{self, PixelLayout};
use duffos_gfx::controls::{self, Clipboard};
use duffos_gfx::font;
use duffos_gfx::menu::{self, MenuItem};
use duffos_gfx::painter::Painter;
use duffos_gfx::window::RECORD_BYTES;
pub use duffos_gfx::window::{Cursor, MouseButton, WindowEvent};

use crate::drag::Effect;
use crate::{appearance, clipboard, fs, sys};

/// A picture of a part of the client area that is larger than this many
/// pixels is given back when it has been shown; a smaller one is kept for
/// the next part.
const KEPT_PART_PIXELS: usize = 64 * 1024;

/// The pixels the program draws into: its own copy of the client area. It
/// is empty until the program first draws into it.
struct Surface {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    /// The colour of what the program has not drawn on.
    background: u32,
}

impl Surface {
    /// Gives the copy the size the client area has now. What it showed
    /// stays in the top-left corner; new room has the colour of the
    /// background until the program has drawn there.
    ///
    /// With another background nothing of it stays: things are to look
    /// otherwise, the program draws all of it again, and what it leaves out
    /// is to have the new colour and not the one before. Returns whether
    /// that is so: the system still shows the old picture then.
    fn fit(&mut self, width: usize, height: usize, background: u32) -> bool {
        let afresh = self.background != background;
        if afresh {
            self.pixels.fill(background);
            self.background = background;
        }
        if (self.width, self.height) == (width, height) {
            return afresh;
        }
        let mut pixels = alloc::vec![background; width * height];
        let kept = self.width.min(width);
        for row in 0..self.height.min(height) {
            pixels[row * width..row * width + kept].copy_from_slice(&self.pixels[row * self.width..row * self.width + kept]);
        }
        self.pixels = pixels;
        self.width = width;
        self.height = height;
        afresh
    }
}

/// The window of this program.
pub struct Window {
    id: u32,
    /// Colour of the client area where the program has not drawn yet.
    background: Cell<u32>,
    /// The change in how things are to look ([`appearance::changes`]) that
    /// the background goes with.
    look: Cell<u32>,
    surface: RefCell<Surface>,
    /// The pixels of the part that [`Window::draw_part`] last showed.
    part: RefCell<Vec<u32>>,
    /// The size of the client area as the system last told it.
    size: Cell<(usize, usize)>,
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

/// Reads the font file of a height. The drawing asks for it when the first
/// character is drawn that is not built into the program.
fn read_font(height: usize) {
    let path = font::file_of(height);
    let file = match fs::metadata(&path) {
        Ok(found) if found.size <= font::MAX_FILE_BYTES as u64 => fs::read(&path).ok(),
        _ => None,
    };
    match font::give(height, file) {
        Some(face) => crate::test_line!("font", "read {path} ({} characters)", face.characters()),
        None => crate::test_line!("font", "{path} cannot be used"),
    }
}

impl Window {
    /// The window the system made for this program when it started.
    /// `None` if the program has none: its note names no window.
    pub fn open() -> Option<Rc<Self>> {
        // Before anything about the window is asked: a program that does not
        // want to know how things are to look gets a light one.
        appearance::refresh();
        let info = info().ok()?;
        color::set_layout(PixelLayout::unpack(info.layout));
        font::on_missing(read_font);
        controls::use_clipboard(Clipboard {
            text: clipboard::text,
            set_text: clipboard::set_text,
            has_text: clipboard::has_text,
        });
        let (width, height) = (info.width as usize, info.height as usize);
        Some(Rc::new(Self {
            id: info.id,
            background: Cell::new(info.background),
            look: Cell::new(appearance::changes()),
            // The copy is made when the program first draws into it: a
            // program that only ever draws parts never has one.
            surface: RefCell::new(Surface {
                pixels: Vec::new(),
                width: 0,
                height: 0,
                background: info.background,
            }),
            part: RefCell::new(Vec::new()),
            size: Cell::new((width, height)),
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

    /// Brings the window to the front, also back from where it was put
    /// away: for something the user has to see now, such as an alarm that
    /// rings. Whether that could be done does not matter to the program.
    pub fn raise(&self) {
        let _ = crate::system::raise_window(self.id);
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
        if let Ok(info) = info() {
            self.size.set((info.width as usize, info.height as usize));
        }
        self.size.get()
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

    /// Says what letting go would do with what is carried over the window,
    /// at the place `WindowEvent::DragOver` last named: see
    /// [`crate::drag`]. The answer of a window is [`Effect::Nothing`] each
    /// time the pointer comes over it, until the program says otherwise.
    pub fn answer_drop(&self, effect: Effect) {
        tell(call::WINDOW_SET, [abi::window::DROP, crate::drag::effect_number(effect), 0, 0, 0, 0]);
    }

    /// Asks the system for another size of the client area. The system
    /// gives what the screen has room for and is no smaller than the
    /// window may be; the program hears of it as
    /// [`WindowEvent::Resized`], and [`Window::size`] says what it got.
    pub fn ask_size(&self, width: usize, height: usize) {
        let value = ((width as u64) << 32) | (height as u64 & 0xffff_ffff);
        tell(call::WINDOW_SET, [abi::window::SIZE, value, 0, 0, 0, 0]);
    }

    /// Has the background go with the colours the program draws with. A
    /// program can have asked for those before it heard of the change as an
    /// event. A background that only followed with the event would take away
    /// what the program has drawn in the new colours meanwhile, and the
    /// program would not know.
    fn follow_look(&self) {
        let changes = appearance::changes();
        if self.look.replace(changes) != changes
            && let Ok(info) = info()
        {
            self.background.set(info.background);
        }
    }

    /// Lets the program draw. `paint` gets the whole client area and
    /// returns the rectangle it changed, which the system then brings to
    /// the screen.
    pub fn draw(&self, paint: impl FnOnce(&mut Canvas<'_>) -> Rect) {
        self.follow_look();
        let (width, height) = self.size();
        let mut surface = self.surface.borrow_mut();
        let afresh = surface.fit(width, height, self.background.get());
        let changed = {
            let (width, height) = (surface.width, surface.height);
            let mut canvas = Canvas::from_slice(&mut surface.pixels, width, height, width);
            let bounds = canvas.bounds();
            let changed = paint(&mut canvas).intersect(&bounds);
            if afresh { bounds } else { changed }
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

    /// Lets the program draw one rectangle of the client area without a
    /// picture of all of it. `paint` draws in the coordinates of the client
    /// area, into a picture that is only as large as `rect` and has the
    /// colour of the background; what it draws outside `rect` is left out.
    /// The system then brings the rectangle to the screen. Nothing of it is
    /// kept here: what [`Self::draw`] shows later knows nothing of it.
    pub fn draw_part(&self, rect: Rect, paint: impl FnOnce(&mut Painter<'_, '_>)) {
        let (width, height) = self.size();
        let rect = rect.intersect(&Rect::new(0, 0, width as i32, height as i32));
        if rect.is_empty() {
            return;
        }
        self.follow_look();
        let (part_width, part_height) = (rect.w as usize, rect.h as usize);
        let mut pixels = self.part.borrow_mut();
        pixels.clear();
        pixels.resize(part_width * part_height, self.background.get());
        {
            let mut canvas = Canvas::from_slice(&mut pixels, part_width, part_height, part_width);
            let mut painter = Painter::with_origin(&mut canvas, rect.x, rect.y);
            paint(&mut painter);
        }
        tell(
            call::WINDOW_DRAW_PART,
            [pixels.as_ptr() as u64, rect.x as u64, rect.y as u64, rect.w as u64, rect.h as u64, 0],
        );
        if pixels.capacity() > KEPT_PART_PIXELS {
            *pixels = Vec::new();
        }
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
                    // Things are to look otherwise. A program that hears
                    // of another size draws everything again, and that is
                    // all there is to do.
                    Some(WindowEvent::Appearance) => {
                        appearance::refresh();
                        self.follow_look();
                        crate::test_line!(
                            "window",
                            "{} is told of change {} in how things are to look: {}",
                            self.id,
                            appearance::changes(),
                            appearance::look()
                        );
                        return Some(WindowEvent::Resized);
                    }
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

    /// What the program was to open when it was started again while this
    /// window was there: asked for after [`WindowEvent::Again`]. A program
    /// that may have several windows is never told; one with a single
    /// window (`single = yes` in its note) is brought to the front by the
    /// system and finds here what the second start named, once.
    pub fn asked(&self) -> Option<String> {
        let mut buffer = alloc::vec![0u8; 128];
        loop {
            let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
            // SAFETY: the kernel writes at most `buffer_len` bytes to the
            // buffer, which is this function's.
            let length = unsafe { sys::ask(call::WINDOW_ASKED, [buffer_at, buffer_len, 0, 0, 0, 0]) }.ok()? as usize;
            if length == 0 {
                return None;
            }
            if length <= buffer.len() {
                buffer.truncate(length);
                return String::from_utf8(buffer).ok();
            }
            buffer.resize(length, 0);
        }
    }
}
