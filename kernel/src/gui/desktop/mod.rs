//! The desktop: the background, the windows of the programs with their
//! frames, the taskbar, the menus and the mouse pointer.
//!
//! One task runs the desktop. It takes the events of the input subsystem and
//! decides what they mean: a press on a title bar moves a window, one on its
//! edge changes its size, one on the taskbar brings a window to the front or
//! opens the list of programs; everything that happens inside a window is
//! passed on to the program it belongs to. Keys go to the window in front,
//! which is the one that has the focus, except for the few that belong to
//! the desktop itself (Alt+Tab, Alt+F4, the system key).
//!
//! A window can be put into a place: all of the screen, a half or a
//! quarter. It is dragged there by its title, to the edge of the screen, or
//! sent there with the system key and an arrow, and gets back the size it
//! had when it is dragged away again. A program of the system can give its window the
//! whole screen for a while, without a title and in the place of the taskbar, which is there
//! again as soon as another window is in front or something of its own is opened.
//!
//! The taskbar has a button for each window, or, if the settings say so,
//! one for all windows of a program; such a button brings up small pictures
//! of its windows to choose from ([`super::preview`]).
//!
//! The background of the screen is the window of a program too: of the
//! Desktop, a program of the system that draws the icons there. That
//! window is as large as the part of the screen that windows can use, lies
//! behind every other, has no frame and no button on the taskbar, and is
//! not one of the windows that Alt+Tab goes through. It has the keyboard
//! when no other window is in front, after a click on it, and after
//! Ctrl+Alt+D, which also takes the other windows off the screen and, the
//! next time, brings them back. While no program has the background, it is
//! the plain colour of the desktop.
//!
//! Things are carried from one window to another with the mouse: a program
//! hands over what the user has taken hold of in its window, and from then
//! on the desktop shows it beside the pointer, tells the window under the
//! pointer that it is there, hears from it what letting go would do, and
//! gives it to the window it is let go over ([`super::carry`], and the
//! rules in `duffos_kcore::drag`).
//!
//! Drawing is done on a copy of the screen in ordinary memory (the back
//! buffer). Only the rectangles in which something changed are painted
//! again there, from what can be seen of the things behind to those in
//! front, and then copied to the framebuffer, so nothing ever flickers and
//! the framebuffer is never read.
//!
//! The parts, each a file with its types and the methods of [`Desktop`] that
//! go with it:
//!
//! * `geometry`: where everything is, what a point of the screen belongs to,
//!   and what has to be painted again,
//! * `windows`: the windows, their order, their places, and their buttons on
//!   the taskbar,
//! * `snap`: the places a window can be put in,
//! * `resolution`: another size for the screen, and what hangs on it,
//! * `menus`, `notices` and `tray`: the menus, what the user is told in panels
//!   of its own, and the right end of the taskbar,
//! * `history`: the list of what the user was told, above the clock,
//! * `keys` and `mouse`: what the keyboard and the mouse do, carrying
//!   included,
//! * `guard`: the panel in which the system asks for passwords, over all of it,
//! * `paint`: the drawing.
//!
//! Here are what the rest of the system calls, the state, and the loop that
//! keeps everything going.

/// Test builds only: tells the serial port what the desktop does, so that
/// the automated tests can follow it. Every line starts with `desktop| `.
#[cfg(feature = "test-mirror")]
macro_rules! mirror {
    ($($arg:tt)*) => {{
        // Some of them have a word for every program that is installed. Where there is no memory for that, the line is
        // missing, and the desktop goes on.
        let words = format_args!($($arg)*);
        if let Ok(line) = crate::room::text(|line| core::fmt::Write::write_fmt(line, format_args!("desktop| {words}"))) {
            crate::klog::show_aside(line)
        }
    }};
}
#[cfg(not(feature = "test-mirror"))]
macro_rules! mirror {
    ($($arg:tt)*) => {{
        let _ = format_args!($($arg)*);
    }};
}

// The modules stand below the macro because they use it.
mod geometry;
pub mod guard;
mod history;
mod keys;
mod menus;
mod mouse;
mod notices;
mod paint;
pub mod resolution;
mod snap;
mod sound;
mod tray;
mod windows;

pub use notices::{
    Notification, keep_answer, log_start, log_stop, notice, notify, notify_as, notify_from, notify_with_folder,
    notify_with_page, notify_with_recovery, withdraw, withdraw_about,
};
pub use tray::FIREWALL_PAGE;

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use duffos_fs::Timestamp;
use duffos_gfx::frame::{BORDER, BUTTON_WIDTH as TITLE_BUTTON, TITLE_HEIGHT};
use duffos_gfx::glyphs::Glyphs;
use duffos_gfx::scene::BackBuffer;
use duffos_kcore::drag;
use duffos_kcore::keyboard::{Modifiers, SystemKey};
use duffos_kcore::mouse::{Buttons, Travel};

