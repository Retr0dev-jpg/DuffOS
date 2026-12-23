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

pub use duffos_gfx::window::{Cursor, MouseButton, WindowEvent};
use duffos_kcore::drag::Effect;
use duffos_kcore::settings::{Accent, Theme};
use duffos_lang::tr_name;

use super::canvas::{Canvas, Rect};
use super::desktop;
use super::icons::Icon;
use super::menu::MenuItem;
use super::theme;
use crate::arch::cpu;
use crate::drivers::framebuffer::Color;
use crate::klog::test_line;
use crate::settings;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskId};
use crate::time;

/// Events that are queued for a window at most; further ones are dropped.
const MAX_EVENTS: usize = 64;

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

    /// Takes over a rectangle of a picture of the client area that somebody
    /// else holds: `read` is handed the place in that picture (row and
    /// first column) and the pixels of this client area to fill, as bytes,
    /// row by row. What of the rectangle lies outside the client area is
    /// left out. Returns `false` as soon as `read` does; the rows before
    /// that one were taken over.
    pub fn take_over(&mut self, rect: Rect, mut read: impl FnMut(usize, usize, &mut [u8]) -> bool) -> bool {
        let bounds = Rect::new(0, 0, self.width as i32, self.height as i32);
        let rect = rect.intersect(&bounds);
        if rect.is_empty() {
            return true;
        }
        // The program has named the place that is written to.
        cpu::speculation_barrier();
        let (left, width) = (rect.x as usize, rect.w as usize);
        for row in rect.y as usize..(rect.y + rect.h) as usize {
            let pixels = &mut self.pixels[row * self.width + left..row * self.width + left + width];
            // SAFETY: the bytes are those of the pixels borrowed above, four
            // for each, and every value of a byte is a value of a pixel.
            let bytes = unsafe { core::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast::<u8>(), width * 4) };
            if !read(row, left, bytes) {
                self.mark_dirty(rect);
                return false;
            }
        }
        self.mark_dirty(rect);
        true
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

/// The program has not said yet which colours it draws with.
const COLOURS_UNKNOWN: u8 = 0;
/// It draws with those of the theme: it has asked how things are to look.
const COLOURS_OF_THEME: u8 = 1;
/// It wanted to know about its window and has not asked for the theme: it was
/// built before there was more than one. What it draws is made for a light
/// ground, so its window has one in every theme.
const COLOURS_LIGHT: u8 = 2;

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
    )
}

/// What a wait for an event came to; see [`Window::next_event_unless`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited {
    Event(WindowEvent),
    /// Nothing happened in time.
    TimedOut,
    /// The wait was called off.
    Stopped,
}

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

/// What a window can say letting go over it would do, in the order of the
/// numbers they are kept as. The first is what a window says that has said
/// nothing.
const EFFECTS: [Effect; 4] = [Effect::Nothing, Effect::Move, Effect::Copy, Effect::Use];

/// Gives every window a number of its own, counted from 1.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
/// The number of the background of the screen where it is the window of a
/// program ([`Window::new_backdrop`]). There is one at a time, and the
/// windows of the other programs are counted without it.
pub const BACKDROP_ID: u32 = 0;

/// What stands in the title bar of a window.
enum Title {
    /// The name of its program, as the file of the program has it.
    Program(String),
    /// What the program has written there.
    Text(String),
}

