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
//!
//! # Several windows
//!
//! That window is the main window of the program: it is there for as long as the
//! program runs. The program can open more while it runs ([`Window::open_new`]),
//! and closes each by letting go of it. A program whose note names no window can
//! do so, too: the first one that it opens is its main window from then on.
//!
//! ```ignore
//! let Some(main) = Window::open() else { return };
//! let Ok(colours) = Window::open_new(&Spec::new(tr("Colours"), (200, 320)).tool()) else { return };
//! loop {
//!     match next_event(&[&main, &colours], None) {
//!         // The system wants the program to end, whichever window hears of it first.
//!         Some((_, WindowEvent::Close)) => return,
//!         Some((window, event)) if window == colours.id() => { /* ... */ }
//!         Some((_, event)) => { /* ... */ }
//!         None => {}
//!     }
//! }
//! ```
//!
//! Events are taken by one thread for all windows ([`next_event`]), or by each for
//! its own ([`Window::next_event`]), but not both ways at once: what one has taken
//! no other one gets. A dialog and the file picker look after the window that they
//! are in, and nothing happens in the others until the user has answered. They
//! keep what the user did there; the system does not take the program for one
//! that has stopped working.
//!
//! A window belongs to the thread that has opened it. Any other thread can tell that
//! one something, with a number that comes among the events of the window
//! ([`Window::poster`]): that it is done with what it was doing, for instance.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use duffos_abi::{self as abi, Error, FOREVER, WindowInfo, WindowSpec, call};
use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::color::{self, PixelLayout};
use duffos_gfx::controls::{self, Clipboard};
use duffos_gfx::font;
use duffos_gfx::glyphs::Glyphs;
use duffos_gfx::icons::Icon;
use duffos_gfx::menu::{self, MenuItem};
use duffos_gfx::painter::Painter;
use duffos_gfx::window::RECORD_BYTES;
pub use duffos_gfx::window::{Cursor, Media, MouseButton, WindowEvent};

use crate::drag::{Carried, Effect};
use crate::poll::Awaited;
use crate::{appearance, clipboard, fs, sys, system};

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

/// What a window is to be like that a program opens while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec<'a> {
    title: &'a str,
    size: (usize, usize),
    min_size: (usize, usize),
    tool: bool,
}

impl<'a> Spec<'a> {
    /// A window with a client area of `size`, or as much of it as the screen has room for. An
    /// empty title stands for the name of the program.
    pub fn new(title: &'a str, size: (usize, usize)) -> Self {
        Self { title, size, min_size: (0, 0), tool: false }
    }

    /// The user cannot make the client area smaller than this. The system has a limit of its
    /// own if the program names none.
    pub fn min_size(self, min_size: (usize, usize)) -> Self {
        Self { min_size, ..self }
    }

    /// The window is a tool of the main window: it stays in front of that one, leaves the
    /// screen with it and has no button of its own on the taskbar. It can only be opened when
    /// the main window is there.
    pub fn tool(self) -> Self {
        Self { tool: true, ..self }
    }

    fn record(&self) -> WindowSpec {
        let (title, title_len) = sys::span(self.title.as_bytes());
        // What does not fit is larger than any screen, and the system says so.
        let side = |side: usize| u32::try_from(side).unwrap_or(u32::MAX);
        WindowSpec {
            title,
            title_len: side(title_len as usize),
            flags: if self.tool { abi::window::OPEN_TOOL } else { 0 },
            width: side(self.size.0),
            height: side(self.size.1),
            min_width: side(self.min_size.0),
            min_height: side(self.min_size.1),
        }
    }
}