use self::geometry::Hit;
use self::guard::Guard;
use self::history::History;
use self::menus::{MenuOwner, ProgramsMenu};
use self::mouse::{Click, Drag, Shown};
use self::notices::Toast;
use self::paint::Pointer;
use self::snap::Snapping;
use self::sound::SoundPanel;
use self::tray::{Hint, TraySign};
use self::windows::{Managed, TaskEntry};
use super::carry;
use super::fonts;
use super::icons::Icon;
use super::menu::{Menu, MenuItem};
use super::preview::Preview;
use super::theme;
use super::window::{BACKDROP_ID, Window, WindowEvent};
use crate::apps::Identity;
use crate::drivers::framebuffer::FramebufferInfo;
use crate::drivers::ps2;
use crate::input::{self, Event};
use crate::klog::log_info;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::settings::{self, Settings};
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::{fs, power, time, users};

/// Height of the taskbar.
pub const TASKBAR_HEIGHT: i32 = 44;
/// Height of the buttons on the taskbar.
const TASK_BUTTON_HEIGHT: i32 = 32;

/// The desktop sleeps this long at most, then looks whether the keyboard
/// controller has something that did not announce itself.
const IDLE_WAKEUP_MS: u64 = 250;

/// How long the pointer rests on a button that stands for several windows
/// before they are shown, in ticks.
const PREVIEW_DELAY_TICKS: u64 = time::TICK_HZ * 2 / 5;
/// How long the windows that the pointer brought up stay after the pointer
/// has left them, in ticks: long enough to get from the button to them.
const PREVIEW_LINGER_TICKS: u64 = time::TICK_HZ * 3 / 10;
/// How often the pictures of the windows are made again while they show.
const PREVIEW_REFRESH_TICKS: u64 = time::TICK_HZ;
/// The longest the desktop sleeps while it waits for one of those moments.
const HOVER_WAKEUP_MS: u64 = 50;
/// How long the pointer rests on an item of a menu before the menu of
/// that item opens, or the one of another item goes away, in ticks: long
/// enough to get from an item to its menu across the items below it.
const SUBMENU_DELAY_TICKS: u64 = time::TICK_HZ / 4;

/// The sign for a place that takes nothing of what is carried: a circle
/// with a line across.
const NO_ENTRY: &str = "tint ring 32 32 22 6, line 17 17 47 47 6";
/// How long the pointer rests on a sign of the taskbar before the sign says
/// how things stand.
const HINT_DELAY_TICKS: u64 = time::TICK_HZ * 2 / 5;

/// Slot number of the desktop's task plus one; zero while it does not run.
static DESKTOP_TASK: AtomicUsize = AtomicUsize::new(0);
/// A window has new contents for the screen.
static REDRAW: AtomicBool = AtomicBool::new(false);
/// The desktop has been asked to end.
static STOP: AtomicBool = AtomicBool::new(false);
/// The desktop has put its first picture on the screen.
static SHOWING: AtomicBool = AtomicBool::new(false);
/// How many times it has looked at everything there is to do, and shown what came of it.
static ROUNDS: AtomicU32 = AtomicU32::new(0);
/// Number of windows on the desktop.
static WINDOWS: AtomicUsize = AtomicUsize::new(0);
/// Number of windows that were ever put on the desktop.
static WINDOWS_OPENED: AtomicUsize = AtomicUsize::new(0);
/// A setting has changed: the desktop has to read the settings again.
static SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);
/// The desktop speaks another language than before.
static LANGUAGE_CHANGED: AtomicBool = AtomicBool::new(false);
/// The Menu is to list other programs than before.
static PROGRAMS_CHANGED: AtomicBool = AtomicBool::new(false);
/// Something has changed that a sign in the taskbar stands for.
static SIGNS_CHANGED: AtomicBool = AtomicBool::new(false);
/// What is on the screen can be drawn better than it was.
static PAINT_AGAIN: AtomicBool = AtomicBool::new(false);
/// Number of buttons the windows have on the taskbar.
static TASK_BUTTONS: AtomicUsize = AtomicUsize::new(0);
/// What the rest of the system asks of the desktop.
static COMMANDS: Mutex<Vec<Command>> = Mutex::new("desktop-commands", Vec::new());

/// How long somebody waits for whose command there is no memory, before the next try.
const POST_AGAIN_MS: u64 = 50;