/// A window. Shared between the program that owns it and the desktop.
pub struct Window {
    id: u32,
    icon: Icon,
    /// Colour of the client area where the program has not drawn yet.
    background: Color,
    /// The smallest client area the program can work with.
    min_size: (usize, usize),
    title: Mutex<Title>,
    /// Counts the changes of the title, so that the desktop notices them.
    title_version: AtomicU32,
    surface: Mutex<Surface>,
    inbox: SpinLock<Inbox>,
    /// The program holds work that is not saved.
    unsaved: AtomicBool,
    close: AtomicU8,
    cursor: AtomicU8,
    /// What the program says letting go would do with what is carried over
    /// the window: the place of an [`Effect`] in [`EFFECTS`].
    drop_answer: AtomicU8,
    /// What the program was to open when it was started again while this
    /// window was there, until the program has asked for it.
    asked: Mutex<Option<String>>,
    /// The change of how things are to look ([`settings::appearance`]) that
    /// the program knows: it asks when it starts, and is told of later ones.
    look: AtomicU32,
    /// Which colours the program draws with, one of the `COLOURS_`.
    colours: AtomicU8,
    /// Test builds: how quickly the program shows what it draws.
    #[cfg(feature = "test-mirror")]
    pub(super) timing: super::timing::WindowTiming,
}

impl Window {
    /// Creates a window whose client area is `width` by `height` pixels,
    /// filled with `background`. Returns `None` if there is not enough memory
    /// for the pixels. Its title is the name of the program until the program
    /// gives it another.
    pub fn new(
        program: &str,
        icon: Icon,
        size: (usize, usize),
        min_size: (usize, usize),
        background: Color,
    ) -> Option<Arc<Self>> {
        // The number is taken only when the window is made.
        Self::make(|| NEXT_ID.fetch_add(1, Ordering::Relaxed), program, icon, size, min_size, background)
    }

    /// Creates the window that is the background of the screen: `size` is
    /// the part of the screen that windows can use. It has the number
    /// [`BACKDROP_ID`] and never another size than this.
    pub fn new_backdrop(program: &str, icon: Icon, size: (usize, usize), background: Color) -> Option<Arc<Self>> {
        Self::make(|| BACKDROP_ID, program, icon, size, size, background)
    }