/// A window of this program.
pub struct Window {
    id: u32,
    /// What the calls about it name it by: its number, or zero for the one that the program
    /// has from its start.
    number: u32,
    /// The program has opened it while it ran, and closes it with this value.
    closes: bool,
    /// Colour of the client area where the program has not drawn yet.
    background: Cell<u32>,
    /// The change in how things are to look ([`appearance::changes`]) that
    /// the background goes with.
    look: Cell<u32>,
    surface: RefCell<Surface>,
    /// The pixels of the part that [`Window::draw_part`] last showed.
    part: RefCell<Vec<u32>>,
    /// Letters that were drawn before.
    glyphs: Glyphs,
    /// The size of the client area as the system last told it.
    size: Cell<(usize, usize)>,
    /// Events a part of the program put back for the program as a whole.
    put_back: RefCell<VecDeque<WindowEvent>>,
    title: RefCell<String>,
    unsaved: Cell<bool>,
    cursor: Cell<Cursor>,
}

/// Asks the system about the window with this number, or about the main window by zero.
fn info(number: u32) -> Result<WindowInfo, Error> {
    let mut info = WindowInfo::default();
    // SAFETY: the kernel writes one `WindowInfo` to the address, which is
    // that of a `WindowInfo` of this function.
    unsafe { sys::ask(sys::about_window(call::WINDOW_INFO, number), [(&raw mut info) as u64, 0, 0, 0, 0, 0]) }?;
    Ok(info)
}

/// Makes a call that waits for an event, for up to `milliseconds`. Returns what the system
/// answered and the event, if this program knows the kind.
fn ask_event(number: u64, milliseconds: u64) -> Result<(u64, Option<WindowEvent>), Error> {
    let mut record = [0u8; RECORD_BYTES];
    let (at, _) = sys::span_mut(&mut record);
    // SAFETY: the kernel writes one record to the address, which
    // is that of `record`.
    let answer = unsafe { sys::ask(number, [at, milliseconds, 0, 0, 0, 0]) }?;
    Ok((answer, WindowEvent::from_bytes(&record)))
}

/// What the system is asked to wait for if a program wants to wait for `timeout_ms` at most.
fn at_most(timeout_ms: u64) -> u64 {
    timeout_ms.min(FOREVER - 1)
}

/// Waits for the next event of any of the windows of this program, `timeout_ms` milliseconds at
/// most (without a limit, if that is `None`). Returns the number of the window it is about
/// ([`Window::id`]). What has happened first comes first.
///
/// `windows` are those that the program knows of. If it has opened another one, or let go of one
/// a moment ago, what happens to that comes as well, with its number.
///
/// [`WindowEvent::Close`] means that the program is to end, whichever window it comes for;
/// [`WindowEvent::CloseRequest`] only that this one is to be closed.
pub fn next_event(windows: &[&Window], timeout_ms: Option<u64>) -> Option<(u32, WindowEvent)> {
    for window in windows {
        if let Some(event) = window.put_back.borrow_mut().pop_front() {
            return Some((window.id, event));
        }
    }
    loop {
        match ask_event(call::WINDOW_EVENT_ANY, timeout_ms.map_or(FOREVER, at_most)) {
            Ok((number, Some(event))) => {
                let number = number as u32;
                return Some((number, heard(windows.iter().copied().find(|window| window.id == number), event)));
            }
            // An event of a kind this program does not know: the
            // next one, then.
            Ok((_, None)) => {}
            Err(Error::TimedOut) => return None,
            // No window any more, or the program is being ended.
            Err(_) => return Some((windows.first().map_or(0, |window| window.id), WindowEvent::Close)),
        }
    }
}

/// An event as the program is told of it.
fn heard(window: Option<&Window>, event: WindowEvent) -> WindowEvent {
    if event != WindowEvent::Appearance {
        return event;
    }
    // Things are to look otherwise. A program that hears of another size draws everything
    // again, and that is all there is to do.
    appearance::refresh();
    if let Some(window) = window {
        window.follow_look();
        crate::test_line!(
            "window",
            "{} is told of change {} in how things are to look: {}",
            window.id,
            appearance::changes(),
            appearance::look()
        );
    }
    WindowEvent::Resized
}