/// Something the rest of the system asks of the desktop.
pub enum Command {
    /// Put a window on the screen, in front of the others: with the top-left
    /// corner of its frame at `at`, or wherever there is room.
    Add {
        window: Arc<Window>,
        at: Option<(i32, i32)>,
        /// The program the window belongs to.
        program: Arc<Identity>,
    },
    /// Make a window the background of the screen: behind all others,
    /// without a frame, in the part of the screen that windows can use.
    AddBackdrop {
        window: Arc<Window>,
        /// The program that draws the background.
        program: Arc<Identity>,
    },
    /// Take a window off the screen.
    Remove(u32),
    /// Bring a window to the front.
    Raise(u32),
    /// Show a menu for a window, at a point of its client area.
    Menu {
        window: u32,
        x: i32,
        y: i32,
        items: Vec<MenuItem>,
    },
    /// Give a window another size, as far as the screen has room for it:
    /// `size` is the client area its program asks for.
    Resize { window: u32, size: (usize, usize) },
    /// Give a window the whole screen, or put it back where it stood.
    FullScreen { window: u32, is_wanted: bool },
    /// There are notices that the desktop has not seen yet.
    Notices,
    /// The notice with this number was taken back.
    Withdrawn(u32),
    /// Open the list of the notices, or close it.
    History,
    /// Open the panel of the sound, above the sign that asks for it.
    Sound,
    /// Begin to carry what the program of this window has handed over
    /// ([`carry::offer`]).
    Carry(u32),
    /// The user has signed out: nothing on the screen is to say what he did.
    ForgetTheUser,
    /// Something about the size of the screen ([`resolution::try_size`]).
    Resolution(Arc<resolution::Order>),
}

fn desktop_task() -> Option<TaskId> {
    DESKTOP_TASK.load(Ordering::Acquire).checked_sub(1).map(TaskId::from_index)
}

fn wake_desktop() {
    if let Some(desktop) = desktop_task() {
        task::wake(desktop);
    }
}

/// Hands a command to the desktop. Not to be called from interrupt handlers.
///
/// Somebody counts on each of them, so where there is no memory for one more the
/// caller waits until there is. The exception is the one that says that there are
/// notices: the desktop finds those whenever it looks the next time.
pub fn post(command: Command) {
    loop {
        {
            let mut commands = COMMANDS.lock();
            if commands.try_reserve(1).is_ok() {
                commands.push(command);
                break;
            }
        }
        if matches!(command, Command::Notices) || desktop_task().is_none() {
            break;
        }
        task::sleep_ms(POST_AGAIN_MS);
    }
    wake_desktop();
}

/// Tells the desktop that a window has new contents. Called by
/// [`Window::draw`].
///
/// A program draws many small parts one after the other, and all that come within a
/// moment are to make one picture. So the program does not have to make room for the
/// desktop. As soon as it waits for something, or at the next tick, they are shown.
pub fn request_redraw() {
    REDRAW.store(true, Ordering::Release);
    if let Some(desktop) = desktop_task() {
        task::wake_soon(desktop);
    }
}

/// Tells the desktop that a window has said what letting go over it would
/// do with what is carried. Called by [`Window::set_drop_answer`].
pub fn carried_answered() {
    wake_desktop();
}

/// Has the desktop forget what the user was doing and was told, who has signed out: all his
/// windows have gone.
pub fn forget_the_user() {
    notices::forget();
    carry::forget();
    post(Command::ForgetTheUser);
}

/// Tells the desktop that a setting has changed. Called by the settings
/// service.
pub fn settings_changed() {
    SETTINGS_CHANGED.store(true, Ordering::Release);
    wake_desktop();
}

/// Tells the desktop that its texts are in another language now. Called when
/// they were read.
pub fn language_changed() {
    LANGUAGE_CHANGED.store(true, Ordering::Release);
    settings_changed();
}

/// Tells the desktop that the programs of the Menu are not the same as before.
/// Called by the program manager.
pub fn programs_changed() {
    PROGRAMS_CHANGED.store(true, Ordering::Release);
    wake_desktop();
}

/// Tells the desktop that something stands differently that has a sign in
/// the taskbar: the sign is drawn anew. Called by the network's task; does
/// not wait.
pub fn signs_changed() {
    SIGNS_CHANGED.store(true, Ordering::Release);
    wake_desktop();
}

/// Has the desktop paint the whole screen again: letters that were not at
/// hand are now. Called by [`fonts::read_wanted`].
pub fn paint_again() {
    PAINT_AGAIN.store(true, Ordering::Release);
    wake_desktop();
}

