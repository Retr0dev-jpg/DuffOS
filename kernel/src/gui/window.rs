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

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use duffos_gfx::damage::{Changes, Damage};
use duffos_gfx::inbox::{Queue, Wishes};
pub use duffos_gfx::window::{Cursor, Media, MouseButton, WindowEvent};
use duffos_kcore::drag::Effect;
use duffos_kcore::settings::{Accent, Theme};
use duffos_lang::tr_name;

use super::canvas::{Canvas, Rect};
use super::desktop;
use super::icons::Icon;
use super::menu::MenuItem;
use super::theme;
use crate::arch::cpu;
use crate::clipboard;
use crate::drivers::framebuffer::Color;
use crate::klog::test_line;
use crate::room;
use crate::settings;
use crate::sync::{Mutex, SpinLock, WaitList};
use crate::task::{self, TaskId};
use crate::time;

/// So many parts of a client area are looked after by themselves.
const DIRTY_PARTS: usize = 8;
/// So many pixels of a picture are read at a time, which have room on the stack.
const PIXELS_AT_ONCE: usize = 512;

/// The pixels of a client area.
pub struct Surface {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    /// The parts that changed since the desktop last copied them to the screen.
    dirty: Damage<DIRTY_PARTS>,
}

impl Surface {
    /// A canvas for drawing on the whole client area.
    pub fn canvas(&mut self) -> Canvas<'_> {
        Canvas::from_slice(&mut self.pixels, self.width, self.height, self.width)
    }

    /// Takes note that all of it has to be copied to the screen.
    fn mark_all(&mut self) {
        self.dirty.add(Rect::new(0, 0, self.width as i32, self.height as i32));
    }

    /// Returns the parts that have to be copied to the screen and forgets them.
    pub fn take_dirty(&mut self) -> Damage<DIRTY_PARTS> {
        core::mem::take(&mut self.dirty)
    }

    /// Whether there are any.
    #[cfg(feature = "check-painting")]
    pub fn has_changed(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Takes over a rectangle of a picture of the client area that somebody
    /// else holds: `read` is handed the place in that picture (row and
    /// first column) and room for the pixels from there on, as bytes. What of
    /// the rectangle lies outside the client area is left out, and what shows
    /// already is not taken for a change: many programs hand over all of their
    /// picture for a letter that was typed. Returns `false` as soon as `read`
    /// does; what came before that was taken over.
    pub fn take_over(&mut self, rect: Rect, mut read: impl FnMut(usize, usize, &mut [u8]) -> bool) -> bool {
        let bounds = Rect::new(0, 0, self.width as i32, self.height as i32);
        let rect = rect.intersect(&bounds);
        if rect.is_empty() {
            return true;
        }
        // The program has named the place that is written to.
        cpu::speculation_barrier();
        let mut changes = Changes::new(&mut self.dirty);
        let mut room = [0; PIXELS_AT_ONCE];
        for row in rect.y as usize..rect.bottom() as usize {
            for left in (rect.x as usize..rect.right() as usize).step_by(PIXELS_AT_ONCE) {
                let new = &mut room[..PIXELS_AT_ONCE.min(rect.right() as usize - left)];
                // SAFETY: the bytes are those of the pixels borrowed above, four
                // for each, and every value of a byte is a value of a pixel.
                let bytes = unsafe { core::slice::from_raw_parts_mut(new.as_mut_ptr().cast::<u8>(), new.len() * 4) };
                if !read(row, left, bytes) {
                    return false;
                }
                let first = row * self.width + left;
                changes.put(left as i32, row as i32, &mut self.pixels[first..first + new.len()], new);
            }
        }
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

/// The events that wait for the program.
struct Inbox {
    queue: Queue,
    /// The tick at which the first of them came.
    since: u64,
}

/// What all windows of a program have in common.
struct Common {
    /// The threads of the program that wait for something to happen to one of
    /// them, or to any.
    readers: WaitList,
    /// Those that wait for something else, and are to stop when the user wants the program to
    /// ([`Window::wants_interrupt`]).
    others: WaitList,
    /// The tick at which the program last looked whether something has.
    came: AtomicU64,
    /// The number of the window whose events a thread has last waited for, or [`ANY`].
    waits_for: AtomicU32,
}

/// What [`Common::waits_for`] says of a thread that waits for the events of all windows.
const ANY: u32 = u32::MAX;

impl Common {
    /// Waits until `take` finds something that has happened to the window with the
    /// number `window`, or to any by [`ANY`], `timeout_ms` milliseconds at most
    /// (without a limit, if that is `None`), and gives up as soon as `stop` says so.
    /// The calling task is one of those that are woken when events arrive; whoever
    /// makes `stop` say so wakes it as well.
    fn wait<T>(
        &self,
        window: u32,
        timeout_ms: Option<u64>,
        stop: &dyn Fn() -> bool,
        take: impl Fn() -> Option<T>,
    ) -> Waited<T> {
        self.waits_for.store(window, Ordering::Relaxed);
        let end = timeout_ms.map(|timeout_ms| time::ticks().saturating_add(timeout_ms.div_ceil(time::MS_PER_TICK)));
        let waited = loop {
            self.readers.enter();
            self.came.store(time::ticks(), Ordering::Relaxed);
            if let Some(taken) = take() {
                break Waited::Event(taken);
            }
            if stop() {
                break Waited::Stopped;
            }
            match end {
                None => task::wait(),
                Some(end) => {
                    let now = time::ticks();
                    if now >= end {
                        break Waited::TimedOut;
                    }
                    task::wait_timeout(time::ms_of(end - now));
                }
            }
        };
        self.readers.leave();
        waited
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

/// What a wait for an event came to; see [`Window::next_event_unless`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited<T> {
    Event(T),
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

/// Counts what has happened to windows, all of them together: the order in which
/// it did ([`Window::next_event_of_all`]).
static HAPPENED: AtomicU64 = AtomicU64::new(0);
/// Gives every window a number of its own, counted from 1.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// How many there are of [`Further`].
static FURTHER: AtomicUsize = AtomicUsize::new(0);
/// Windows besides the main windows that all programs together can have open at the
/// same time.
const MAX_FURTHER: usize = 24;

/// The right to one more window besides the main windows. Each one has it for as long as
/// there is memory with its picture, which may be a moment longer than it is on the
/// screen: a program that opens and closes one after the other gets no more memory
/// that way.
pub struct Further(());

impl Further {
    /// `None` if there are [`MAX_FURTHER`] already.
    pub fn take() -> Option<Self> {
        let more = |count| (count < MAX_FURTHER).then_some(count + 1);
        FURTHER.fetch_update(Ordering::Relaxed, Ordering::Relaxed, more).ok().map(|_| Self(()))
    }
}

impl Drop for Further {
    fn drop(&mut self) {
        FURTHER.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The number of the next window. It is taken only when the window is made.
fn next_id() -> u32 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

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
    /// What it shares with the other windows of its program.
    common: Arc<Common>,
    /// The number of the main window of its program, if it is a tool of that one. For a panel of
    /// the system in which the user answers another program, that of a window of the other program.
    tool_of: Option<u32>,
    /// The program has closed it. (The main window goes with its program.)
    closed: AtomicBool,
    /// It counts among the further windows, if it is not a main window.
    place: Option<Further>,
    /// The program holds work that is not saved.
    unsaved: AtomicBool,
    close: AtomicU8,
    cursor: AtomicU8,
    /// What the program says letting go would do with what is carried over
    /// the window: the place of an [`Effect`] in [`EFFECTS`].
    drop_answer: AtomicU8,
    /// What was on the clipboard when the user last pasted into the window, as the clipboard
    /// counts that, or zero.
    pasted: AtomicU64,
    /// What the program was to open each time it was started again while this
    /// window was there, until the program has asked for it.
    asked: Mutex<Wishes>,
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
    /// for the pixels, or only what a program would have to go for. Its title is the name of the program until the program
    /// gives it another. If it is a panel of a window of another program, `panel_of`
    /// is the number of that.
    pub fn new(
        program: &str,
        icon: Icon,
        size: (usize, usize),
        min_size: (usize, usize),
        background: Color,
        panel_of: Option<u32>,
    ) -> Option<Arc<Self>> {
        let mut window = Self::make(next_id, program, icon, size, min_size, background)?;
        window.tool_of = panel_of;
        Some(Arc::new(window))
    }

    /// Creates another window for the program that has this one, in the same way.
    /// It is a tool of this one if `is_tool` says so: the desktop keeps the two
    /// together.
    pub fn another(
        &self,
        place: Further,
        program: &str,
        size: (usize, usize),
        min_size: (usize, usize),
        background: Color,
        is_tool: bool,
    ) -> Option<Arc<Self>> {
        let mut window = Self::make(next_id, program, self.icon, size, min_size, background)?;
        window.common = self.common.clone();
        window.tool_of = is_tool.then_some(self.id);
        window.place = Some(place);
        Some(Arc::new(window))
    }

    /// Creates the window that is the background of the screen: `size` is
    /// the part of the screen that windows can use. It has the number
    /// [`BACKDROP_ID`] and never another size than this.
    pub fn new_backdrop(program: &str, icon: Icon, size: (usize, usize), background: Color) -> Option<Arc<Self>> {
        Self::make(|| BACKDROP_ID, program, icon, size, size, background).map(Arc::new)
    }

    fn make(
        id: impl FnOnce() -> u32,
        program: &str,
        icon: Icon,
        (width, height): (usize, usize),
        min_size: (usize, usize),
        background: Color,
    ) -> Option<Self> {
        let count = width.checked_mul(height)?;
        let mut pixels = room::list(count).ok()?;
        pixels.resize(count, background.to_native());
        let mut surface = Surface { pixels, width, height, dirty: Damage::new() };
        surface.mark_all();
        Some(Self {
            id: id(),
            icon,
            background,
            min_size,
            title: Mutex::new("window-title", Title::Program(String::from(program))),
            title_version: AtomicU32::new(0),
            surface: Mutex::new("window-surface", surface),
            inbox: SpinLock::new("window-inbox", Inbox { queue: Queue::new(), since: 0 }),
            common: Arc::new(Common {
                readers: WaitList::new(),
                others: WaitList::new(),
                came: AtomicU64::new(0),
                waits_for: AtomicU32::new(ANY),
            }),
            tool_of: None,
            closed: AtomicBool::new(false),
            place: None,
            unsaved: AtomicBool::new(false),
            close: AtomicU8::new(CLOSE_IDLE),
            cursor: AtomicU8::new(0),
            drop_answer: AtomicU8::new(0),
            pasted: AtomicU64::new(0),
            asked: Mutex::new("window-asked", Wishes::default()),
            look: AtomicU32::new(settings::appearance().changes),
            colours: AtomicU8::new(COLOURS_UNKNOWN),
            #[cfg(feature = "test-mirror")]
            timing: super::timing::WindowTiming::new(),
        })
    }

    /// The number of the window, which no other window ever had.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The number of the window it is a tool of, if it is one.
    pub(super) fn tool_of(&self) -> Option<u32> {
        self.tool_of
    }

    /// The number that it has in common with all windows that come and go with it: that of the window
    /// it is a tool of, or its own.
    pub fn group(&self) -> u32 {
        self.tool_of.unwrap_or(self.id)
    }

    /// Whether it is a panel in front of a window of another program.
    pub(super) fn is_panel(&self) -> bool {
        self.is_main() && self.tool_of.is_some()
    }

    /// Whether it is the main window of its program.
    pub(super) fn is_main(&self) -> bool {
        self.place.is_none()
    }

    /// The program closes the window: whoever waits for its events waits for
    /// nothing. The desktop takes it off the screen when it is told to.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.common.readers.wake_all();
    }

    /// Whether the program has closed the window.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// The program of the window was started again, to open `what`: keeps
    /// that for the program, behind what it has not asked for yet, and tells it.
    pub fn ask_again(&self, what: &str) {
        let mut asked = self.asked.lock();
        asked.add(String::from(what));
        // Each text belongs to one event.
        if !self.send(WindowEvent::Again) {
            asked.take_back();
        }
    }

    /// The first of what [`Window::ask_again`] has kept and the program has not taken yet. It is
    /// taken if it has no more than `room` bytes. That is one step: of two threads that ask at the
    /// same time each gets another one.
    pub fn take_asked(&self, room: u64) -> Option<String> {
        let mut asked = self.asked.lock();
        let first = asked.first()?.clone();
        if first.len() as u64 <= room {
            asked.taken();
        }
        Some(first)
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
            surface.mark_all();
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

    /// The user has pressed a key that pastes, or has chosen something in a menu of the window: then
    /// the program may have files that are on the clipboard now. What the items of its menus mean only the
    /// program knows.
    pub(super) fn may_paste(&self) {
        self.pasted.store(clipboard::read(|_, change| change), Ordering::Release);
    }

    /// Whether the user has pasted what the clipboard holds since its change with this number.
    pub fn has_pasted(&self, change: u64) -> bool {
        self.pasted.load(Ordering::Acquire) == change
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
            let Ok(mut pixels) = room::list(count) else {
                return false;
            };
            pixels.resize(count, self.background());
            let kept_width = surface.width.min(width);
            for row in 0..surface.height.min(height) {
                pixels[row * width..row * width + kept_width]
                    .copy_from_slice(&surface.pixels[row * surface.width..row * surface.width + kept_width]);
            }
            surface.pixels = pixels;
            surface.width = width;
            surface.height = height;
            surface.dirty = Damage::new();
            surface.mark_all();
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

    /// Asks the desktop for the whole screen, or to be put back where the window stood. The program
    /// hears of it as [`WindowEvent::Resized`].
    pub fn ask_full_screen(&self, is_wanted: bool) {
        desktop::post(desktop::Command::FullScreen { window: self.id, is_wanted });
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

    /// Queues an event for the program and wakes it. Called by the desktop, and
    /// for what a thread of the program itself posts. Returns whether it stands in
    /// the queue as an event of its own ([`Queue::add`]).
    pub fn send(&self, event: WindowEvent) -> bool {
        #[cfg(feature = "test-mirror")]
        match event {
            WindowEvent::MouseDown { .. } | WindowEvent::Wheel { .. } => self.timing.asked(super::timing::Input::Click),
            WindowEvent::Key(key) if key.pressed => self.timing.asked(super::timing::Input::Key),
            _ => {}
        }
        {
            let mut inbox = self.inbox.lock();
            let is_first = inbox.queue.is_empty();
            // Counted with the queue in hand, so that the numbers in it grow.
            if !inbox.queue.add(HAPPENED.fetch_add(1, Ordering::Relaxed), event) {
                return false;
            }
            if is_first {
                inbox.since = time::ticks();
            }
        }
        self.common.readers.wake_all();
        if self.common.others.is_anybody_there() && self.wants_interrupt() {
            self.common.others.wake_all();
        }
        true
    }

    /// The threads that are woken when something happens to a window of the program.
    pub fn waiting(&self) -> &WaitList {
        &self.common.readers
    }

    /// The threads that wait for something else than a window, and are woken when the user wants the
    /// program to stop what it is doing.
    pub fn told_to_stop(&self) -> &WaitList {
        &self.common.others
    }

    /// Whether events wait. The program has asked for them by that. With `is_only` it waits for
    /// those of no other window.
    pub fn has_events(&self, is_only: bool) -> bool {
        self.common.waits_for.store(if is_only { self.id } else { ANY }, Ordering::Relaxed);
        self.common.came.store(time::ticks(), Ordering::Relaxed);
        !self.inbox.lock().queue.is_empty()
    }

    /// Waits for the next event, `timeout_ms` milliseconds at most (without
    /// a limit, if that is `None`), and gives up as soon as `stop` says so, or
    /// the window is closed.
    pub fn next_event_unless(&self, timeout_ms: Option<u64>, stop: &dyn Fn() -> bool) -> Waited<WindowEvent> {
        self.common.wait(self.id, timeout_ms, &|| self.is_closed() || stop(), || self.inbox.lock().queue.take())
    }

    /// Waits in the same way for the next event of any window of the program, of
    /// which this is one, and says which it is about. `all` names them, and is
    /// asked in every round, because they come and go. If events wait in several,
    /// the one that has waited for the longest time is taken: what has happened
    /// first comes first.
    pub fn next_event_of_all<All: Iterator<Item = Arc<Self>>>(
        &self,
        all: impl Fn() -> All,
        timeout_ms: Option<u64>,
        stop: &dyn Fn() -> bool,
    ) -> Waited<(u32, WindowEvent)> {
        self.common.wait(ANY, timeout_ms, stop, || {
            loop {
                let waiting = |window: Arc<Self>| window.inbox.lock().queue.oldest().map(|number| (number, window.clone()));
                let (_, window) = all().filter_map(waiting).min_by_key(|(number, _)| *number)?;
                // Another thread may have been faster. Then there is another
                // one that has waited for the longest time.
                let taken = window.inbox.lock().queue.take();
                if let Some(event) = taken {
                    return Some((window.id, event));
                }
            }
        })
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
    /// most likely stopped working. It has not if it came for the events of
    /// another window of its own, or waits for them this moment: a question in one
    /// of them keeps a program from the others for as long as the user thinks.
    pub fn unanswered_ms(&self) -> u64 {
        let since = {
            let inbox = self.inbox.lock();
            if inbox.queue.is_empty() {
                return 0;
            }
            inbox.since
        };
        if self.common.readers.is_anybody_there() {
            return 0;
        }
        time::ticks().saturating_sub(since.max(self.common.came.load(Ordering::Relaxed))) * time::MS_PER_TICK
    }

    /// The number of the window that the program waits for this moment, if that is another one
    /// of its own: most likely the user has a question to answer there, and until then
    /// nothing goes on in this one.
    pub fn waits_for_another(&self) -> Option<u32> {
        let window = self.common.waits_for.load(Ordering::Relaxed);
        (window != ANY && window != self.id && self.common.readers.is_anybody_there()).then_some(window)
    }

    /// Looks through the queued events for a request to stop what the
    /// program is doing; see [`Queue::take_interrupt`].
    pub fn take_interrupt(&self) -> bool {
        self.common.came.store(time::ticks(), Ordering::Relaxed);
        self.inbox.lock().queue.take_interrupt()
    }

    /// Whether [`Window::take_interrupt`] would say yes. Takes nothing out
    /// of the queue: a call of the program that waits for the network
    /// ends early by this, and the program then finds its Ctrl+C or its
    /// request to end where it was.
    pub fn wants_interrupt(&self) -> bool {
        self.inbox.lock().queue.wants_interrupt()
    }
}