/// The way to a window from any thread of the program.
#[derive(Clone, Copy, Debug)]
pub struct Poster {
    number: u32,
}

impl Poster {
    /// Puts a value among the events of the window, as [`WindowEvent::Posted`]. It means what the
    /// program wants it to. None gets lost: [`Error::Busy`] says that as many wait there as
    /// there can be ([`abi::window::MAX_POSTED`]), and [`Error::NoWindow`] that the window is
    /// closed.
    ///
    /// [`u64::MAX`] is taken: the panel that shows how far the printing is hears of news by it.
    /// It can come when that panel is gone, and means nothing then.
    pub fn post(self, value: u64) -> Result<(), Error> {
        sys::ask_plain(sys::about_window(call::WINDOW_POST, self.number), [value, 0, 0, 0, 0, 0]).map(|_| ())
    }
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
        Self::with(0, false).ok()
    }

    /// Opens another window, in front of the others and with the keyboard. It is closed when
    /// the program lets go of it, and with the program at the latest.
    ///
    /// For a program whose note names no window this is the way to its first one. That is its
    /// main window then, which stays until the program ends.
    ///
    /// [`Error::TooManyWindows`]: the program has [`abi::window::MAX_WINDOWS`], or all programs
    /// together have as many as the system lets them. A program should be able to go on without
    /// the window that it does not get.
    pub fn open_new(spec: &Spec<'_>) -> Result<Rc<Self>, Error> {
        let record = spec.record();
        let arguments = [(&raw const record) as u64, size_of::<WindowSpec>() as u64, 0, 0, 0, 0];
        // SAFETY: the kernel only reads the record and the title that it names.
        let number = unsafe { sys::ask(call::WINDOW_OPEN, arguments) }? as u32;
        appearance::refresh();
        let window = Self::with(number, true)?;
        window.title.replace(String::from(spec.title));
        Ok(window)
    }

    /// What this program knows of the window that the calls name `number`.
    fn with(number: u32, closes: bool) -> Result<Rc<Self>, Error> {
        let info = info(number)?;
        color::set_layout(PixelLayout::unpack(info.layout));
        font::on_missing(read_font);
        controls::use_clipboard(Clipboard {
            text: clipboard::text,
            set_text: clipboard::set_text,
            has_text: clipboard::has_text,
        });
        let (width, height) = (info.width as usize, info.height as usize);
        Ok(Rc::new(Self {
            id: info.id,
            number,
            closes,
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
            glyphs: Glyphs::for_memory(system::info().memory_bytes),
            size: Cell::new((width, height)),
            put_back: RefCell::new(VecDeque::new()),
            // What the system wrote there is not the program's to know.
            title: RefCell::new(String::new()),
            unsaved: Cell::new(false),
            cursor: Cell::new(Cursor::Arrow),
        }))
    }

    /// Makes a call that tells the system something about the window and has
    /// nothing to answer. An error means that the program is being ended, or
    /// has no window: there is nothing to do about either here.
    fn tell(&self, number: u64, arguments: [u64; 6]) {
        // SAFETY: the callers hand over numbers, or addresses of memory that
        // is theirs and that the kernel only reads.
        let _ = unsafe { sys::ask(sys::about_window(number, self.number), arguments) };
    }

    /// The number of the window, as the log names it.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The way to this window for the other threads of the program.
    pub fn poster(&self) -> Poster {
        Poster { number: self.number }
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
        self.tell(call::WINDOW_SET_TITLE, [at, length, 0, 0, 0, 0]);
    }

    /// Width and height of the client area in pixels, as it is now.
    pub fn size(&self) -> (usize, usize) {
        if let Ok(info) = info(self.number) {
            self.size.set((info.width as usize, info.height as usize));
        }
        self.size.get()
    }

    /// Says whether the program holds work that is not saved: the system
    /// asks before it ends such a program.
    pub fn set_unsaved(&self, unsaved: bool) {
        if self.unsaved.replace(unsaved) != unsaved {
            self.tell(call::WINDOW_SET, [abi::window::UNSAVED, unsaved as u64, 0, 0, 0, 0]);
        }
    }

    /// Whether the program has said that it holds unsaved work.
    pub fn has_unsaved(&self) -> bool {
        self.unsaved.get()
    }

    /// Chooses the shape of the pointer over the client area.
    pub fn set_cursor(&self, cursor: Cursor) {
        if self.cursor.replace(cursor) != cursor {
            self.tell(call::WINDOW_SET, [abi::window::CURSOR, cursor.number() as u64, 0, 0, 0, 0]);
        }
    }

    /// Says what letting go would do with what is carried over the window,
    /// at the place `WindowEvent::DragOver` last named: see
    /// [`crate::drag`]. The answer of a window is [`Effect::Nothing`] each
    /// time the pointer comes over it, until the program says otherwise.
    pub fn answer_drop(&self, effect: Effect) {
        self.tell(call::WINDOW_SET, [abi::window::DROP, crate::drag::effect_number(effect), 0, 0, 0, 0]);
    }

    /// Asks the system for another size of the client area. The system
    /// gives what the screen has room for and is no smaller than the
    /// window may be; the program hears of it as
    /// [`WindowEvent::Resized`], and [`Window::size`] says what it got.
    pub fn ask_size(&self, width: usize, height: usize) {
        let value = ((width as u64) << 32) | (height as u64 & 0xffff_ffff);
        self.tell(call::WINDOW_SET, [abi::window::SIZE, value, 0, 0, 0, 0]);
    }

    /// Gives the window the whole screen, without a title and in the place of the taskbar, or puts it
    /// back where it stood. The program hears of it as [`WindowEvent::Resized`], unless there
    /// was not enough memory for that; [`Window::is_full_screen`] says how it is.
    ///
    /// The user cannot end that by himself, so the program has to say how, with keys that he
    /// expects: F11 and Escape. Other windows can always come in front, and the taskbar
    /// is there again as long as one is.
    ///
    /// [`Error::NotAllowed`]: the program is not one of the system. It could look like the
    /// panel in which the system asks for passwords.
    pub fn set_full_screen(&self, is_full: bool) -> Result<(), Error> {
        // SAFETY: the call takes numbers only.
        unsafe { sys::ask(sys::about_window(call::WINDOW_SET, self.number), [abi::window::FULL_SCREEN, is_full as u64, 0, 0, 0, 0]) }.map(drop)
    }

    /// Whether the window has the whole screen now.
    pub fn is_full_screen(&self) -> bool {
        // One with a title has room for less.
        system::info().screen.is_some_and(|screen| (screen.width as usize, screen.height as usize) == self.size())
    }

    /// Has the background go with the colours the program draws with. A
    /// program can have asked for those before it heard of the change as an
    /// event. A background that only followed with the event would take away
    /// what the program has drawn in the new colours meanwhile, and the
    /// program would not know.
    fn follow_look(&self) {
        let changes = appearance::changes();
        if self.look.replace(changes) != changes
            && let Ok(info) = info(self.number)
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
            let mut canvas = Canvas::from_slice(&mut surface.pixels, width, height, width).with_glyphs(&self.glyphs);
            let bounds = canvas.bounds();
            let changed = paint(&mut canvas).intersect(&bounds);
            if afresh { bounds } else { changed }
        };
        if changed.is_empty() {
            return;
        }
        let pixels = surface.pixels.as_ptr() as u64;
        self.tell(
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
            let mut canvas = Canvas::from_slice(&mut pixels, part_width, part_height, part_width).with_glyphs(&self.glyphs);
            let mut painter = Painter::with_origin(&mut canvas, rect.x, rect.y);
            paint(&mut painter);
        }
        self.tell(
            call::WINDOW_DRAW_PART,
            [pixels.as_ptr() as u64, rect.x as u64, rect.y as u64, rect.w as u64, rect.h as u64, 0],
        );
        if pixels.capacity() > KEPT_PART_PIXELS {
            *pixels = Vec::new();
        }
    }

    /// Begins to carry something from this window: see [`crate::drag::begin`].
    pub fn begin_drag(&self, carried: &Carried, icon: Icon, label: &str) -> bool {
        crate::drag::begin_from(self.number, carried, icon, label)
    }

    /// What is carried over this window, or was last let go on it: see
    /// [`crate::drag::carried`].
    pub fn carried(&self) -> Option<Carried> {
        crate::drag::carried_over(self.number)
    }

    /// Asks the desktop to show a menu with its top-left corner at `(x, y)`
    /// of the client area. The answer arrives as [`WindowEvent::Menu`].
    pub fn popup_menu(&self, x: i32, y: i32, items: Vec<MenuItem>) {
        let bytes = menu::encode(&items);
        let (at, length) = sys::span(&bytes);
        self.tell(call::WINDOW_MENU, [x as i64 as u64, y as i64 as u64, at, length, 0, 0]);
    }

    /// Asks the program itself to close the window, the way the close
    /// button does: the request arrives as [`WindowEvent::CloseRequest`].
    pub fn request_close(&self) {
        self.tell(call::WINDOW_SET, [abi::window::CLOSE, abi::window::CLOSE_REQUEST, 0, 0, 0, 0]);
    }

    /// The program tells that it is asking the user what to do with unsaved
    /// work before it closes.
    pub fn close_prompting(&self) {
        self.tell(call::WINDOW_SET, [abi::window::CLOSE, abi::window::CLOSE_PROMPTING, 0, 0, 0, 0]);
    }

    /// The program tells that the user decided to keep the window open.
    pub fn close_declined(&self) {
        self.tell(call::WINDOW_SET, [abi::window::CLOSE, abi::window::CLOSE_DECLINED, 0, 0, 0, 0]);
    }

    /// Asks the system for the next event and waits up to `milliseconds`
    /// for one.
    fn wait_event(&self, milliseconds: u64) -> Option<WindowEvent> {
        loop {
            match ask_event(sys::about_window(call::WINDOW_EVENT, self.number), milliseconds) {
                Ok((_, Some(event))) => return Some(heard(Some(self), event)),
                // An event of a kind this program does not know: the
                // next one, then.
                Ok((_, None)) => {}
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
        self.wait_event(FOREVER).unwrap_or(WindowEvent::Close)
    }

    /// Waits for the next event like [`Self::next_event`], but not longer
    /// than `timeout_ms` milliseconds.
    pub fn next_event_timeout(&self, timeout_ms: u64) -> Option<WindowEvent> {
        if let Some(event) = self.put_back.borrow_mut().pop_front() {
            return Some(event);
        }
        self.wait_event(at_most(timeout_ms))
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
        let queued = unsafe { sys::ask(sys::about_window(call::WINDOW_INTERRUPT, self.number), [0; 6]) };
        put_back || !matches!(queued, Ok(0))
    }

    /// What the program was to open when it was started again while its main
    /// window was there: asked for after [`WindowEvent::Again`]. A program
    /// that may have several windows is never told; one with a single
    /// window (`single = yes` in its note) is brought to the front by the
    /// system and finds here what the second start named, once. If it was
    /// started several times before it asks, each event has a text of its own,
    /// and they come in the order of the starts.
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

/// It can be read from when events wait. One that the program has put back is not among them.
impl Awaited for Window {
    fn place(&self) -> (u32, u32) {
        (abi::poll::WINDOW, self.number)
    }

    /// An event that was put back.
    fn is_ahead(&self) -> bool {
        !self.put_back.borrow().is_empty()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if self.closes {
            // The system keeps the main window, also of a program that has opened it itself.
            self.tell(call::WINDOW_CLOSE, [0; 6]);
        }
    }
}