/// Asks the desktop's task to end. The screen is left as it is.
pub fn request_stop() {
    STOP.store(true, Ordering::Release);
    wake_desktop();
}

/// Whether the desktop has drawn itself on the screen.
pub fn is_showing() -> bool {
    SHOWING.load(Ordering::Acquire)
}

/// A number that is another one each time the desktop has looked at everything there is to do,
/// which it does some times in a second also if nobody does anything. The panel that asks for
/// the password of the disk counts as well. Who sees the same for long sees a desktop that
/// stands still.
pub fn rounds() -> u32 {
    ROUNDS.load(Ordering::Relaxed)
}

/// Number of windows on the desktop.
pub fn window_count() -> usize {
    WINDOWS.load(Ordering::Acquire)
}

/// Number of windows that were put on the desktop since it started.
pub fn windows_opened() -> usize {
    WINDOWS_OPENED.load(Ordering::Acquire)
}

/// Number of buttons the windows have on the taskbar.
pub fn task_button_count() -> usize {
    TASK_BUTTONS.load(Ordering::Acquire)
}

/// Size of the frame around a client area of the given size, for placing
/// windows before they are created.
pub fn frame_size(client_width: usize, client_height: usize) -> (usize, usize) {
    (
        client_width + 2 * BORDER as usize,
        client_height + TITLE_HEIGHT as usize + 2 * BORDER as usize,
    )
}

/// The part of a screen of the given size that windows can use: all of it
/// but the taskbar.
pub fn work_area(width: usize, height: usize) -> (usize, usize) {
    (width, height.saturating_sub(TASKBAR_HEIGHT as usize))
}

/// The desktop's state. Created by the boot sequence, then moved into the
/// desktop's task.
pub struct Desktop {
    fb: FramebufferInfo,
    /// The screen as it should be, and which parts of that have to be painted again.
    back: BackBuffer,
    /// Letters that were painted before.
    glyphs: Glyphs,
    /// The windows from back to front. The last one that is not minimized
    /// has the focus, unless the background has it, or one that belongs
    /// together with it ([`Managed::main`]). The window that is the
    /// background, if a program has it, is the first.
    windows: Vec<Managed>,
    /// Counts how often a window was brought to the front.
    used: u64,
    /// Number of the window that has the focus, as the windows were told.
    focus: Option<u32>,
    /// The background has the keyboard though windows are on the screen:
    /// the user clicked on it, or asked for the desktop.
    desk_focus: bool,
    /// The windows that showing the desktop took off the screen, from
    /// front to back: asking for the desktop again brings them back.
    put_away: Vec<u32>,
    pointer: (i32, i32),
    pointer_shape: Pointer,
    /// What the movements of the mouse have left over for the next one.
    travel: Travel,
    /// The buttons that are down, as the hand means them that has the mouse.
    buttons: Buttons,
    /// The mouse was in the left hand when the first of them was pressed.
    in_left_hand: bool,
    /// The modifier keys as of the last key event.
    modifiers: Modifiers,
    /// The key that opens the Menu when it is pressed alone.
    system_key: SystemKey,
    drag: Drag,
    /// The outline of the place a window is dragged to.
    snapping: Snapping,
    /// Whether the taskbar was there when the screen was last painted ([`Desktop::has_taskbar`]).
    had_taskbar: bool,
    /// What the pointer is over.
    hover: Hit,
    /// The window whose client area the pointer was last reported to.
    inside: Option<u32>,
    last_click: Option<Click>,
    /// The tick at which the event came that is being looked at.
    came: u64,
    menu: Option<(MenuOwner, Menu)>,
    /// The tick at which the pointer came to rest on an item of the menu
    /// that the menu open beside it does not belong to.
    menu_rest: Option<u64>,
    /// The pointer has not moved since the menu came up. If it lies where the menu is, it has
    /// chosen nothing there: the keys begin at the end of the menu, wherever the pointer was left.
    menu_untouched: bool,
    /// The Menu as it was made last: what is chosen there is looked up here.
    programs_menu: ProgramsMenu,
    /// The notices on the screen, the oldest first.
    toasts: Vec<Toast>,
    /// The user has moved the pointer onto one of them: they stay. (One that
    /// has come up under a pointer nobody touches goes in its time.)
    notices_held: bool,
    /// The list of the notices, while it is open.
    history: Option<History>,
    /// The panel in which it is made louder and softer, while it shows.
    sound_panel: Option<SoundPanel>,
    /// The buttons of the windows on the taskbar, from the left.
    entries: Vec<TaskEntry>,
    /// The windows a button of the taskbar has brought up.
    preview: Option<Preview>,
    /// The button for several windows the pointer has come to rest on, and
    /// the tick at which it did.
    resting: Option<(u32, u64)>,
    /// The tick at which the pointer left the windows it had brought up.
    left_preview: Option<u64>,
    /// A round of Alt+Tab that is under way: the windows from front to back
    /// as they stood when it began (with whether each was minimized), and
    /// the one the round has arrived at.
    switching: Option<(Vec<(u32, bool)>, usize)>,
    /// How many windows were given a place by the desktop.
    cascade: usize,
    /// The time the taskbar shows.
    clock: Timestamp,
    clock_read: u64,
    /// The tick at which somebody has last touched the keyboard or the mouse, or at which the
    /// screen was locked because nobody had.
    touched: u64,
    /// The settings as the desktop last read them.
    settings: Settings,
    /// What is carried from one window to another: whose answer counts and
    /// who is told what.
    carry: drag::Drag,
    /// What is shown of it beside the pointer, while it is carried.
    carried: Option<Shown>,
    /// The sign for a place that takes nothing.
    no_entry: Icon,
    /// The signs in the taskbar, from the clock to the left, as they were
    /// last read.
    signs: Vec<Box<dyn TraySign>>,
    /// The tick at which the pointer came to rest on one of them.
    sign_rest: Option<u64>,
    /// What a sign says, while it says it.
    hint: Option<Hint>,
    /// The panel in which the system asks for something.
    guard: Guard,
    /// The desktop is there for that panel alone: the real one has not started yet.
    is_alone: bool,
    /// What comes back if the size of the screen that is being tried does not stay.
    old_size: Option<resolution::Old>,
}