    fn make(
        id: impl FnOnce() -> u32,
        program: &str,
        icon: Icon,
        (width, height): (usize, usize),
        min_size: (usize, usize),
        background: Color,
    ) -> Option<Arc<Self>> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(width.checked_mul(height)?).ok()?;
        pixels.resize(width * height, background.to_native());
        Some(Arc::new(Self {
            id: id(),
            icon,
            background,
            min_size,
            title: Mutex::new("window-title", Title::Program(String::from(program))),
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
            drop_answer: AtomicU8::new(0),
            asked: Mutex::new("window-asked", None),
            look: AtomicU32::new(settings::appearance().changes),
            colours: AtomicU8::new(COLOURS_UNKNOWN),
            #[cfg(feature = "test-mirror")]
            timing: super::timing::WindowTiming::new(),
        }))
    }

    /// The number of the window, which no other window ever had.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The program of the window was started again, to open `what`: keeps
    /// that for the program and tells it. What was kept before and not
    /// asked for is given up.
    pub fn ask_again(&self, what: &str) {
        *self.asked.lock() = Some(String::from(what));
        self.send(WindowEvent::Again);
    }

    /// What [`Window::ask_again`] has kept, if the program has not taken
    /// it yet.
    pub fn asked(&self) -> Option<String> {
        self.asked.lock().clone()
    }

    /// The program has what was kept for it.
    pub fn asked_taken(&self) {
        *self.asked.lock() = None;
    }

    /// Tells the program that things are to look otherwise, unless it was
    /// told already, or was started after the last change.
    pub(super) fn follow_look(&self) {
        let changes = settings::appearance().changes;
        if self.look.swap(changes, Ordering::AcqRel) != changes {
            self.send(WindowEvent::Appearance);
        }
    }

    /// The picture that stands for the window in its title bar and on the
    /// taskbar.
    pub fn icon(&self) -> Icon {
        self.icon
    }

    /// The program has asked how things are to look.
    pub fn draws_by_theme(&self) {
        self.colours.store(COLOURS_OF_THEME, Ordering::Release);
    }

    /// The program begins to draw. Unless it has asked how things are to look
    /// by now, it will do so on a light ground: it gets one.
    pub fn draws(&self) {
        let first = self
            .colours
            .compare_exchange(COLOURS_UNKNOWN, COLOURS_LIGHT, Ordering::AcqRel, Ordering::Acquire)
            .is_ok();
        if first {
            let background = self.background();
            let mut surface = self.surface.lock();
            surface.pixels.fill(background);
            surface.dirty = Rect::new(0, 0, surface.width as i32, surface.height as i32);
            drop(surface);
            test_line!("window", "{} has a light ground: its program knows of no themes", self.id);
        }
    }

    /// The pixel the client area is filled with where the program has not
    /// drawn yet. The settings say what it is, and not the palette the desktop
    /// draws with, which is a moment behind them: a program that has just
    /// asked how things are to look is told a background that goes with that.
    pub fn background(&self) -> u32 {
        let (theme, accent) = match self.colours.load(Ordering::Acquire) {
            COLOURS_LIGHT => (Theme::Light, Accent::default()),
            _ => {
                let settings = settings::get();
                (settings.theme, settings.accent)
            }
        };
        theme::shown_in(self.background, theme, accent).to_native()
    }

    /// The smallest client area the program can work with.
    pub fn min_size(&self) -> (usize, usize) {
        self.min_size
    }

    /// The text in the title bar. Of a program that has never said what is to
    /// stand there it is the name, in the language in use.
    pub fn title(&self) -> String {
        match &*self.title.lock() {
            Title::Program(name) => String::from(tr_name(name)),
            Title::Text(text) => text.clone(),
        }
    }

    /// Changes the text in the title bar.
    pub fn set_title(&self, title: &str) {
        {
            let mut current = self.title.lock();
            if matches!(&*current, Title::Text(text) if text == title) {
                return;
            }
            *current = Title::Text(String::from(title));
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
        let value = cursor.number();
        if self.cursor.swap(value, Ordering::AcqRel) != value {
            desktop::request_redraw();
        }
    }

    /// The shape of the pointer over the client area.
    pub(super) fn cursor(&self) -> Cursor {
        Cursor::from_number(self.cursor.load(Ordering::Acquire))
    }

    /// The program says what letting go would do with what is carried over
    /// the window. The desktop asks for the answer of the window under the
    /// pointer; it is told that there is a new one.
    pub fn set_drop_answer(&self, effect: Effect) {
        let value = EFFECTS.iter().position(|other| *other == effect).unwrap_or(0) as u8;
        if self.drop_answer.swap(value, Ordering::AcqRel) != value {
            desktop::carried_answered();
        }
    }

    /// What the program last said letting go over the window would do.
    pub(super) fn drop_answer(&self) -> Effect {
        EFFECTS.get(self.drop_answer.load(Ordering::Acquire) as usize).copied().unwrap_or_default()
    }

    /// The pointer has come over the window with something carried: until
    /// the program says otherwise, the window takes nothing.
    pub(super) fn forget_drop_answer(&self) {
        self.drop_answer.store(0, Ordering::Release);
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
            pixels.resize(count, self.background());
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

    /// Asks the desktop for another size of the client area. The desktop
    /// gives what the screen has room for; the program hears of it as
    /// [`WindowEvent::Resized`].
    pub fn ask_size(&self, width: usize, height: usize) {
        desktop::post(desktop::Command::Resize {
            window: self.id,
            size: (width, height),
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
        task::wake_soon(TaskId::KERNEL);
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
        #[cfg(feature = "test-mirror")]
        match event {
            WindowEvent::MouseDown { .. } | WindowEvent::Wheel { .. } => self.timing.asked(super::timing::Input::Click),
            WindowEvent::Key(key) if key.pressed => self.timing.asked(super::timing::Input::Key),
            _ => {}
        }
        let owner = {
            let mut inbox = self.inbox.lock();
            // Only the newest position of the pointer matters, and one note
            // about a new size, or another look, is as good as several.
            match event {
                WindowEvent::MouseMove { .. } => {
                    if let Some(last @ WindowEvent::MouseMove { .. }) = inbox.events.back_mut() {
                        *last = event;
                        return;
                    }
                }
                // The same goes for where something is carried over the
                // window.
                WindowEvent::DragOver { .. } => {
                    if let Some(last @ WindowEvent::DragOver { .. }) = inbox.events.back_mut() {
                        *last = event;
                        return;
                    }
                }
                WindowEvent::Resized | WindowEvent::Appearance if inbox.events.contains(&event) => return,
                _ => {}
            }
            if inbox.events.len() >= MAX_EVENTS {
                // The program is not keeping up, and what it was sent is
                // lost. A few things it must not miss, though: the requests
                // to end, a new size, another look, how a drag went on that
                // it was told the beginning of, and Ctrl+C, which is the way
                // to stop whatever keeps it busy. Those take the place of
                // the newest event that can be done without.
                let urgent = match &event {
                    WindowEvent::Key(key) => key.is_ctrl('c'),
                    other => never_lost(other),
                };
                let replaced = inbox.events.iter().rposition(|queued| !never_lost(queued));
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

    /// Waits for the next event, `timeout_ms` milliseconds at most (without
    /// a limit, if that is `None`), and gives up as soon as `stop` says so.
    /// The calling task becomes the one that is woken when events arrive;
    /// whoever makes `stop` say so wakes it as well.
    pub fn next_event_unless(&self, timeout_ms: Option<u64>, stop: &dyn Fn() -> bool) -> Waited {
        let end = timeout_ms.map(|timeout_ms| time::ticks().saturating_add(timeout_ms.div_ceil(time::MS_PER_TICK)));
        loop {
            {
                let mut inbox = self.inbox.lock();
                inbox.taken();
                if let Some(event) = inbox.events.pop_front() {
                    return Waited::Event(event);
                }
                inbox.owner = Some(task::current());
            }
            if stop() {
                return Waited::Stopped;
            }
            match end {
                None => task::wait(),
                Some(end) => {
                    let now = time::ticks();
                    if now >= end {
                        return Waited::TimedOut;
                    }
                    task::wait_timeout((end - now) * time::MS_PER_TICK);
                }
            }
        }
    }

    /// Lets a program that draws into pixels of its own show a part of
    /// them; see [`Surface::take_over`].
    pub fn take_over(&self, rect: Rect, read: impl FnMut(usize, usize, &mut [u8]) -> bool) -> bool {
        #[cfg(feature = "test-mirror")]
        let began = super::timing::now();
        let taken = self.surface.lock().take_over(rect, read);
        #[cfg(feature = "test-mirror")]
        self.timing
            .handed_over(self.id, began, rect.w.max(0) as u64 * rect.h.max(0) as u64);
        desktop::request_redraw();
        taken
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
            // A new size is not something typed, and neither is another
            // look: the notes about them stay.
            let notes = [WindowEvent::Resized, WindowEvent::Appearance]
                .map(|note| inbox.events.iter().take(index + 1).any(|event| *event == note).then_some(note));
            inbox.events.drain(..=index);
            for note in notes.into_iter().flatten() {
                inbox.events.push_front(note);
            }
        }
        ctrl_c.is_some()
            || inbox
                .events
                .iter()
                .any(|event| matches!(event, WindowEvent::Close | WindowEvent::CloseRequest))
    }

    /// Whether [`Window::take_interrupt`] would say yes. Takes nothing out
    /// of the queue: a call of the program that waits for the network
    /// ends early by this, and the program then finds its Ctrl+C or its
    /// request to end where it was.
    pub fn wants_interrupt(&self) -> bool {
        self.inbox.lock().events.iter().any(|event| {
            matches!(event, WindowEvent::Close | WindowEvent::CloseRequest)
                || matches!(event, WindowEvent::Key(key) if key.is_ctrl('c'))
        })
    }
}