impl Desktop {
    /// A desktop for the given screen, without windows. Returns `None` if
    /// there is not enough memory for the copy of the screen.
    pub fn new(fb: FramebufferInfo) -> Option<Self> {
        let settings = settings::get();
        theme::use_palette(settings.theme, settings.accent);
        let back = BackBuffer::new(fb.width, fb.height, theme::backdrop(settings.backdrop).to_native())?;
        Some(Self {
            fb,
            back,
            glyphs: Glyphs::for_memory(phys::frame_counts().1 as u64 * PAGE_SIZE),
            windows: Vec::new(),
            used: 0,
            focus: None,
            desk_focus: false,
            put_away: Vec::new(),
            pointer: (fb.width as i32 / 2, fb.height as i32 / 2),
            pointer_shape: Pointer::Arrow,
            travel: Travel::default(),
            buttons: Buttons::NONE,
            in_left_hand: false,
            modifiers: Modifiers::default(),
            system_key: SystemKey::default(),
            drag: Drag::None,
            snapping: Snapping::default(),
            had_taskbar: true,
            hover: Hit::Background,
            inside: None,
            last_click: None,
            came: 0,
            menu: None,
            menu_rest: None,
            menu_untouched: false,
            programs_menu: ProgramsMenu::default(),
            toasts: Vec::new(),
            notices_held: false,
            history: None,
            sound_panel: None,
            entries: Vec::new(),
            preview: None,
            resting: None,
            left_preview: None,
            switching: None,
            cascade: 0,
            clock: fs::clock(),
            clock_read: time::ticks(),
            touched: time::ticks(),
            settings,
            carry: drag::Drag::new(),
            carried: None,
            // The cross that closes a window stands in if the drawing
            // cannot be kept.
            no_entry: Icon::from_description(NO_ENTRY).unwrap_or(Icon::Close),
            signs: tray::signs(),
            sign_rest: None,
            hint: None,
            guard: Guard::default(),
            is_alone: false,
            old_size: None,
        })
    }

    // --- Commands -------------------------------------------------------------

    fn run_commands(&mut self) {
        let commands = core::mem::take(&mut *COMMANDS.lock());
        for command in commands {
            match command {
                Command::Add { window, at, program } => self.add_window(window, at, program),
                Command::AddBackdrop { window, program } => self.add_backdrop(window, program),
                Command::Remove(id) => self.remove_window(id),
                Command::Raise(id) => self.activate(id),
                Command::Menu { window, x, y, items } => {
                    if let Some(index) = self.index_of(window) {
                        #[cfg(feature = "test-mirror")]
                        self.windows[index].window.timing.answered();
                        if self.guard.is_open() {
                            // Nothing was chosen in it.
                            self.windows[index].window.send(WindowEvent::Menu(None));
                            continue;
                        }
                        let client = self.windows[index].client();
                        self.open_menu(MenuOwner::Window(window), items, client.x + x, client.y + y, false);
                    }
                }
                Command::Resize { window, size } => self.resize_window(window, size),
                Command::FullScreen { window, is_wanted } => self.fill_screen(window, is_wanted),
                Command::Notices => self.update_notices(),
                Command::Withdrawn(number) => {
                    mirror!("notice {number}: taken back");
                    self.update_notices();
                }
                Command::History if self.guard.is_open() => {}
                Command::History => self.toggle_history(false),
                Command::Sound => self.open_sound(),
                Command::Carry(id) => self.begin_carry(id),
                Command::ForgetTheUser => {
                    self.make_way();
                    self.update_notices();
                }
                Command::Resolution(order) => self.follow_order(&order),
            }
        }
    }

    // --- Keeping up with the windows and the clock ------------------------------

    /// Finds out which windows have new contents or a new title.
    fn collect_window_damage(&mut self) {
        for index in 0..self.windows.len() {
            let managed = &self.windows[index];
            let dirty = managed.window.with_surface(|surface| surface.take_dirty());
            let client = managed.client();
            let version = managed.window.title_version();
            if version != managed.title_version {
                let title = managed.window.title();
                let bar = managed.title_bar();
                let managed = &mut self.windows[index];
                managed.title = title;
                managed.title_version = version;
                // The background has no title bar and no button.
                if managed.backdrop {
                    continue;
                }
                if !managed.minimized {
                    self.add_damage(bar);
                }
                self.damage_taskbar();
                // The title is in the preview as well, if one shows.
                self.sync_preview();
            }
            if !self.windows[index].minimized {
                for part in dirty.parts() {
                    self.damage_seen(index, part.translate(client.x, client.y).intersect(&client));
                }
            }
        }
        // A program may have changed the shape of the pointer.
        self.refresh_hover();
    }

    fn tick(&mut self) {
        let now = time::ticks();
        if now.saturating_sub(self.clock_read) >= time::TICK_HZ {
            self.clock_read = now;
            let clock = fs::clock();
            if (clock.minute, clock.hour, clock.day) != (self.clock.minute, self.clock.hour, self.clock.day) {
                // Not the minute after the one that showed: the clock was
                // set from the network, or goes by the computer's again, or
                // summer time has begun or ended.
                let of_the_day = |time: &Timestamp| u32::from(time.hour) * 60 + u32::from(time.minute);
                let jumped = of_the_day(&clock) != (of_the_day(&self.clock) + 1) % (24 * 60);
                // The signs stand where the clock begins.
                self.add_damage(self.tray_rect());
                let same_day =
                    (clock.year, clock.month, clock.day) == (self.clock.year, self.clock.month, self.clock.day);
                self.clock = clock;
                self.add_damage(self.tray_rect());
                if jumped {
                    let (date, time) = self.clock_text();
                    mirror!("clock shows {date} {time}");
                }
                // What was told today was told yesterday.
                if !same_day {
                    self.lay_out_history();
                }
            }
        }
        self.notices_pass();
        self.sound_passes();
        self.lock_when_idle(now);

        self.follow_edge();

        // The pointer has rested on an item of a menu: the menu of that
        // item opens, or the one of another item goes away.
        if let Some(since) = self.menu_rest
            && now.saturating_sub(since) >= SUBMENU_DELAY_TICKS
        {
            self.menu_rest = None;
            self.submenu_follows();
        }

        // The pointer has rested on a sign: the sign says how things
        // stand.
        if let Some(since) = self.sign_rest
            && now.saturating_sub(since) >= HINT_DELAY_TICKS
        {
            self.sign_rest = None;
            if self.menu.is_none()
                && self.history.is_none()
                && self.sound_panel.is_none()
                && self.drag == Drag::None
                && let Hit::Sign(sign) = self.hover
            {
                self.show_hint(sign);
            }
        }

        // The pointer has rested on a button that stands for several
        // windows: they are shown, unless something else is going on.
        if let Some((key, since)) = self.resting
            && now.saturating_sub(since) >= PREVIEW_DELAY_TICKS
        {
            self.resting = None;
            let program = self.entry_position(key).map(|position| &self.entries[position].program);
            let free = self.menu.is_none()
                && self.history.is_none()
                && self.sound_panel.is_none()
                && self.drag == Drag::None
                && self
                    .preview
                    .as_ref()
                    .is_none_or(|preview| !preview.pinned && Some(&preview.program) != program);
            if free {
                self.open_preview(key, false);
            }
        }
        if self.carry.is_carrying() {
            if power::is_requested() {
                self.call_off_carry("the system is shutting down");
            } else {
                self.carry_rested();
            }
        }
        // What the windows show changes; so do their pictures.
        let refreshed = self
            .preview
            .as_mut()
            .filter(|preview| now.saturating_sub(preview.made) >= PREVIEW_REFRESH_TICKS)
            .map(|preview| (preview.refresh(), preview.rect));
        if let Some((true, rect)) = refreshed {
            self.add_damage(rect);
        }
        self.tick_guard();
        // Windows that the pointer brought up go a moment after the pointer
        // has left them and their button.
        if let Some(program) = self.preview.as_ref().filter(|preview| !preview.pinned).map(|preview| preview.program.clone()) {
            let over = match self.hover {
                Hit::Preview(_) => true,
                Hit::TaskButton(key) => self
                    .entry_position(key)
                    .is_some_and(|position| self.entries[position].program == program && self.entries[position].many()),
                _ => false,
            };
            match (over, self.left_preview) {
                (true, _) => self.left_preview = None,
                (false, None) => self.left_preview = Some(now),
                (false, Some(since)) if now.saturating_sub(since) >= PREVIEW_LINGER_TICKS => self.close_preview(),
                (false, Some(_)) => {}
            }
        }
    }

    /// Locks the screen if nobody has touched the keyboard or the mouse for as long as the user
    /// has said. Whoever has no password would stand before a door that opens to everybody.
    fn lock_when_idle(&mut self, now: u64) {
        let after = u64::from(settings::lock_after_minutes()) * 60 * time::TICK_HZ;
        if after == 0 || now.saturating_sub(self.touched) < after {
            return;
        }
        // The next look is after as long again: it may be locked already, or not be possible.
        self.touched = now;
        if !self.guard.is_full() && users::signed_in().is_some_and(|user| user.password.hash().is_some()) {
            let minutes = settings::lock_after_minutes() as usize;
            log_info!("Nobody has touched the keyboard or the mouse for {}", users::count(minutes, "minute", "minutes"));
            users::session::lock();
        }
    }

    /// Shows what the settings say if they have changed.
    fn follow_settings(&mut self) {
        if SETTINGS_CHANGED.swap(false, Ordering::AcqRel) {
            self.apply_settings();
        }
    }

    /// Reads the settings again and shows what they say. An open menu stays,
    /// unless it would have other items now or say them otherwise.
    fn apply_settings(&mut self) {
        let before = core::mem::replace(&mut self.settings, settings::get());
        let is_as_loud = Settings { sound: before.sound, ..self.settings };
        if is_as_loud == before && before.sound != self.settings.sound && !LANGUAGE_CHANGED.load(Ordering::Acquire) {
            // How loud it is, is changed often, and only its sign and its panel show it.
            self.read_signs();
            return;
        }
        self.dismiss_preview();
        if LANGUAGE_CHANGED.swap(false, Ordering::AcqRel) || before.shortcut_hints != self.settings.shortcut_hints {
            self.close_menu(None);
            self.reword_programs_menu();
        }
        // The menu of the background says whether its icons show.
        if before.desktop_icons != self.settings.desktop_icons
            && matches!(self.menu, Some((MenuOwner::Window(BACKDROP_ID), _)))
        {
            self.close_menu(None);
        }
        // There may be no button any more for all windows of a program.
        if before.group_windows != self.settings.group_windows && matches!(self.menu, Some((MenuOwner::Group(_), _))) {
            self.close_menu(None);
        }
        theme::use_palette(self.settings.theme, self.settings.accent);
        // The language may be another one, and with it the name of a program
        // that has given its window no other title.
        for managed in &mut self.windows {
            managed.title = managed.window.title();
        }
        self.rebuild_entries();
        self.drop_hint();
        self.sign_rest = None;
        self.read_signs();
        // The mark in an open menu stays where the user has put it.
        if self.menu.is_none() {
            self.hover = Hit::Background;
        }
        self.add_damage(self.screen());
        self.refit_guard();
        self.update_notices();
        // Programs draw themselves: each is told if things are to look
        // otherwise. The one that draws the background shows two settings
        // more, and does not have to find out by itself.
        for managed in &self.windows {
            managed.window.follow_look();
        }
        let of_background = |settings: &Settings| (settings.backdrop, settings.desktop_icons);
        if of_background(&before) != of_background(&self.settings)
            && let Some(background) = self.windows.iter().find(|managed| managed.backdrop)
        {
            background.window.send(WindowEvent::Appearance);
        }
    }

    /// Runs the desktop until [`request_stop`] is called.
    pub fn run(mut self) {
        DESKTOP_TASK.store(task::current().index() + 1, Ordering::Release);
        input::set_consumer(Some(task::current()));
        fonts::set_up();
        self.add_damage(self.screen());
        let mut last_poll = time::ticks();
        // A time server answered before the desktop was there: the clock
        // begins with the time from the network.
        if matches!(crate::net::info().clock, crate::net::ClockNow::Set { .. }) {
            let (date, time) = self.clock_text();
            mirror!("clock shows {date} {time}, from the network");
        }

        while !STOP.load(Ordering::Acquire) {
            if !self.is_alone {
                self.run_commands();
            }
            self.follow_guard();
            // Before the keys that were pressed after it was changed: a menu that they open
            // speaks the new language already, and stays.
            self.follow_settings();
            // The keys that wait in the queue are for the window that is in
            // front now, also when it has only just been put there.
            self.update_focus();
            while let Some((event, came, turns)) = input::pop() {
                self.touched = time::ticks();
                self.came = came;
                match event {
                    Event::Key(key) => {
                        // Or when Alt+Tab or a click has put it there that waited in the queue
                        // together with this key.
                        if key.pressed {
                            self.update_focus();
                        }
                        self.on_key(key);
                    }
                    Event::Mouse(packet) => {
                        #[cfg(feature = "test-mirror")]
                        super::timing::pointer_moved();
                        self.on_mouse(packet, turns);
                    }
                    Event::Touchpad(packet) => {
                        #[cfg(feature = "test-mirror")]
                        super::timing::pointer_moved();
                        self.on_touchpad(packet, turns);
                    }
                    Event::Pointer(packet) => {
                        #[cfg(feature = "test-mirror")]
                        super::timing::pointer_moved();
                        self.on_pointer(packet);
                    }
                    Event::Control(control) => self.on_control(control),
                }
            }
            #[cfg(feature = "test-mirror")]
            let on_the_way = super::timing::on_the_way();
            // Behind a full panel nobody looks at the windows until it has gone.
            if !self.guard.is_full() && REDRAW.swap(false, Ordering::AcqRel) {
                self.collect_window_damage();
            }
            self.follow_settings();
            if PROGRAMS_CHANGED.swap(false, Ordering::AcqRel) {
                self.follow_programs();
            }
            if SIGNS_CHANGED.swap(false, Ordering::AcqRel) {
                self.read_signs();
            }
            if PAINT_AGAIN.swap(false, Ordering::AcqRel) {
                self.add_damage(self.screen());
            }
            self.hear_answer();
            self.tick();
            self.update_focus();
            self.follow_taskbar();
            #[cfg(feature = "test-mirror")]
            let frame = self.has_news().then(super::timing::now);
            self.update_screen();
            self.guard.is_shown();
            #[cfg(feature = "test-mirror")]
            if let Some(began) = frame {
                super::timing::FRAMES.add(super::timing::now().wrapping_sub(began));
            }
            #[cfg(feature = "test-mirror")]
            super::timing::arrived(on_the_way);
            SHOWING.store(true, Ordering::Release);
            ROUNDS.fetch_add(1, Ordering::Relaxed);
            #[cfg(feature = "fails-at-start")]
            crate::start::failure::fail_after_the_desktop();
            // A letter was drawn whose font file is still on the disk:
            // the task that looks after the system reads it.
            if fonts::are_wanted() {
                task::wake_soon(TaskId::KERNEL);
            }

            let now = time::ticks();
            if now.saturating_sub(last_poll) * time::MS_PER_TICK >= IDLE_WAKEUP_MS {
                last_poll = now;
                ps2::poll();
            }
            // The pointer has come to rest on a button, or has left what
            // the button brought up: what follows from that is due soon.
            // So is what resting on the taskbar with something carried
            // brings, the menu of an item the pointer rests on, and the
            // outline at an edge of the screen.
            let soon = self.resting.is_some()
                || self.left_preview.is_some()
                || self.carry.is_carrying()
                || self.menu_rest.is_some()
                || self.sign_rest.is_some()
                || self.snapping.is_waiting();
            task::wait_timeout(if soon { HOVER_WAKEUP_MS } else { IDLE_WAKEUP_MS });
        }

        input::set_consumer(None);
        SHOWING.store(false, Ordering::Release);
        DESKTOP_TASK.store(0, Ordering::Release);
        self.wipe_guard();
        if self.is_alone {
            // What was asked of the desktop is for the one that comes.
            return;
        }
        guard::end();
        // Commands that came too late are dropped with their windows.
        COMMANDS.lock().clear();
        carry::set_holder(None);
        carry::forget();
    }
}
