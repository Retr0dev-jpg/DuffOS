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
//! again there, from back to front, and then copied to the framebuffer, so
//! nothing ever flickers.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_fs::Timestamp;
use duffos_kcore::drag::{self, Effect, Over, Rested, Step, Steps};
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};
use duffos_kcore::mouse::{Buttons, MousePacket};
use duffos_net::State as NetState;
use duffos_registry::programs;

use super::canvas::{Canvas, Corners, Rect};
use super::carry;
use super::font::{self, CELL_W, Weight};
use super::icons::{self, Icon};
use super::menu::{Menu, MenuItem};
use super::painter::{Painter, text_y};
use super::preview::{Preview, Spot};
use super::theme;
use super::window::{BACKDROP_ID, Cursor, MouseButton, Window, WindowEvent};
use crate::apps::{self, Identity};
use crate::drivers::framebuffer::{Color, FramebufferInfo};
use crate::drivers::ps2;
use crate::input::{self, Event};
use crate::power::{self, Action};
use crate::settings::{self, Settings};
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::{fs, time};

/// Width of the line around a window.
const BORDER: i32 = 1;
/// Height of the title bar.
const TITLE_HEIGHT: i32 = 32;
/// Width of a button in the title bar.
const TITLE_BUTTON: i32 = 42;
/// Height of the taskbar.
pub const TASKBAR_HEIGHT: i32 = 44;
/// Height of the buttons on the taskbar.
const TASK_BUTTON_HEIGHT: i32 = 32;
/// Width of a window's button on the taskbar, if there is room.
const TASK_BUTTON_WIDTH: i32 = 190;
/// Width of the button that opens the list of programs.
const LAUNCHER_WIDTH: i32 = 96;
/// How far outside of a window's frame the pointer still takes its edge.
const GRIP_OUTSIDE: i32 = 5;
/// How far inside.
const GRIP_INSIDE: i32 = 3;
/// How close to a corner the pointer takes both edges.
const GRIP_CORNER: i32 = 16;
/// How much of a window must stay on the screen when it is moved.
const KEEP_VISIBLE: i32 = 80;
/// How much of the screen stays free on either side of a window that is
/// given the size its program asks for.
const ASKED_MARGIN: i32 = 8;
/// Where the first window goes that has no place of its own, and how far
/// from it the next ones go.
const CASCADE_START: (i32, i32) = (72, 48);
const CASCADE_STEP: i32 = 30;
const CASCADE_COUNT: usize = 8;

/// Two presses count as a double click if they are at most this many ticks
/// and this many pixels apart.
const DOUBLE_CLICK_TICKS: u64 = 50;
const DOUBLE_CLICK_DISTANCE: i32 = 4;

/// The desktop sleeps this long at most, then looks whether the keyboard
/// controller has something that did not announce itself.
const IDLE_WAKEUP_MS: u64 = 250;
/// More damaged rectangles than this are merged into one.
const MAX_DAMAGE_RECTS: usize = 8;
/// How long a notice stays on the screen.
const NOTICE_TICKS: u64 = 8 * time::TICK_HZ;
/// Characters in a line of a notice.
const NOTICE_COLUMNS: usize = 44;

// What the menus of the desktop itself can do.
const DO_RESTART: u16 = 4;
const DO_SHUT_DOWN: u16 = 5;
const DO_SHOW_DESKTOP: u16 = 6;
const DO_TASK_MANAGER: u16 = 8;
const DO_RESTORE: u16 = 10;
const DO_MINIMIZE: u16 = 11;
const DO_MAXIMIZE: u16 = 12;
const DO_CLOSE: u16 = 13;
const DO_NEW_WINDOW: u16 = 14;
const DO_CLOSE_ALL: u16 = 15;
/// Start a program of the list of programs: this for the first one of the
/// list as it was when the menu opened, the next number for the next.
const DO_PROGRAM: u16 = 100;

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

/// Height of the panel that shows beside the pointer what is carried.
const CARRIED_HEIGHT: i32 = 28;
/// The widest its label is shown.
const CARRIED_LABEL_WIDTH: i32 = 220;
/// Where the panel stands from the pointer: to the right and below.
const CARRIED_OFFSET: (i32, i32) = (14, 20);
/// The sign for a place that takes nothing of what is carried: a circle
/// with a line across.
const NO_ENTRY: &str = "tint ring 32 32 22 6, line 17 17 47 47 6";
/// Width of the sign of the network in the taskbar, at the left of the
/// clock: its picture and the room around it.
const SIGN_WIDTH: i32 = 34;
/// How long the pointer rests on the sign before the sign says how the
/// network stands.
const HINT_DELAY_TICKS: u64 = time::TICK_HZ * 2 / 5;
/// Height of the panel the sign says it in.
const HINT_HEIGHT: i32 = 30;
/// What Settings is started with to show its page on the network.
const NETWORK_PAGE: &str = "network";

/// Slot number of the desktop's task plus one; zero while it does not run.
static DESKTOP_TASK: AtomicUsize = AtomicUsize::new(0);
/// A window has new contents for the screen.
static REDRAW: AtomicBool = AtomicBool::new(false);
/// The desktop has been asked to end.
static STOP: AtomicBool = AtomicBool::new(false);
/// The desktop has put its first picture on the screen.
static SHOWING: AtomicBool = AtomicBool::new(false);
/// Number of windows on the desktop.
static WINDOWS: AtomicUsize = AtomicUsize::new(0);
/// Number of windows that were ever put on the desktop.
static WINDOWS_OPENED: AtomicUsize = AtomicUsize::new(0);
/// A setting has changed: the desktop has to read the settings again.
static SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);
/// The state of the network or its address has changed.
static NETWORK_CHANGED: AtomicBool = AtomicBool::new(false);
/// Number of buttons the windows have on the taskbar.
static TASK_BUTTONS: AtomicUsize = AtomicUsize::new(0);
/// What the rest of the system asks of the desktop.
static COMMANDS: Mutex<Vec<Command>> = Mutex::new("desktop-commands", Vec::new());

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
    /// Tell the user something that no window is there to tell.
    Notice(String),
    /// Begin to carry what the program of this window has handed over
    /// ([`carry::offer`]).
    Carry(u32),
}

fn wake_desktop() {
    if let Some(slot) = DESKTOP_TASK.load(Ordering::Acquire).checked_sub(1) {
        task::wake(TaskId::from_index(slot));
    }
}

/// Hands a command to the desktop. Not to be called from interrupt handlers.
pub fn post(command: Command) {
    COMMANDS.lock().push(command);
    wake_desktop();
}

/// Tells the user something in a small panel above the taskbar.
pub fn notice(text: &str) {
    post(Command::Notice(String::from(text)));
}

/// Tells the desktop that a window has new contents. Called by
/// [`Window::draw`].
pub fn request_redraw() {
    REDRAW.store(true, Ordering::Release);
    wake_desktop();
}

/// Tells the desktop that a window has said what letting go over it would
/// do with what is carried. Called by [`Window::set_drop_answer`].
pub fn carried_answered() {
    wake_desktop();
}

/// Tells the desktop that a setting has changed. Called by the settings
/// service.
pub fn settings_changed() {
    SETTINGS_CHANGED.store(true, Ordering::Release);
    wake_desktop();
}

/// Tells the desktop that the network stands differently: its sign in the
/// taskbar is drawn anew. Called by the network's task; does not wait.
pub fn network_changed() {
    NETWORK_CHANGED.store(true, Ordering::Release);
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

/// Test builds only: tells the serial port what the desktop does, so that
/// the automated tests can follow it. Every line starts with `desktop| `.
#[cfg(feature = "test-mirror")]
macro_rules! mirror {
    ($($arg:tt)*) => {
        crate::drivers::serial::write_line(&alloc::format!("desktop| {}", format_args!($($arg)*)))
    };
}
#[cfg(not(feature = "test-mirror"))]
macro_rules! mirror {
    ($($arg:tt)*) => {{
        let _ = format_args!($($arg)*);
    }};
}

/// The buttons in a title bar, from the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameButton {
    Close,
    Maximize,
    Minimize,
}

const FRAME_BUTTONS: [FrameButton; 3] = [FrameButton::Close, FrameButton::Maximize, FrameButton::Minimize];

/// The edges of a window the pointer holds while it changes its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Edges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

impl Edges {
    fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }
}

/// What a point of the screen belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    /// The desktop itself, where no program has it. (Where one has, the
    /// background is the client area of that program's window.)
    Background,
    Launcher,
    /// A button on the taskbar: that of a window, or that of all windows
    /// of a program, which goes by the first of them.
    TaskButton(u32),
    /// The taskbar where it is empty, and the clock.
    Taskbar,
    /// The sign of the network in the taskbar.
    Network,
    Title(u32),
    TitleButton(u32, FrameButton),
    Edge(u32, Edges),
    Client(u32),
    /// The open menu: one of its items, or the space between them.
    Menu(Option<usize>),
    /// The menu of an item of the open menu, open beside it: one of its
    /// items, or the space between them.
    Submenu(Option<usize>),
    /// The windows a button of the taskbar has brought up: one of them, or
    /// the space around them.
    Preview(Option<Spot>),
    Notice,
}

/// A button on the taskbar: a window, or all windows of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TaskEntry {
    /// The program the windows belong to.
    program: Arc<Identity>,
    /// The numbers of the windows, in the order they were opened in.
    windows: Vec<u32>,
}

impl TaskEntry {
    /// What tells the button from the others: its first window.
    fn key(&self) -> u32 {
        self.windows.first().copied().unwrap_or(0)
    }

    /// Whether the button stands for more than one window.
    fn many(&self) -> bool {
        self.windows.len() > 1
    }
}

/// Whom the open menu belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum MenuOwner {
    /// A program: it is told what was chosen.
    Window(u32),
    /// The desktop: the list of programs, or what a right click on the
    /// background or the taskbar shows.
    System,
    /// The desktop, for one window: what a right click on its title bar or
    /// its button on the taskbar shows.
    Frame(u32),
    /// The desktop, for all windows of a program: what a right click on
    /// their button on the taskbar shows.
    Group(Arc<Identity>),
}

/// What the pointer is doing while a button is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    None,
    /// Moving a window: where in its frame the pointer holds it.
    Move { id: u32, grab: (i32, i32) },
    /// Changing the size of a window.
    Resize {
        id: u32,
        edges: Edges,
        /// Where the pointer was and what the frame was when it began.
        from: (i32, i32),
        frame: Rect,
    },
    /// A button of a title bar is held down.
    Button(u32, FrameButton),
    /// Buttons that were pressed inside a client area are held: the window
    /// gets everything the mouse does until they are all released.
    Client(u32),
    /// The program of such a window has handed over something that is
    /// carried to wherever the left button is let go ([`Desktop::carry`]).
    /// No window gets what the mouse does: the one under the pointer is
    /// told that something is carried over it.
    Carry,
}

/// A window and its place on the screen.
struct Managed {
    window: Arc<Window>,
    /// The program the window belongs to.
    program: Arc<Identity>,
    /// The title as it was last read from the window.
    title: String,
    title_version: u32,
    /// The whole window, frame included.
    frame: Rect,
    /// The frame to go back to when the window stops filling the screen.
    restore: Rect,
    maximized: bool,
    minimized: bool,
    /// The window is the background of the screen: it has no frame, and
    /// its place is behind all others.
    backdrop: bool,
}

impl Managed {
    fn id(&self) -> u32 {
        self.window.id()
    }

    fn title_bar(&self) -> Rect {
        Rect::new(self.frame.x + BORDER, self.frame.y + BORDER, self.frame.w - 2 * BORDER, TITLE_HEIGHT)
    }

    /// The part that belongs to the program.
    fn client(&self) -> Rect {
        if self.backdrop {
            return self.frame;
        }
        Rect::new(
            self.frame.x + BORDER,
            self.frame.y + BORDER + TITLE_HEIGHT,
            self.frame.w - 2 * BORDER,
            self.frame.h - 2 * BORDER - TITLE_HEIGHT,
        )
    }

    fn button(&self, button: FrameButton) -> Rect {
        let bar = self.title_bar();
        let position = FRAME_BUTTONS.iter().position(|&other| other == button).unwrap_or(0) as i32;
        Rect::new(bar.right() - (position + 1) * TITLE_BUTTON, bar.y, TITLE_BUTTON, TITLE_HEIGHT - 1)
    }

    /// Everything the window puts on the screen, its shadow included.
    fn outer(&self) -> Rect {
        if self.maximized || self.backdrop {
            self.frame
        } else {
            self.frame.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
        }
    }

    /// The smallest frame the window can have.
    fn min_frame(&self) -> (i32, i32) {
        let (width, height) = self.window.min_size();
        let (width, height) = frame_size(width, height);
        (width as i32, height as i32)
    }
}

/// The press of a mouse button that further presses are counted from.
struct Click {
    hit: Hit,
    x: i32,
    y: i32,
    tick: u64,
    count: u8,
}

/// What is shown beside the pointer of what is carried.
struct Shown {
    icon: Icon,
    label: String,
    /// Where the panel was last put.
    rect: Rect,
    /// The window the pointer was over and what letting go would have
    /// done, as the tests were last told.
    told: Option<(Option<u32>, Effect)>,
}

impl Shown {
    /// The panel with its shadow.
    fn outer(&self) -> Rect {
        self.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
    }
}

/// Something the desktop tells the user in a panel of its own.
/// The sign of the network in the taskbar: how the network stands, and
/// the line that says so while the pointer rests on the sign.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sign {
    state: NetState,
    words: String,
}

impl Sign {
    /// The sign for the network as it stands now.
    fn read() -> Self {
        let status = crate::net::info().status();
        Self {
            state: status.state,
            words: status.hint(),
        }
    }

    /// The picture of the sign, and the colour of its lines.
    fn picture(&self) -> (Icon, Color) {
        match self.state {
            NetState::Connected => (Icon::Network, theme::TEXT),
            NetState::NoAddress => (Icon::NetworkWaiting, theme::TEXT_MUTED),
            NetState::NoCable => (Icon::NetworkNoCable, theme::TEXT_MUTED),
            NetState::NoAdapter => (Icon::NetworkNone, theme::TEXT_FAINT),
        }
    }
}

/// What the sign of the network says, in a small panel above it.
struct Hint {
    text: String,
    rect: Rect,
}

struct Notice {
    lines: Vec<String>,
    rect: Rect,
    until: u64,
}

/// The shapes of the pointer. `X` is outline, `.` is fill.
const ARROW: [&[u8]; 19] = [
    b"X           ",
    b"XX          ",
    b"X.X         ",
    b"X..X        ",
    b"X...X       ",
    b"X....X      ",
    b"X.....X     ",
    b"X......X    ",
    b"X.......X   ",
    b"X........X  ",
    b"X.........X ",
    b"X......XXXXX",
    b"X...X..X    ",
    b"X..X X..X   ",
    b"X.X  X..X   ",
    b"XX    X..X  ",
    b"X     X..X  ",
    b"       XX   ",
    b"            ",
];
const TEXT_BAR: [&[u8]; 18] = [
    b"XXXX XXXX",
    b"X...X...X",
    b"XXX...XXX",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"XXX...XXX",
    b"X...X...X",
    b"XXXX XXXX",
];
const SIDEWAYS: [&[u8]; 9] = [
    b"    XX       XX    ",
    b"   X.X       X.X   ",
    b"  X..X       X..X  ",
    b" X...XXXXXXXXX...X ",
    b"X.................X",
    b" X...XXXXXXXXX...X ",
    b"  X..X       X..X  ",
    b"   X.X       X.X   ",
    b"    XX       XX    ",
];
const SLANTED: [&[u8]; 13] = [
    b"XXXXXXX      ",
    b"X.....X      ",
    b"X....X       ",
    b"X.....X      ",
    b"X..X...X     ",
    b"X.X X...X XXX",
    b"XX   X...X..X",
    b"XXX X X...X.X",
    b"     X...X..X",
    b"      X.....X",
    b"       X....X",
    b"      X.....X",
    b"      XXXXXXX",
];
const POINTER_OUTLINE: Color = Color::hex(0xFFFFFF);
const POINTER_FILL: Color = Color::hex(0x1B2733);
/// The largest pointer shape fits into a square of this many pixels around
/// the pointer's position.
const POINTER_REACH: i32 = 20;

/// Which shape the pointer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pointer {
    Arrow,
    Text,
    /// For the left and right edges of a window.
    Sideways,
    /// For the top and bottom edges.
    Upright,
    /// For the top-left and bottom-right corners.
    Slanted,
    /// For the other two.
    SlantedBack,
}

impl Pointer {
    fn for_edges(edges: Edges) -> Self {
        match (edges.left || edges.right, edges.top || edges.bottom) {
            (true, true) if edges.left == edges.top => Pointer::Slanted,
            (true, true) => Pointer::SlantedBack,
            (true, false) => Pointer::Sideways,
            (false, true) => Pointer::Upright,
            (false, false) => Pointer::Arrow,
        }
    }

    /// The colour of the pointer at `(dx, dy)` from its position, if it
    /// covers that pixel.
    fn dot(self, dx: i32, dy: i32) -> Option<Color> {
        let pick = |rows: &[&[u8]], column: i32, row: i32| -> Option<Color> {
            let dot = *rows.get(usize::try_from(row).ok()?)?.get(usize::try_from(column).ok()?)?;
            match dot {
                b'X' => Some(POINTER_OUTLINE),
                b'.' => Some(POINTER_FILL),
                _ => None,
            }
        };
        match self {
            // The tip of the arrow is its position; the other shapes are
            // centred on theirs.
            Pointer::Arrow => pick(&ARROW, dx, dy).map(|color| {
                // The arrow is drawn the other way round: dark outline.
                if color == POINTER_OUTLINE { POINTER_FILL } else { POINTER_OUTLINE }
            }),
            Pointer::Text => pick(&TEXT_BAR, dx + 4, dy + 9),
            Pointer::Sideways => pick(&SIDEWAYS, dx + 9, dy + 4),
            Pointer::Upright => pick(&SIDEWAYS, dy + 9, dx + 4),
            Pointer::Slanted => pick(&SLANTED, dx + 6, dy + 6),
            Pointer::SlantedBack => pick(&SLANTED, 6 - dx, dy + 6),
        }
    }
}

/// The desktop's state. Created by the boot sequence, then moved into the
/// desktop's task.
pub struct Desktop {
    fb: FramebufferInfo,
    /// The screen as it should be, `fb.width * fb.height` native pixels.
    back: Vec<u32>,
    /// The windows from back to front. The last one that is not minimized
    /// has the focus, unless the background has it. The window that is the
    /// background, if a program has it, is the first.
    windows: Vec<Managed>,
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
    buttons: Buttons,
    /// The modifier keys as of the last key event.
    modifiers: Modifiers,
    drag: Drag,
    /// What the pointer is over.
    hover: Hit,
    /// The window whose client area the pointer was last reported to.
    inside: Option<u32>,
    last_click: Option<Click>,
    menu: Option<(MenuOwner, Menu)>,
    /// The tick at which the pointer came to rest on an item of the menu
    /// that the menu open beside it does not belong to.
    menu_rest: Option<u64>,
    /// The programs of the list of programs, as they were when it was last
    /// opened: what is chosen there is looked up here.
    listed: Vec<Arc<Identity>>,
    notice: Option<Notice>,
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
    /// The parts of the screen that have to be painted again.
    damage: Vec<Rect>,
    /// The settings as the desktop last read them.
    settings: Settings,
    /// What is carried from one window to another: whose answer counts and
    /// who is told what.
    carry: drag::Drag,
    /// What is shown of it beside the pointer, while it is carried.
    carried: Option<Shown>,
    /// The sign for a place that takes nothing.
    no_entry: Icon,
    /// The sign of the network, as it was last read.
    network: Sign,
    /// The tick at which the pointer came to rest on that sign.
    sign_rest: Option<u64>,
    /// What the sign says, while it says it.
    hint: Option<Hint>,
}

impl Desktop {
    /// A desktop for the given screen, without windows. Returns `None` if
    /// there is not enough memory for the copy of the screen.
    pub fn new(fb: FramebufferInfo) -> Option<Self> {
        let mut back = Vec::new();
        back.try_reserve_exact(fb.width.checked_mul(fb.height)?).ok()?;
        let settings = settings::get();
        back.resize(fb.width * fb.height, theme::backdrop(settings.backdrop).to_native());
        Some(Self {
            fb,
            back,
            windows: Vec::new(),
            focus: None,
            desk_focus: false,
            put_away: Vec::new(),
            pointer: (fb.width as i32 / 2, fb.height as i32 / 2),
            pointer_shape: Pointer::Arrow,
            buttons: Buttons::default(),
            modifiers: Modifiers::default(),
            drag: Drag::None,
            hover: Hit::Background,
            inside: None,
            last_click: None,
            menu: None,
            menu_rest: None,
            listed: Vec::new(),
            notice: None,
            entries: Vec::new(),
            preview: None,
            resting: None,
            left_preview: None,
            switching: None,
            cascade: 0,
            clock: fs::clock(),
            clock_read: time::ticks(),
            damage: Vec::new(),
            settings,
            carry: drag::Drag::new(),
            carried: None,
            // The cross that closes a window stands in if the drawing
            // cannot be kept.
            no_entry: Icon::from_description(NO_ENTRY).unwrap_or(Icon::Close),
            network: Sign::read(),
            sign_rest: None,
            hint: None,
        })
    }

    // --- Geometry -----------------------------------------------------------

    fn screen(&self) -> Rect {
        Rect::new(0, 0, self.fb.width as i32, self.fb.height as i32)
    }

    /// The part of the screen that windows can use.
    fn work(&self) -> Rect {
        let screen = self.screen();
        Rect::new(0, 0, screen.w, (screen.h - TASKBAR_HEIGHT).max(0))
    }

    fn taskbar(&self) -> Rect {
        let screen = self.screen();
        Rect::new(0, screen.h - TASKBAR_HEIGHT, screen.w, TASKBAR_HEIGHT)
    }

    fn launcher(&self) -> Rect {
        let bar = self.taskbar();
        Rect::new(8, bar.y + (TASKBAR_HEIGHT - TASK_BUTTON_HEIGHT) / 2 + 1, LAUNCHER_WIDTH, TASK_BUTTON_HEIGHT)
    }

    fn clock_text(&self) -> (String, String) {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let month = MONTHS.get((self.clock.month as usize).wrapping_sub(1)).copied().unwrap_or("?");
        (
            format!("{} {} {}", self.clock.day, month, self.clock.year),
            format!("{:02}:{:02}", self.clock.hour, self.clock.minute),
        )
    }

    fn clock_rect(&self) -> Rect {
        let bar = self.taskbar();
        let (date, time) = self.clock_text();
        let date = if self.settings.show_date { font::text_width(&date) + 14 } else { 0 };
        let width = date + font::text_width(&time) + 2 * 12;
        Rect::new(bar.right() - width, bar.y + 1, width, TASKBAR_HEIGHT - 1)
    }

    /// The sign of the network, at the left of the clock.
    fn sign_rect(&self) -> Rect {
        let launcher = self.launcher();
        Rect::new(self.clock_rect().x - SIGN_WIDTH, launcher.y, SIGN_WIDTH, TASK_BUTTON_HEIGHT)
    }

    /// The right end of the taskbar: the sign of the network and the clock.
    fn tray_rect(&self) -> Rect {
        let (bar, sign) = (self.taskbar(), self.sign_rect());
        Rect::new(sign.x, bar.y + 1, bar.right() - sign.x, TASKBAR_HEIGHT - 1)
    }

    /// The button on the taskbar that is number `position` from the left.
    fn task_button(&self, position: usize) -> Rect {
        let launcher = self.launcher();
        let start = launcher.right() + 12;
        let room = (self.sign_rect().x - 8 - start).max(0);
        let count = self.entries.len().max(1) as i32;
        let gap = 6;
        let width = ((room - gap * (count - 1)) / count).clamp(28, TASK_BUTTON_WIDTH);
        Rect::new(start + position as i32 * (width + gap), launcher.y, width, TASK_BUTTON_HEIGHT)
    }

    /// The place on the taskbar of the button that goes by `key`.
    fn entry_position(&self, key: u32) -> Option<usize> {
        self.entries.iter().position(|entry| entry.key() == key)
    }

    fn index_of(&self, id: u32) -> Option<usize> {
        self.windows.iter().position(|managed| managed.id() == id)
    }

    /// The number of the window that is the background, if a program has
    /// the background.
    fn backdrop(&self) -> Option<u32> {
        self.windows.first().filter(|managed| managed.backdrop).map(Managed::id)
    }

    /// How many windows there are, the background not counted.
    fn count_windows(&self) -> usize {
        self.windows.iter().filter(|managed| !managed.backdrop).count()
    }

    fn pointer_rect(&self) -> Rect {
        Rect::new(
            self.pointer.0 - POINTER_REACH,
            self.pointer.1 - POINTER_REACH,
            2 * POINTER_REACH,
            2 * POINTER_REACH,
        )
    }

    /// Finds out what a point of the screen belongs to.
    fn hit(&self, x: i32, y: i32) -> Hit {
        if let Some((_, menu)) = &self.menu {
            // The menu of an item lies over the edge of the menu the item
            // is in.
            if let Some((_, sub)) = &menu.sub
                && sub.rect.contains(x, y)
            {
                return Hit::Submenu(sub.item_at(x, y));
            }
            if menu.rect.contains(x, y) {
                return Hit::Menu(menu.item_at(x, y));
            }
        }
        if let Some(preview) = &self.preview
            && preview.rect.contains(x, y)
        {
            return Hit::Preview(preview.spot_at(x, y));
        }
        if self.notice.as_ref().is_some_and(|notice| notice.rect.contains(x, y)) {
            return Hit::Notice;
        }
        if self.taskbar().contains(x, y) {
            if self.launcher().contains(x, y) {
                return Hit::Launcher;
            }
            if self.sign_rect().contains(x, y) {
                return Hit::Network;
            }
            for (position, entry) in self.entries.iter().enumerate() {
                if self.task_button(position).contains(x, y) {
                    return Hit::TaskButton(entry.key());
                }
            }
            return Hit::Taskbar;
        }
        for managed in self.windows.iter().rev().filter(|managed| !managed.minimized) {
            let (id, frame) = (managed.id(), managed.frame);
            // The background has no frame to take hold of: all of it
            // belongs to its program.
            if managed.backdrop {
                if frame.contains(x, y) {
                    return Hit::Client(id);
                }
                continue;
            }
            let reach = if managed.maximized { frame } else { frame.inset(-GRIP_OUTSIDE) };
            if !reach.contains(x, y) {
                continue;
            }
            if !managed.maximized {
                let mut edges = Edges {
                    left: x < frame.x + GRIP_INSIDE,
                    right: x >= frame.right() - GRIP_INSIDE,
                    top: y < frame.y + GRIP_INSIDE,
                    bottom: y >= frame.bottom() - GRIP_INSIDE,
                };
                if edges.any() {
                    // Near a corner the pointer takes both edges.
                    if edges.top || edges.bottom {
                        edges.left |= x < frame.x + GRIP_CORNER;
                        edges.right |= x >= frame.right() - GRIP_CORNER;
                    }
                    if edges.left || edges.right {
                        edges.top |= y < frame.y + GRIP_CORNER;
                        edges.bottom |= y >= frame.bottom() - GRIP_CORNER;
                    }
                    return Hit::Edge(id, edges);
                }
            }
            for button in FRAME_BUTTONS {
                if managed.button(button).contains(x, y) {
                    return Hit::TitleButton(id, button);
                }
            }
            if managed.client().contains(x, y) {
                return Hit::Client(id);
            }
            return Hit::Title(id);
        }
        Hit::Background
    }

    /// The part of the screen that shows what the pointer being over `hit`
    /// looks like.
    fn hit_rect(&self, hit: Hit) -> Rect {
        match hit {
            Hit::Launcher => self.launcher(),
            Hit::Network => self.sign_rect(),
            Hit::TaskButton(key) => self
                .entry_position(key)
                .map(|position| self.task_button(position))
                .unwrap_or_default(),
            Hit::Preview(_) => self.preview.as_ref().map(|preview| preview.rect).unwrap_or_default(),
            Hit::TitleButton(id, button) => self
                .index_of(id)
                .map(|index| self.windows[index].button(button))
                .unwrap_or_default(),
            Hit::Menu(_) => self.menu.as_ref().map(|(_, menu)| menu.rect).unwrap_or_default(),
            Hit::Submenu(_) => self
                .menu
                .as_ref()
                .and_then(|(_, menu)| menu.sub.as_ref())
                .map(|(_, sub)| sub.rect)
                .unwrap_or_default(),
            _ => Rect::default(),
        }
    }

    // --- Damage -------------------------------------------------------------

    /// Takes note that a part of the screen has to be painted again.
    fn add_damage(&mut self, rect: Rect) {
        let mut rect = rect.intersect(&self.screen());
        if rect.is_empty() {
            return;
        }
        // Rectangles that overlap are painted as one. Merging can make the
        // result overlap others, so look again until nothing changes.
        while let Some(index) = self.damage.iter().position(|other| !other.intersect(&rect).is_empty()) {
            rect = rect.union(&self.damage.swap_remove(index));
        }
        self.damage.push(rect);
        if self.damage.len() > MAX_DAMAGE_RECTS {
            let all = self.damage.iter().fold(Rect::default(), |all, rect| all.union(rect));
            self.damage.clear();
            self.damage.push(all);
        }
    }

    fn damage_taskbar(&mut self) {
        self.add_damage(self.taskbar());
    }

    fn damage_window(&mut self, index: usize) {
        self.add_damage(self.windows[index].outer());
    }

    // --- Windows ------------------------------------------------------------

    /// Tells the windows which of them has the focus now, if that changed.
    /// It is the window in front; the background has it instead when the
    /// user gave it to it, and when no window is on the screen.
    fn update_focus(&mut self) {
        let front = self
            .windows
            .iter()
            .rev()
            .find(|managed| !managed.minimized && !managed.backdrop)
            .map(Managed::id);
        let focus = match (front, self.backdrop()) {
            (Some(front), _) if !self.desk_focus => Some(front),
            (_, Some(backdrop)) => Some(backdrop),
            (front, None) => front,
        };
        if focus == self.focus {
            return;
        }
        for (id, focused) in [(self.focus, false), (focus, true)] {
            if let Some(index) = id.and_then(|id| self.index_of(id)) {
                self.windows[index].window.send(WindowEvent::Focus(focused));
                // The background has no frame that shows who has the focus:
                // its program draws what there is to show.
                if !self.windows[index].backdrop {
                    self.damage_window(index);
                }
            }
        }
        self.focus = focus;
        self.damage_taskbar();
        match focus.and_then(|id| self.index_of(id)) {
            Some(index) if self.windows[index].backdrop => mirror!("focus desktop"),
            Some(index) => mirror!("focus {} {}", self.windows[index].id(), self.windows[index].title),
            None => mirror!("focus none"),
        }
    }

    /// Brings a window to the front and back on the screen if it was
    /// minimized. The background stays behind everything: it is given the
    /// keyboard.
    fn activate(&mut self, id: u32) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.windows[index].backdrop {
            self.desk_focus = true;
            return;
        }
        self.desk_focus = false;
        let mut managed = self.windows.remove(index);
        managed.minimized = false;
        self.windows.push(managed);
        self.damage_window(self.windows.len() - 1);
        self.damage_taskbar();
    }

    /// Takes a window off the screen; its button on the taskbar stays. The
    /// window goes behind all others, so that Alt+Tab comes to it last.
    fn minimize(&mut self, id: u32) {
        if let Some(index) = self.index_of(id)
            && !self.windows[index].backdrop
        {
            self.damage_window(index);
            let mut managed = self.windows.remove(index);
            managed.minimized = true;
            // Behind all others, and in front of the background.
            let behind = self.windows.iter().take_while(|managed| managed.backdrop).count();
            self.windows.insert(behind, managed);
            self.damage_taskbar();
            mirror!("window {id} minimized");
        }
    }

    /// Shows the desktop: takes every window off the screen and gives the
    /// background the keyboard. Asked again while no window is on the
    /// screen, it brings back the windows it took off.
    fn show_desktop(&mut self) {
        // From the front to the back, which keeps their order.
        let on_screen: Vec<u32> = self
            .windows
            .iter()
            .rev()
            .filter(|managed| !managed.minimized && !managed.backdrop)
            .map(Managed::id)
            .collect();
        if on_screen.is_empty() {
            let back = core::mem::take(&mut self.put_away);
            match back.len() {
                1 => mirror!("desktop: 1 window comes back"),
                count => mirror!("desktop: {count} windows come back"),
            }
            // The one that was in front last, so that it is in front again.
            for id in back.into_iter().rev() {
                if self.index_of(id).is_some_and(|index| self.windows[index].minimized) {
                    self.activate(id);
                }
            }
        } else {
            match on_screen.len() {
                1 => mirror!("desktop: 1 window put away"),
                count => mirror!("desktop: {count} windows put away"),
            }
            for &id in &on_screen {
                self.minimize(id);
            }
            self.put_away = on_screen;
            self.desk_focus = true;
        }
    }

    /// Alt+Tab. The first press brings the window to the front that was
    /// there before the one in front; while Alt stays down, each further
    /// press goes one window further back in the order in which the windows
    /// were last used, and around. With Shift it goes the other way. The
    /// windows that are passed on the way stay where they were.
    fn switch_window(&mut self, forward: bool) {
        // A round that begins while the background has the keyboard begins
        // one step earlier: its first step leads to the window in front,
        // not to the one behind it.
        let from_desktop = self.switching.is_none() && self.focus.is_some() && self.focus == self.backdrop();
        let (mut order, at) = match self.switching.take() {
            Some(round) => round,
            None => (
                self.windows
                    .iter()
                    .rev()
                    .filter(|managed| !managed.backdrop)
                    .map(|managed| (managed.id(), managed.minimized))
                    .collect(),
                0,
            ),
        };
        // A window may have closed since the round began.
        order.retain(|&(id, _)| self.index_of(id).is_some());
        if order.is_empty() {
            return;
        }
        let count = order.len();
        let at = at.min(count - 1);
        let at = match (from_desktop, forward) {
            (true, true) => 0,
            (true, false) => count - 1,
            (false, true) => (at + 1) % count,
            (false, false) => (at + count - 1) % count,
        };
        // Everything back to where it stood when the round began; a window
        // that was opened since stays in front of those, and the background
        // behind them all.
        let place = |id: u32| order.iter().position(|&(other, _)| other == id);
        self.windows.sort_by_key(|managed| {
            core::cmp::Reverse(if managed.backdrop { usize::MAX } else { place(managed.id()).map_or(0, |place| place + 1) })
        });
        for managed in &mut self.windows {
            if let Some(&(_, minimized)) = order.iter().find(|&&(id, _)| id == managed.id()) {
                managed.minimized = minimized;
            }
        }
        self.add_damage(self.screen());
        let id = order[at].0;
        self.switching = Some((order, at));
        self.activate(id);
    }

    /// Gives a window a new frame, and its client area the size that goes
    /// with it. Returns whether that worked.
    fn set_frame(&mut self, index: usize, frame: Rect) -> bool {
        if self.windows[index].frame == frame {
            return true;
        }
        let width = (frame.w - 2 * BORDER).max(1) as usize;
        let height = (frame.h - 2 * BORDER - TITLE_HEIGHT).max(1) as usize;
        if !self.windows[index].window.resize(width, height) {
            self.show_notice("There is not enough memory to make this window larger.");
            return false;
        }
        self.damage_window(index);
        self.windows[index].frame = frame;
        self.damage_window(index);
        true
    }

    /// Makes a window fill the screen, or gives it back the size it had.
    fn toggle_maximize(&mut self, id: u32) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.damage_window(index);
        if self.windows[index].maximized {
            let restore = self.windows[index].restore;
            self.windows[index].maximized = false;
            if !self.set_frame(index, restore) {
                self.windows[index].maximized = true;
            }
        } else {
            let before = self.windows[index].frame;
            if self.set_frame(index, self.work()) {
                self.windows[index].restore = before;
                self.windows[index].maximized = true;
            }
        }
        self.damage_window(index);
        let managed = &self.windows[index];
        mirror!(
            "window {id} frame {} {} {} {}{}",
            managed.frame.x,
            managed.frame.y,
            managed.frame.w,
            managed.frame.h,
            if managed.maximized { " maximized" } else { "" }
        );
    }

    /// Puts a new window on the screen.
    fn add_window(&mut self, window: Arc<Window>, at: Option<(i32, i32)>, program: Arc<Identity>) {
        let work = self.work();
        let (width, height) = window.size();
        let (frame_width, frame_height) = frame_size(width, height);
        let (mut w, mut h) = (frame_width as i32, frame_height as i32);
        let (x, y) = match at {
            Some(at) => at,
            None => {
                let step = (self.cascade % CASCADE_COUNT) as i32 * CASCADE_STEP;
                self.cascade += 1;
                // A window that is larger than the screen is made to fit.
                w = w.min(work.w - 16);
                h = h.min(work.h - 16);
                (
                    (CASCADE_START.0 + step).min(work.w - w - 8).max(8),
                    (CASCADE_START.1 + step).min(work.h - h - 8).max(8),
                )
            }
        };
        let frame = Rect::new(x, y, w, h);
        if (w, h) != (frame_width as i32, frame_height as i32) {
            let client_width = (w - 2 * BORDER).max(1) as usize;
            let client_height = (h - 2 * BORDER - TITLE_HEIGHT).max(1) as usize;
            window.resize(client_width, client_height);
        }
        // The number first, then the title: the program runs meanwhile, and
        // a title it sets between the two is then seen as a change at the
        // next frame. The other way round it would be missed for good.
        let title_version = window.title_version();
        let title = window.title();
        mirror!("window {} opened: {} at {} {} {} {}", window.id(), title, frame.x, frame.y, frame.w, frame.h);
        self.windows.push(Managed {
            title_version,
            title,
            window,
            program,
            frame,
            restore: frame,
            maximized: false,
            minimized: false,
            backdrop: false,
        });
        // A new window is in front and has the keyboard.
        self.desk_focus = false;
        self.damage_window(self.windows.len() - 1);
        self.damage_taskbar();
        WINDOWS_OPENED.fetch_add(1, Ordering::Release);
        WINDOWS.store(self.count_windows(), Ordering::Release);
        self.rebuild_entries();
    }

    /// Makes a window the background of the screen. There is one at a
    /// time; the program manager sees to that.
    fn add_backdrop(&mut self, window: Arc<Window>, program: Arc<Identity>) {
        if self.backdrop().is_some() {
            return;
        }
        let frame = self.work();
        let title_version = window.title_version();
        let title = window.title();
        mirror!("window {} opened: {} as the background, {}x{}", window.id(), title, frame.w, frame.h);
        self.windows.insert(
            0,
            Managed {
                title_version,
                title,
                window,
                program,
                frame,
                restore: frame,
                maximized: false,
                minimized: false,
                backdrop: true,
            },
        );
        // It is not one of the windows that are counted, and has no button
        // on the taskbar.
        self.add_damage(frame);
    }

    fn remove_window(&mut self, id: u32) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.damage_window(index);
        let removed = self.windows.remove(index);
        if removed.backdrop {
            // The keyboard goes back to the window in front, if there is one.
            self.desk_focus = false;
        }
        WINDOWS.store(self.count_windows(), Ordering::Release);
        self.damage_taskbar();
        match self.drag {
            Drag::Move { id: other, .. } | Drag::Resize { id: other, .. } | Drag::Button(other, _) | Drag::Client(other)
                if other == id =>
            {
                self.drag = Drag::None;
            }
            _ => {}
        }
        if self.inside == Some(id) {
            self.inside = None;
        }
        if matches!(self.menu, Some((MenuOwner::Window(owner) | MenuOwner::Frame(owner), _)) if owner == id) {
            self.close_menu(None);
        }
        self.last_click = None;
        mirror!("window {id} closed");
        self.rebuild_entries();
        self.tell_holder();
        // What is carried: a drag that began in this window is called off,
        // and a window under the pointer that goes is one the pointer has
        // left.
        let carrying = self.carry.is_carrying();
        let steps = self.carry.closed(id);
        if carrying && !self.carry.is_carrying() {
            mirror!("the carrying was called off: its window closed");
            self.end_carry(steps);
        } else {
            self.take_steps(steps);
            self.carry_moved();
        }
    }

    // --- Carrying from one window to another ------------------------------------

    /// Says which window a drag can begin in: the one that holds the mouse
    /// by its left button.
    fn tell_holder(&self) {
        carry::set_holder(match self.drag {
            Drag::Client(id) if self.buttons.left => Some(id),
            _ => None,
        });
    }

    /// Takes the mouse from whatever holds it, without the button being let
    /// go: another window was asked for by a key. Something that is carried
    /// is carried no further; `why` is for the tests.
    fn end_hold(&mut self, why: &str) {
        self.call_off_carry(why);
        self.drag = Drag::None;
        self.tell_holder();
    }

    /// What the pointer is over, as a drag sees it.
    fn carried_over(&self) -> Over {
        let (x, y) = self.pointer;
        match self.hit(x, y) {
            Hit::Client(id) => Over::Window(id),
            Hit::TaskButton(key) => match self.entry_position(key) {
                Some(position) if self.entries[position].many() => Over::Group(key),
                Some(_) => Over::Button(key),
                None => Over::Nothing,
            },
            Hit::Preview(Some(spot)) => self
                .preview
                .as_ref()
                .and_then(|preview| preview.cards.get(spot.card()))
                .map_or(Over::Nothing, |card| Over::Picture(card.window.id())),
            _ => Over::Nothing,
        }
    }

    /// Begins to carry what the program of a window has handed over.
    fn begin_carry(&mut self, id: u32) {
        let Some((icon, label)) = carry::take_up(id) else {
            return;
        };
        // The button may have been let go while the program was still
        // handing it over: then it is let go at once, where the pointer is.
        // If something else has the mouse by now, nothing is carried.
        let held = match self.drag {
            Drag::Client(holder) if holder == id && self.buttons.left => true,
            Drag::None => false,
            _ => {
                carry::forget();
                self.send_to(id, WindowEvent::DragEnd { taken: false });
                return;
            }
        };
        if self.index_of(id).is_none() || !self.carry.begin(id) {
            carry::forget();
            self.send_to(id, WindowEvent::DragEnd { taken: false });
            return;
        }
        mirror!("carrying from {}: {label}", self.name_of(id));
        // The window hears no more of the mouse for this hold, and the
        // pointer is not over it the way it was.
        if let Some(inside) = self.inside.take() {
            self.send_to(inside, WindowEvent::MouseLeave);
        }
        self.drag = Drag::Carry;
        self.carried = Some(Shown {
            icon,
            label,
            rect: Rect::default(),
            told: None,
        });
        self.tell_holder();
        self.carry_moved();
        self.refresh_hover();
        if !held {
            self.let_go();
        }
    }

    /// Sends a window an event, if the window is still there.
    fn send_to(&self, id: u32, event: WindowEvent) {
        if let Some(index) = self.index_of(id) {
            self.windows[index].window.send(event);
        }
    }

    /// What a window is called in the lines the tests read.
    fn name_of(&self, id: u32) -> String {
        if Some(id) == self.backdrop() { String::from("the desktop") } else { format!("window {id}") }
    }

    /// The pointer has moved with what is carried, or what lies under it
    /// has changed.
    fn carry_moved(&mut self) {
        if !self.carry.is_carrying() {
            return;
        }
        let steps = self.carry.pointer(self.carried_over(), time::ticks());
        self.take_steps(steps);
    }

    /// Does what the rules of a drag say follows from something.
    fn take_steps(&mut self, steps: Steps) {
        // Who may read what is carried, before anybody is told to.
        match (self.carry.reader(), self.carry.is_carrying()) {
            (None, false) => carry::forget(),
            (reader, _) => carry::set_reader(reader),
        }
        for step in steps.iter() {
            match step {
                Step::Enter { window, own } => {
                    if let Some(index) = self.index_of(window) {
                        self.windows[index].window.forget_drop_answer();
                    }
                    self.send_carried(window, own, false);
                }
                Step::Over { window, own } => self.send_carried(window, own, false),
                Step::Leave { window } => self.send_to(window, WindowEvent::DragLeave),
                Step::Drop { window, own } => {
                    mirror!("dropped on {}{}", self.name_of(window), if own { ", where it came from" } else { "" });
                    self.activate(window);
                    self.send_carried(window, own, true);
                }
                Step::End { window, taken } => self.send_to(window, WindowEvent::DragEnd { taken }),
            }
        }
        self.show_carried();
    }

    /// Tells a window where the pointer is with what is carried: on the
    /// way, or as it is let go.
    fn send_carried(&self, window: u32, own: bool, dropped: bool) {
        let Some(index) = self.index_of(window) else {
            return;
        };
        let (x, y) = self.in_client(index);
        let modifiers = self.modifiers;
        self.windows[index].window.send(if dropped {
            WindowEvent::Drop { x, y, modifiers, own }
        } else {
            WindowEvent::DragOver { x, y, modifiers, own }
        });
    }

    /// Looks whether the window under the pointer has said something new
    /// about what letting go would do.
    fn hear_answer(&mut self) {
        let Some(window) = self.carry.over() else {
            return;
        };
        let Some(index) = self.index_of(window) else {
            return;
        };
        let effect = self.windows[index].window.drop_answer();
        if self.carry.answer(window, effect) {
            self.show_carried();
        }
    }

    /// The left button was let go with something carried.
    fn let_go(&mut self) {
        self.hear_answer();
        let steps = self.carry.release();
        if !steps.iter().any(|step| matches!(step, Step::Drop { .. })) {
            mirror!("let go where nothing takes it");
        }
        self.end_carry(steps);
    }

    /// Carries what is carried no further, as if it had never been taken:
    /// Escape, or something that takes the mouse from the hold. `why` is
    /// for the tests.
    fn call_off_carry(&mut self, why: &str) {
        if !self.carry.is_carrying() {
            return;
        }
        mirror!("the carrying was called off: {why}");
        let steps = self.carry.call_off();
        self.end_carry(steps);
    }

    /// Nothing is carried any more: the panel goes, and the windows are
    /// told what the rules say they are to be told.
    fn end_carry(&mut self, steps: Steps) {
        if let Some(shown) = self.carried.take() {
            self.add_damage(shown.outer());
        }
        if self.drag == Drag::Carry {
            self.drag = Drag::None;
        }
        self.take_steps(steps);
        self.refresh_hover();
    }

    /// Where the panel beside the pointer belongs now.
    fn carried_rect(&self) -> Rect {
        let Some(shown) = &self.carried else {
            return Rect::default();
        };
        let small = icons::SMALL as i32;
        let label = font::text_width(&shown.label).min(CARRIED_LABEL_WIDTH);
        let sign = match self.carry.effect() {
            Effect::Nothing | Effect::Copy => 8 + small,
            Effect::Move | Effect::Use => 0,
        };
        let width = 8 + small + 6 + label + sign + 10;
        let screen = self.screen();
        let (x, y) = (self.pointer.0 + CARRIED_OFFSET.0, self.pointer.1 + CARRIED_OFFSET.1);
        // At the right edge it stays on the screen; at the bottom it goes
        // above the pointer.
        let x = x.min(screen.w - width).max(0);
        let y = if y + CARRIED_HEIGHT <= screen.h { y } else { self.pointer.1 - CARRIED_HEIGHT - 4 };
        Rect::new(x, y, width, CARRIED_HEIGHT)
    }

    /// Brings the panel beside the pointer up to date, and tells the tests
    /// which window the pointer is over with what is carried and what
    /// letting go there would do, whenever either has changed.
    fn show_carried(&mut self) {
        let now = (self.carry.over(), self.carry.effect());
        let rect = self.carried_rect();
        let name = now.0.map(|id| self.name_of(id));
        let Some(shown) = self.carried.as_mut() else {
            return;
        };
        let told = shown.told != Some(now);
        if told {
            shown.told = Some(now);
            match name {
                Some(name) => mirror!("carried over {name}: {}", now.1.name()),
                None => mirror!("carried over no window"),
            }
        }
        if told || rect != shown.rect {
            let before = shown.outer();
            shown.rect = rect;
            let after = shown.outer();
            self.add_damage(before);
            self.add_damage(after);
        }
    }

    /// The pointer has rested on the taskbar with something carried: the
    /// window of the button comes to the front, or, of a button that
    /// stands for several, their pictures come up, and resting on one of
    /// those brings that window.
    fn carry_rested(&mut self) {
        match self.carry.rested(time::ticks(), PREVIEW_DELAY_TICKS) {
            Some(Rested::Raise(id)) if self.index_of(id).is_some() => {
                mirror!("window {id} brought to the front by resting on it with what is carried");
                self.close_preview();
                self.activate(id);
                self.carry_moved();
            }
            Some(Rested::Show(key)) => {
                self.open_preview(key, false);
                self.carry_moved();
            }
            Some(Rested::Raise(_)) | None => {}
        }
    }

    // --- The buttons of the taskbar and what they bring up ----------------------

    /// Works out the buttons of the taskbar again: one for each window, or,
    /// if the settings say so, one for all windows of a program. They stand
    /// in the order in which their first windows were opened.
    fn rebuild_entries(&mut self) {
        let mut windows: Vec<(u32, Arc<Identity>)> = self
            .windows
            .iter()
            .filter(|managed| !managed.backdrop)
            .map(|managed| (managed.id(), managed.program.clone()))
            .collect();
        windows.sort_by_key(|(id, _)| *id);
        let group = self.settings.group_windows;
        let mut entries: Vec<TaskEntry> = Vec::new();
        for (id, program) in windows {
            match entries.iter_mut().find(|entry| group && entry.program == program) {
                Some(entry) => entry.windows.push(id),
                None => entries.push(TaskEntry {
                    program,
                    windows: vec![id],
                }),
            }
        }
        if entries != self.entries {
            if cfg!(feature = "test-mirror") {
                let names: Vec<String> = entries
                    .iter()
                    .map(|entry| match entry.windows.len() {
                        1 => String::from(entry.program.title()),
                        count => format!("{} x{count}", entry.program.title()),
                    })
                    .collect();
                mirror!("taskbar: {}", if names.is_empty() { String::from("no windows") } else { names.join(" | ") });
            }
            self.entries = entries;
            TASK_BUTTONS.store(self.entries.len(), Ordering::Release);
            self.damage_taskbar();
        }
        self.sync_preview();
    }

    /// Shows the windows of the button that goes by `key`, in place of
    /// whatever a button showed before.
    fn show_preview(&mut self, key: u32, pinned: bool) {
        if let Some(old) = self.preview.take() {
            self.add_damage(old.outer());
        }
        let Some(position) = self.entry_position(key) else {
            return;
        };
        let entry = &self.entries[position];
        let windows: Vec<(Arc<Window>, String, bool)> = entry
            .windows
            .iter()
            .filter_map(|&id| self.index_of(id))
            .map(|index| {
                let managed = &self.windows[index];
                (managed.window.clone(), managed.title.clone(), managed.minimized)
            })
            .collect();
        if cfg!(feature = "test-mirror") {
            let titles: Vec<&str> = windows.iter().map(|(_, title, _)| title.as_str()).collect();
            mirror!("preview of {}: {}", entry.program.title(), titles.join(" | "));
        }
        let preview = Preview::new(entry.program.clone(), windows, self.task_button(position), self.work(), pinned);
        self.add_damage(preview.outer());
        self.preview = Some(preview);
        self.left_preview = None;
        self.damage_taskbar();
        self.refresh_hover();
    }

    /// Shows the windows of a button because the user asked for them.
    fn open_preview(&mut self, key: u32, pinned: bool) {
        self.close_menu(None);
        self.show_preview(key, pinned);
    }

    fn close_preview(&mut self) {
        let Some(preview) = self.preview.take() else {
            return;
        };
        self.add_damage(preview.outer());
        self.damage_taskbar();
        self.left_preview = None;
        if matches!(self.hover, Hit::Preview(_)) {
            self.hover = Hit::Background;
        }
        mirror!("preview closed");
    }

    /// Puts the preview away for good: the pointer has to leave the button
    /// and come back before it brings the windows up again.
    fn dismiss_preview(&mut self) {
        self.resting = None;
        self.close_preview();
    }

    /// Brings the preview up to date with the windows, if one is open. It
    /// goes when its program has fewer than two windows left.
    fn sync_preview(&mut self) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        let (program, pinned, cursor) = (preview.program.clone(), preview.pinned, preview.cursor);
        let key = self.entries.iter().find(|entry| entry.program == program && entry.many()).map(TaskEntry::key);
        match key {
            Some(key) => {
                self.show_preview(key, pinned);
                if let Some(preview) = self.preview.as_mut() {
                    preview.cursor = cursor.filter(|at| *at < preview.cards.len());
                }
            }
            None => self.close_preview(),
        }
    }

    /// The menu of a button that stands for several windows.
    fn group_menu(&mut self, program: Arc<Identity>, x: i32) {
        let mut items = Vec::new();
        // Not for a program that has one window at most.
        if !program.single() {
            items.push(MenuItem::new(DO_NEW_WINDOW, "New window").icon(program.icon()));
            items.push(MenuItem::separator());
        }
        items.push(MenuItem::new(DO_CLOSE_ALL, "Close all windows").icon(Icon::Close));
        self.open_menu(MenuOwner::Group(program), items, x, self.taskbar().y - 6, true);
    }

    /// Starts a program because the user asked for it on the desktop.
    fn start_program(program: &Identity) {
        if let Err(error) = apps::launch(program, None) {
            notice(&format!("{} cannot be opened: {error}.", program.title()));
        }
    }

    /// Carries out an item of the menu of a button for several windows.
    fn group_action(&mut self, program: Arc<Identity>, action: u16) {
        match action {
            DO_NEW_WINDOW => Self::start_program(&program),
            DO_CLOSE_ALL => {
                // In the order in which they were opened. A program that
                // has something to ask first does so in its window.
                let mut ids: Vec<u32> = self
                    .windows
                    .iter()
                    .filter(|managed| managed.program == program)
                    .map(Managed::id)
                    .collect();
                ids.sort_unstable();
                for id in ids {
                    self.close_window(id);
                }
            }
            _ => {}
        }
    }

    /// A key while the windows of a button show because of a click: they
    /// take it.
    fn preview_key(&mut self, key: Key) {
        let chosen = self
            .preview
            .as_ref()
            .and_then(|preview| preview.cursor.and_then(|at| preview.cards.get(at)))
            .map(|card| card.window.id());
        match key {
            Key::Escape => self.dismiss_preview(),
            Key::Left | Key::Up | Key::Right | Key::Down | Key::Tab => {
                if let Some(preview) = self.preview.as_mut() {
                    preview.step(matches!(key, Key::Right | Key::Down | Key::Tab));
                    let rect = preview.rect;
                    self.add_damage(rect);
                }
            }
            Key::Enter => {
                if let Some(id) = chosen {
                    self.dismiss_preview();
                    self.activate(id);
                }
            }
            Key::Delete => {
                if let Some(id) = chosen {
                    self.dismiss_preview();
                    self.close_window(id);
                }
            }
            _ => {}
        }
    }

    // --- Menus and notices ----------------------------------------------------

    fn open_menu(&mut self, owner: MenuOwner, mut items: Vec<MenuItem>, x: i32, y: i32, above: bool) {
        self.close_menu(None);
        self.close_preview();
        if items.is_empty() {
            return;
        }
        // The keys that do the same as an item are named beside it only
        // if the settings say so: in the menus of the desktop and in those
        // of every program, which all come through here.
        if !self.settings.shortcut_hints {
            for item in &mut items {
                item.shortcut.clear();
                for child in &mut item.children {
                    child.shortcut.clear();
                }
            }
        }
        let bounds = if above { self.work() } else { self.screen() };
        let menu = Menu::new(items, x, y, above, bounds);
        self.add_damage(menu.outer());
        // The button that opens the list of programs shows that it is open.
        self.add_damage(self.launcher());
        if cfg!(feature = "test-mirror") {
            let labels: Vec<&str> = menu
                .items
                .iter()
                .filter(|item| !item.separator)
                .map(|item| item.label.as_str())
                .collect();
            mirror!("menu at {} {}: {}", menu.rect.x, menu.rect.y, labels.join(" | "));
        }
        self.menu = Some((owner, menu));
        self.refresh_hover();
    }

    /// Opens the menu of item number `index` of the open menu beside it,
    /// in place of the menu of another item. `by_key` says that a key
    /// asked for it: the first of its items is marked then.
    fn open_submenu(&mut self, index: usize, by_key: bool) {
        let bounds = self.screen();
        let Some((_, menu)) = self.menu.as_mut() else {
            return;
        };
        if menu.sub.as_ref().is_some_and(|(parent, _)| *parent == index) {
            return;
        }
        let Some(mut sub) = menu.items.get(index).filter(|item| item.enabled).and_then(|_| menu.beside(index, bounds))
        else {
            return;
        };
        if by_key {
            sub.mark_first();
        }
        if cfg!(feature = "test-mirror") {
            let labels: Vec<&str> =
                sub.items.iter().filter(|item| !item.separator).map(|item| item.label.as_str()).collect();
            mirror!("menu of {} at {} {}: {}", menu.items[index].label, sub.rect.x, sub.rect.y, labels.join(" | "));
        }
        let before = menu.outer();
        menu.hovered = Some(index);
        menu.sub = Some((index, Box::new(sub)));
        let after = menu.outer();
        self.add_damage(before);
        self.add_damage(after);
        self.refresh_hover();
    }

    /// Takes the menu of an item off the screen; the menu the item is in
    /// stays.
    fn close_submenu(&mut self) {
        let Some((_, menu)) = self.menu.as_mut() else {
            return;
        };
        let Some((parent, sub)) = menu.sub.take() else {
            return;
        };
        mirror!("menu of {} closed", menu.items[parent].label);
        let rect = sub.outer().union(&menu.rect);
        self.add_damage(rect);
        if matches!(self.hover, Hit::Submenu(_)) {
            self.hover = Hit::Background;
        }
        self.refresh_hover();
    }

    /// The pointer has rested on an item of the menu: the menu of that
    /// item opens, and the menu of another item goes away.
    fn submenu_follows(&mut self) {
        let Some((_, menu)) = self.menu.as_ref() else {
            return;
        };
        let wanted = menu.hovered.filter(|&index| menu.items.get(index).is_some_and(|item| item.opens() && item.enabled));
        match wanted {
            Some(index) => self.open_submenu(index, false),
            None => self.close_submenu(),
        }
    }

    /// Takes the menu off the screen. `chosen` is the item the user picked,
    /// if any.
    fn close_menu(&mut self, chosen: Option<usize>) {
        self.end_menu(chosen, false);
    }

    /// Takes the menu off the screen, with the menu of an item that is
    /// open beside it. `chosen` is the item the user picked, if any: an
    /// item of the menu of an item if `inner` says so.
    fn end_menu(&mut self, chosen: Option<usize>, inner: bool) {
        let Some((owner, menu)) = self.menu.take() else {
            return;
        };
        self.menu_rest = None;
        self.add_damage(menu.outer());
        self.add_damage(self.launcher());
        if matches!(self.hover, Hit::Menu(_) | Hit::Submenu(_)) {
            self.hover = Hit::Background;
        }
        let item = match (&menu.sub, inner) {
            (Some((parent, sub)), true) => {
                let item = chosen.and_then(|index| sub.items.get(index));
                if let Some(item) = item {
                    mirror!("menu chose {} > {}", menu.items[*parent].label, item.label);
                }
                item
            }
            _ => {
                // An item with a menu of its own is not chosen itself.
                let item = chosen.and_then(|index| menu.items.get(index)).filter(|item| !item.opens());
                if let Some(item) = item {
                    mirror!("menu chose {}", item.label);
                }
                item
            }
        };
        if item.is_none() {
            mirror!("menu closed");
        }
        let id = item.map(|item| item.id);
        match owner {
            MenuOwner::Window(window) => {
                if let Some(index) = self.index_of(window) {
                    self.windows[index].window.send(WindowEvent::Menu(id));
                }
            }
            MenuOwner::System => {
                if let Some(id) = id {
                    self.system_action(id);
                }
            }
            MenuOwner::Frame(window) => {
                if let Some(id) = id {
                    self.frame_action(window, id);
                }
            }
            MenuOwner::Group(program) => {
                if let Some(id) = id {
                    self.group_action(program, id);
                }
            }
        }
    }

    /// Carries out an item of the desktop's own menus.
    fn system_action(&mut self, action: u16) {
        match action {
            DO_TASK_MANAGER => {
                if let Err(error) = apps::launch_own(programs::TASK_MANAGER, None) {
                    notice(&format!("The Task Manager cannot be opened: {error}."));
                }
            }
            DO_RESTART => {
                power::request(Action::Reboot);
            }
            DO_SHUT_DOWN => {
                power::request(Action::PowerOff);
            }
            DO_SHOW_DESKTOP => self.show_desktop(),
            // One of the list of programs, as it was when the menu opened.
            program if program >= DO_PROGRAM => {
                if let Some(program) = self.listed.get(usize::from(program - DO_PROGRAM)) {
                    Self::start_program(program);
                }
            }
            _ => {}
        }
    }

    /// Carries out an item of the menu of a window's frame.
    fn frame_action(&mut self, id: u32, action: u16) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        match action {
            DO_RESTORE => {
                if self.windows[index].minimized {
                    self.activate(id);
                } else if self.windows[index].maximized {
                    self.toggle_maximize(id);
                }
            }
            DO_MINIMIZE => self.minimize(id),
            DO_MAXIMIZE => {
                let maximized = self.windows[index].maximized;
                self.activate(id);
                if !maximized {
                    self.toggle_maximize(id);
                }
            }
            DO_CLOSE => self.close_window(id),
            _ => {}
        }
    }

    /// Asks the program of a window to close it. The window comes to the
    /// front first, so that the user sees what the program may ask.
    fn close_window(&mut self, id: u32) {
        self.activate(id);
        if let Some(index) = self.index_of(id) {
            self.windows[index].window.request_close();
        }
    }

    /// The list of programs: the programs one works with (those of the
    /// system, then those the registry names), the tools of the system,
    /// and what turns the computer off. The programs are the ones the
    /// program manager lists at this moment, each called what its file
    /// calls it.
    fn launcher_items(&mut self) -> Vec<MenuItem> {
        let is_tool = |id: &str| programs::of_the_system(id).is_some_and(|own| own.tool);
        let (tools, others): (Vec<_>, Vec<_>) = apps::listed().into_iter().partition(|listed| is_tool(&listed.id));
        self.listed.clear();
        let mut items = Vec::new();
        for group in [others, tools] {
            for listed in group {
                let action = DO_PROGRAM + self.listed.len() as u16;
                let mut item = MenuItem::new(action, listed.program.title()).icon(listed.program.icon());
                if listed.id == programs::TASK_MANAGER {
                    item = item.shortcut("Ctrl+Shift+Esc");
                }
                items.push(item);
                self.listed.push(listed.program);
            }
            items.push(MenuItem::separator());
        }
        items.push(MenuItem::new(DO_RESTART, "Restart").icon(Icon::Restart));
        items.push(MenuItem::new(DO_SHUT_DOWN, "Shut down").icon(Icon::Power));
        items
    }

    fn toggle_launcher(&mut self) {
        if matches!(self.menu, Some((MenuOwner::System, _))) {
            self.close_menu(None);
            return;
        }
        let launcher = self.launcher();
        let items = self.launcher_items();
        self.open_menu(MenuOwner::System, items, launcher.x, self.taskbar().y - 6, true);
    }

    fn frame_menu(&mut self, id: u32, x: i32, y: i32, above: bool) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let (minimized, maximized) = (self.windows[index].minimized, self.windows[index].maximized);
        let items = vec![
            MenuItem::new(DO_RESTORE, "Restore").enabled(minimized || maximized),
            MenuItem::new(DO_MINIMIZE, "Minimize").enabled(!minimized),
            MenuItem::new(DO_MAXIMIZE, "Maximize").enabled(minimized || !maximized),
            MenuItem::separator(),
            MenuItem::new(DO_CLOSE, "Close").shortcut("Alt+F4").icon(Icon::Close),
        ];
        self.open_menu(MenuOwner::Frame(id), items, x, y, above);
    }

    fn show_notice(&mut self, text: &str) {
        if let Some(old) = self.notice.take() {
            self.add_damage(old.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        }
        // Broken into lines at spaces.
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            match lines.last_mut() {
                Some(line) if line.chars().count() + 1 + word.chars().count() <= NOTICE_COLUMNS => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(String::from(word)),
            }
        }
        lines.truncate(6);
        let width = lines.iter().map(|line| font::text_width(line)).max().unwrap_or(0) + icons::LARGE as i32 + 3 * 14;
        let height = (lines.len() as i32 * 20).max(icons::LARGE as i32) + 2 * 14;
        let work = self.work();
        let rect = Rect::new(work.right() - width - 16, work.bottom() - height - 16, width, height);
        self.add_damage(rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        mirror!("notice: {}", lines.join(" "));
        self.notice = Some(Notice {
            lines,
            rect,
            until: time::ticks() + NOTICE_TICKS,
        });
    }

    fn drop_notice(&mut self) {
        if let Some(old) = self.notice.take() {
            self.add_damage(old.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        }
    }

    // --- The sign of the network ----------------------------------------------

    /// Shows above the sign of the network how the network stands.
    fn show_hint(&mut self) {
        self.drop_hint();
        let text = self.network.words.clone();
        let width = font::text_width(&text) + 2 * 12;
        let (sign, work) = (self.sign_rect(), self.work());
        let x = (sign.x + (sign.w - width) / 2).min(work.right() - width - 8).max(8);
        let rect = Rect::new(x, work.bottom() - HINT_HEIGHT - 8, width, HINT_HEIGHT);
        self.add_damage(rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        mirror!("network sign says: {text}");
        self.hint = Some(Hint { text, rect });
    }

    fn drop_hint(&mut self) {
        if let Some(old) = self.hint.take() {
            self.add_damage(old.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        }
    }

    /// Reads how the network stands. If that is not what the sign shows,
    /// the sign is drawn anew, and so is what it is saying.
    fn read_network(&mut self) {
        let sign = Sign::read();
        if sign == self.network {
            return;
        }
        mirror!("network sign: {}", sign.words);
        self.network = sign;
        self.add_damage(self.sign_rect());
        if self.hint.is_some() {
            self.show_hint();
        }
    }

    /// A click on the sign of the network: Settings, on its page for the
    /// network. Settings that is open already comes to the front and is
    /// told which page was asked for.
    fn open_network_settings(&mut self) {
        self.sign_rest = None;
        self.drop_hint();
        mirror!("network sign: opens Settings on its page Network");
        if let Err(error) = apps::launch_own(programs::SETTINGS, Some(String::from(NETWORK_PAGE))) {
            notice(&format!("Settings cannot be opened: {error}."));
        }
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
                        let client = self.windows[index].client();
                        self.open_menu(MenuOwner::Window(window), items, client.x + x, client.y + y, false);
                    }
                }
                Command::Resize { window, size } => self.resize_window(window, size),
                Command::Notice(text) => self.show_notice(&text),
                Command::Carry(id) => self.begin_carry(id),
            }
        }
    }

    /// Gives a window the size its program asks for: no larger than the
    /// screen has room for, no smaller than the window may be. The window
    /// stays where it is if it fits there, and is moved up and to the left
    /// by as much as it takes if it stood inside the screen before. One
    /// that fills the screen goes on doing so, and has the size afterwards.
    fn resize_window(&mut self, id: u32, size: (usize, usize)) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.windows[index].backdrop {
            return;
        }
        let work = self.work();
        let (min_width, min_height) = self.windows[index].min_frame();
        let (width, height) = frame_size(size.0, size.1);
        let width = (width as i32).min(work.w - 2 * ASKED_MARGIN).max(min_width);
        let height = (height as i32).min(work.h - 2 * ASKED_MARGIN).max(min_height);
        let managed = &self.windows[index];
        let old = if managed.maximized { managed.restore } else { managed.frame };
        let x = if old.right() <= work.right() { old.x.min(work.right() - width).max(work.x) } else { old.x };
        let y = if old.bottom() <= work.bottom() { old.y.min(work.bottom() - height).max(work.y) } else { old.y };
        let frame = Rect::new(x, y, width, height);
        if self.windows[index].maximized {
            self.windows[index].restore = frame;
            return;
        }
        if frame != old && self.set_frame(index, frame) {
            mirror!("window {id} frame {} {} {} {}", frame.x, frame.y, frame.w, frame.h);
        }
    }

    // --- Keyboard -------------------------------------------------------------

    fn on_key(&mut self, event: KeyEvent) {
        let before = core::mem::replace(&mut self.modifiers, event.modifiers);
        // Letting go of Alt ends a round of Alt+Tab.
        if !event.modifiers.alt {
            self.switching = None;
        }
        // What letting go of something that is carried does may hang on
        // Ctrl, Shift and Alt: the window under the pointer is told.
        if before != event.modifiers && self.carry.is_carrying() {
            let steps = self.carry.keys();
            self.take_steps(steps);
        }
        if !event.pressed {
            return;
        }
        // Escape, with whatever else is held: what is carried is carried
        // no further, and nothing else comes of the key.
        if event.key == Key::Escape && self.carry.is_carrying() {
            self.call_off_carry("Escape");
            return;
        }
        let modifiers = event.modifiers;
        // The keys that belong to the desktop, whatever is on the screen.
        match event.key {
            Key::Tab if modifiers.alt => {
                self.close_menu(None);
                self.close_preview();
                self.end_hold("another window was asked for");
                self.switch_window(!modifiers.shift);
                return;
            }
            Key::Function(4) if modifiers.alt => {
                self.close_menu(None);
                self.close_preview();
                // The background is not a window that can be closed.
                if let Some(id) = self.focus
                    && Some(id) != self.backdrop()
                {
                    self.close_window(id);
                }
                return;
            }
            Key::Character('d') if modifiers.ctrl && modifiers.alt => {
                self.close_menu(None);
                self.close_preview();
                self.end_hold("the desktop was asked for");
                self.show_desktop();
                return;
            }
            Key::System => {
                self.toggle_launcher();
                return;
            }
            Key::Escape if modifiers.ctrl && modifiers.shift => {
                self.close_menu(None);
                self.close_preview();
                self.system_action(DO_TASK_MANAGER);
                return;
            }
            Key::Escape if modifiers.ctrl => {
                self.toggle_launcher();
                return;
            }
            _ => {}
        }
        if self.menu.is_some() {
            self.menu_key(event.key);
            return;
        }
        if self.preview.as_ref().is_some_and(|preview| preview.pinned) {
            self.preview_key(event.key);
            return;
        }
        if let Some(index) = self.focus.and_then(|id| self.index_of(id)) {
            self.windows[index].window.send(WindowEvent::Key(event));
        }
    }

    /// A key while a menu is open: the menu takes it, or the menu of one
    /// of its items if that is open. The arrow to the right and Enter open
    /// the menu of the item the mark is on, the arrow to the left and
    /// Escape put it away again.
    fn menu_key(&mut self, key: Key) {
        let Some((_, menu)) = self.menu.as_mut() else {
            return;
        };
        let inner = menu.sub.is_some();
        // The item the mark is on, if it has a menu of its own to open.
        let opens = menu
            .hovered
            .filter(|&index| !inner && menu.items.get(index).is_some_and(|item| item.opens() && item.enabled));
        match key {
            Key::Escape | Key::Left if inner => {
                self.menu_rest = None;
                self.close_submenu();
            }
            Key::Escape => self.close_menu(None),
            Key::Up | Key::Down => {
                let menu = menu.innermost();
                menu.step(key == Key::Down);
                let rect = menu.rect;
                self.add_damage(rect);
            }
            Key::Right | Key::Enter if opens.is_some() => {
                self.menu_rest = None;
                if let Some(index) = opens {
                    self.open_submenu(index, true);
                }
            }
            Key::Enter => {
                if let Some(index) = menu.innermost().hovered {
                    self.end_menu(Some(index), inner);
                }
            }
            _ => {}
        }
    }

    // --- Mouse ----------------------------------------------------------------

    /// Finds out again what the pointer is over, and shows it.
    fn refresh_hover(&mut self) {
        let (x, y) = self.pointer;
        let hit = match self.drag {
            // While something is being dragged, nothing else lights up.
            Drag::None => self.hit(x, y),
            Drag::Button(id, button) => match self.hit(x, y) {
                hit @ Hit::TitleButton(other, same) if other == id && same == button => hit,
                _ => Hit::Background,
            },
            // With something carried, the buttons of the taskbar and what
            // they bring up light up: resting there brings a window.
            Drag::Carry => match self.hit(x, y) {
                hit @ (Hit::TaskButton(_) | Hit::Preview(_)) => hit,
                _ => Hit::Background,
            },
            _ => self.hover,
        };
        if hit != self.hover {
            self.add_damage(self.hit_rect(self.hover));
            self.add_damage(self.hit_rect(hit));
            self.hover = hit;
            match (hit, self.menu.as_mut()) {
                (Hit::Menu(item), Some((_, menu))) => {
                    // The pointer leaving an item for the space between
                    // items does not take the mark from it.
                    if item.is_some() {
                        menu.hovered = item;
                    }
                    // Back in the menu, nothing is marked in the menu of
                    // one of its items.
                    let open = menu.sub.as_mut().map(|(parent, sub)| {
                        sub.hovered = None;
                        *parent
                    });
                    // Resting on an item brings its menu, and puts away
                    // the menu of another item.
                    let wanted = item
                        .filter(|&index| menu.items.get(index).is_some_and(|item| item.opens() && item.enabled));
                    self.menu_rest = (item.is_some() && wanted != open).then(time::ticks);
                }
                (Hit::Submenu(item), Some((_, menu))) => {
                    if let Some((parent, sub)) = menu.sub.as_mut() {
                        if item.is_some() {
                            sub.hovered = item;
                        }
                        // The mark the pointer left on another item on its
                        // way here goes back to the item this menu is of.
                        menu.hovered = Some(*parent);
                    }
                    self.menu_rest = None;
                }
                _ => self.menu_rest = None,
            }
            if let Some(preview) = self.preview.as_mut() {
                preview.hovered = match hit {
                    Hit::Preview(spot) => spot,
                    _ => None,
                };
            }
            // The pointer has come to a button that stands for several
            // windows, or has left it.
            self.resting = match hit {
                Hit::TaskButton(key)
                    if self
                        .entry_position(key)
                        .is_some_and(|position| self.entries[position].many()) =>
                {
                    Some((key, time::ticks()))
                }
                _ => None,
            };
            // The pointer has come to the sign of the network, or has
            // left it.
            self.sign_rest = (hit == Hit::Network).then(time::ticks);
            if hit != Hit::Network {
                self.drop_hint();
            }
        }

        let shape = match (self.drag, hit) {
            (Drag::Resize { edges, .. }, _) | (Drag::None, Hit::Edge(_, edges)) => Pointer::for_edges(edges),
            (Drag::Client(id), _) | (Drag::None, Hit::Client(id)) => {
                match self.index_of(id).map(|index| self.windows[index].window.cursor()) {
                    Some(Cursor::Text) => Pointer::Text,
                    _ => Pointer::Arrow,
                }
            }
            _ => Pointer::Arrow,
        };
        if shape != self.pointer_shape {
            self.pointer_shape = shape;
            self.add_damage(self.pointer_rect());
        }
    }

    /// The position of the pointer in the client area of a window.
    fn in_client(&self, index: usize) -> (i32, i32) {
        let client = self.windows[index].client();
        (self.pointer.0 - client.x, self.pointer.1 - client.y)
    }

    fn move_pointer(&mut self, dx: i32, dy: i32) {
        let screen = self.screen();
        let x = (self.pointer.0.saturating_add(dx)).clamp(0, (screen.w - 1).max(0));
        let y = (self.pointer.1.saturating_add(dy)).clamp(0, (screen.h - 1).max(0));
        if (x, y) == self.pointer {
            return;
        }
        self.add_damage(self.pointer_rect());
        self.pointer = (x, y);
        self.add_damage(self.pointer_rect());

        match self.drag {
            Drag::Move { id, grab } => {
                if let Some(index) = self.index_of(id) {
                    let frame = self.windows[index].frame;
                    let work = self.work();
                    // The title bar must stay where the pointer can reach it.
                    let new_x = (x - grab.0).clamp(KEEP_VISIBLE - frame.w, work.w - KEEP_VISIBLE);
                    let new_y = (y - grab.1).clamp(0, (work.h - TITLE_HEIGHT).max(0));
                    if (new_x, new_y) != (frame.x, frame.y) {
                        self.damage_window(index);
                        self.windows[index].frame = Rect::new(new_x, new_y, frame.w, frame.h);
                        self.damage_window(index);
                    }
                }
            }
            Drag::Resize { id, edges, from, frame } => {
                if let Some(index) = self.index_of(id) {
                    let (min_w, min_h) = self.windows[index].min_frame();
                    let work = self.work();
                    let (dx, dy) = (x - from.0, y - from.1);
                    let (mut left, mut top, mut right, mut bottom) = (frame.x, frame.y, frame.right(), frame.bottom());
                    if edges.left {
                        left = (left + dx).min(right - min_w);
                    }
                    if edges.right {
                        right = (right + dx).max(left + min_w);
                    }
                    if edges.top {
                        top = (top + dy).clamp(0, bottom - min_h);
                    }
                    if edges.bottom {
                        bottom = (bottom + dy).max(top + min_h).min(work.bottom());
                    }
                    self.set_frame(index, Rect::new(left, top, right - left, bottom - top));
                }
            }
            Drag::Client(id) => {
                if let Some(index) = self.index_of(id) {
                    let (x, y) = self.in_client(index);
                    self.windows[index].window.send(WindowEvent::MouseMove { x, y });
                }
            }
            Drag::Carry => self.carry_moved(),
            Drag::None | Drag::Button(..) => {}
        }
        self.refresh_hover();

        if self.drag == Drag::None {
            // Programs follow the pointer over their windows, to show what
            // it is over.
            let inside = match self.hover {
                Hit::Client(id) => Some(id),
                _ => None,
            };
            if inside != self.inside {
                if let Some(index) = self.inside.and_then(|id| self.index_of(id)) {
                    self.windows[index].window.send(WindowEvent::MouseLeave);
                }
                self.inside = inside;
            }
            if let Some(index) = inside.and_then(|id| self.index_of(id)) {
                let (x, y) = self.in_client(index);
                self.windows[index].window.send(WindowEvent::MouseMove { x, y });
            }
        }
    }

    /// Counts the presses that follow each other quickly on the same thing.
    fn count_click(&mut self, hit: Hit) -> u8 {
        let (x, y) = self.pointer;
        let now = time::ticks();
        let count = match &self.last_click {
            Some(last)
                if last.hit == hit
                    && now.saturating_sub(last.tick) <= DOUBLE_CLICK_TICKS
                    && (last.x - x).abs() <= DOUBLE_CLICK_DISTANCE
                    && (last.y - y).abs() <= DOUBLE_CLICK_DISTANCE
                    && last.count < 3 =>
            {
                last.count + 1
            }
            _ => 1,
        };
        self.last_click = Some(Click {
            hit,
            x,
            y,
            tick: now,
            count,
        });
        count
    }

    fn on_press(&mut self, button: MouseButton) {
        let (x, y) = self.pointer;
        let mut hit = self.hit(x, y);
        // The background is the background, whether a program has it or not.
        mirror!("press {button:?} at {x} {y}: {:?}", if hit == Hit::Client(BACKDROP_ID) { Hit::Background } else { hit });
        // Another button while something is carried by the left one: it
        // does nothing.
        if self.drag == Drag::Carry {
            return;
        }

        // A menu is open: a press on one of its items chooses it, a press
        // anywhere else puts the menu away and then counts as usual.
        if self.menu.is_some() {
            match hit {
                Hit::Menu(Some(index)) => {
                    if button == MouseButton::Left {
                        let opens = self
                            .menu
                            .as_ref()
                            .is_some_and(|(_, menu)| menu.items.get(index).is_some_and(MenuItem::opens));
                        if opens {
                            // An item with a menu of its own shows it.
                            self.menu_rest = None;
                            self.open_submenu(index, false);
                        } else {
                            self.close_menu(Some(index));
                        }
                    }
                    return;
                }
                Hit::Submenu(Some(index)) => {
                    if button == MouseButton::Left {
                        self.end_menu(Some(index), true);
                    }
                    return;
                }
                Hit::Menu(None) | Hit::Submenu(None) => return,
                _ => {
                    let was_launcher = matches!(self.menu, Some((MenuOwner::System, _)));
                    self.close_menu(None);
                    if was_launcher && hit == Hit::Launcher {
                        return;
                    }
                    hit = self.hit(x, y);
                }
            }
        }
        // The windows of a button are shown: a press on one of them brings
        // it to the front, a press on their button keeps them there or puts
        // them away, and a press anywhere else puts them away and then
        // counts as usual.
        if let Some((program, pinned)) = self.preview.as_ref().map(|preview| (preview.program.clone(), preview.pinned)) {
            match hit {
                Hit::Preview(spot) => {
                    let id = spot
                        .and_then(|spot| self.preview.as_ref().and_then(|preview| preview.cards.get(spot.card())))
                        .map(|card| card.window.id());
                    if let (Some(spot), Some(id)) = (spot, id) {
                        match (spot, button) {
                            (Spot::Close(_), MouseButton::Left) | (_, MouseButton::Middle) => {
                                self.dismiss_preview();
                                self.close_window(id);
                            }
                            (Spot::Card(_), MouseButton::Left) => {
                                self.dismiss_preview();
                                self.activate(id);
                            }
                            (_, MouseButton::Right) => {
                                self.dismiss_preview();
                                self.frame_menu(id, x, self.taskbar().y - 6, true);
                            }
                        }
                    }
                    return;
                }
                Hit::TaskButton(key)
                    if button == MouseButton::Left
                        && self
                            .entry_position(key)
                            .is_some_and(|position| self.entries[position].program == program && self.entries[position].many()) =>
                {
                    if pinned {
                        self.dismiss_preview();
                    } else if let Some(preview) = self.preview.as_mut() {
                        preview.pinned = true;
                        self.damage_taskbar();
                        mirror!("preview stays");
                    }
                    return;
                }
                _ => {
                    self.close_preview();
                    hit = self.hit(x, y);
                }
            }
        }
        if let Drag::Client(id) = self.drag {
            // Another button while the mouse belongs to a client area.
            if let Some(index) = self.index_of(id) {
                let (x, y) = self.in_client(index);
                self.windows[index].window.send(WindowEvent::MouseDown {
                    x,
                    y,
                    button,
                    clicks: 1,
                    modifiers: self.modifiers,
                });
            }
            return;
        }
        if self.drag != Drag::None {
            return;
        }

        match (hit, button) {
            (Hit::Notice, _) => self.drop_notice(),
            (Hit::Launcher, MouseButton::Left | MouseButton::Right) => self.toggle_launcher(),
            (Hit::Network, MouseButton::Left) => self.open_network_settings(),
            (Hit::TaskButton(key), MouseButton::Left | MouseButton::Right) => {
                let Some(entry) = self.entry_position(key).map(|position| &self.entries[position]) else {
                    return;
                };
                let (program, many) = (entry.program.clone(), entry.many());
                match (many, button) {
                    // All windows of a program: they are shown to choose from.
                    (true, MouseButton::Left) => self.open_preview(key, true),
                    (true, _) => self.group_menu(program, x),
                    // One window, which the button goes by.
                    (false, MouseButton::Left) => {
                        if self.focus == Some(key) {
                            self.minimize(key);
                        } else {
                            self.activate(key);
                        }
                    }
                    (false, _) => self.frame_menu(key, x, self.taskbar().y - 6, true),
                }
            }
            (Hit::Taskbar | Hit::Network, MouseButton::Right) => {
                let items = vec![
                    MenuItem::new(DO_TASK_MANAGER, "Task Manager").icon(Icon::Activity),
                    MenuItem::separator(),
                    MenuItem::new(DO_SHOW_DESKTOP, "Show the desktop"),
                ];
                self.open_menu(MenuOwner::System, items, x, self.taskbar().y - 6, true);
            }
            (Hit::Background, MouseButton::Right) => {
                // No program has the background, so there is no menu of the
                // icons: the little that the desktop offers by itself.
                let items = vec![
                    MenuItem::new(DO_TASK_MANAGER, "Task Manager").icon(Icon::Activity),
                    MenuItem::separator(),
                    MenuItem::new(DO_SHOW_DESKTOP, "Show the desktop"),
                ];
                self.open_menu(MenuOwner::System, items, x, y, false);
            }
            (Hit::Edge(id, edges), MouseButton::Left) => {
                self.activate(id);
                if let Some(index) = self.index_of(id) {
                    self.drag = Drag::Resize {
                        id,
                        edges,
                        from: (x, y),
                        frame: self.windows[index].frame,
                    };
                }
            }
            (Hit::TitleButton(id, which), MouseButton::Left) => {
                self.activate(id);
                self.drag = Drag::Button(id, which);
                self.add_damage(self.hit_rect(hit));
            }
            (Hit::Title(id), MouseButton::Left) => {
                self.activate(id);
                if self.count_click(hit) == 2 {
                    self.last_click = None;
                    self.toggle_maximize(id);
                } else if let Some(index) = self.index_of(id)
                    && !self.windows[index].maximized
                {
                    let frame = self.windows[index].frame;
                    self.drag = Drag::Move {
                        id,
                        grab: (x - frame.x, y - frame.y),
                    };
                }
            }
            (Hit::Title(id) | Hit::TitleButton(id, _) | Hit::Edge(id, _), MouseButton::Right) => {
                self.activate(id);
                self.frame_menu(id, x, y, false);
            }
            (Hit::Client(id), _) => {
                self.activate(id);
                let clicks = self.count_click(hit);
                if let Some(index) = self.index_of(id) {
                    let (x, y) = self.in_client(index);
                    self.windows[index].window.send(WindowEvent::MouseDown {
                        x,
                        y,
                        button,
                        clicks,
                        modifiers: self.modifiers,
                    });
                    self.drag = Drag::Client(id);
                }
            }
            _ => {}
        }
    }

    fn on_release(&mut self, button: MouseButton, held: Buttons) {
        match self.drag {
            Drag::Carry => {
                if button == MouseButton::Left {
                    self.let_go();
                }
            }
            Drag::Client(id) => {
                if let Some(index) = self.index_of(id) {
                    let (x, y) = self.in_client(index);
                    self.windows[index].window.send(WindowEvent::MouseUp { x, y, button });
                }
                if !(held.left || held.right || held.middle) {
                    self.drag = Drag::None;
                }
            }
            Drag::Button(id, which) if button == MouseButton::Left => {
                self.drag = Drag::None;
                if let Some(index) = self.index_of(id) {
                    let area = self.windows[index].button(which);
                    self.add_damage(area);
                    if area.contains(self.pointer.0, self.pointer.1) {
                        match which {
                            FrameButton::Close => self.close_window(id),
                            FrameButton::Maximize => self.toggle_maximize(id),
                            FrameButton::Minimize => self.minimize(id),
                        }
                    }
                }
            }
            Drag::Move { id, .. } | Drag::Resize { id, .. } if button == MouseButton::Left => {
                self.drag = Drag::None;
                if let Some(index) = self.index_of(id) {
                    let frame = self.windows[index].frame;
                    mirror!("window {id} frame {} {} {} {}", frame.x, frame.y, frame.w, frame.h);
                }
            }
            _ => {}
        }
    }

    fn on_mouse(&mut self, packet: MousePacket) {
        if packet.dx != 0 || packet.dy != 0 {
            self.move_pointer(packet.dx as i32, packet.dy as i32);
        }
        let before = self.buttons;
        self.buttons = packet.buttons;
        let changes = [
            (MouseButton::Left, before.left, packet.buttons.left),
            (MouseButton::Right, before.right, packet.buttons.right),
            (MouseButton::Middle, before.middle, packet.buttons.middle),
        ];
        for (button, was, is) in changes {
            match (was, is) {
                (false, true) => self.on_press(button),
                (true, false) => self.on_release(button, packet.buttons),
                _ => {}
            }
        }
        self.tell_holder();
        if packet.wheel != 0 && self.menu.is_none() {
            let (x, y) = self.pointer;
            if let Hit::Client(id) = self.hit(x, y)
                && let Some(index) = self.index_of(id)
            {
                let (x, y) = self.in_client(index);
                self.windows[index].window.send(WindowEvent::Wheel {
                    x,
                    y,
                    delta: packet.wheel as i32,
                });
            }
        }
        self.refresh_hover();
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
            if !dirty.is_empty() && !self.windows[index].minimized {
                self.add_damage(dirty.translate(client.x, client.y).intersect(&client));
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
                // set from the network, or goes by the computer's again.
                let jumped = clock.minute != (self.clock.minute + 1) % 60;
                // The sign of the network stands where the clock begins.
                self.add_damage(self.tray_rect());
                self.clock = clock;
                self.add_damage(self.tray_rect());
                if jumped {
                    let (date, time) = self.clock_text();
                    mirror!("clock shows {date} {time}");
                }
            }
        }
        if self.notice.as_ref().is_some_and(|notice| now >= notice.until) {
            self.drop_notice();
        }

        // The pointer has rested on an item of a menu: the menu of that
        // item opens, or the one of another item goes away.
        if let Some(since) = self.menu_rest
            && now.saturating_sub(since) >= SUBMENU_DELAY_TICKS
        {
            self.menu_rest = None;
            self.submenu_follows();
        }

        // The pointer has rested on the sign of the network: the sign
        // says how the network stands.
        if let Some(since) = self.sign_rest
            && now.saturating_sub(since) >= HINT_DELAY_TICKS
        {
            self.sign_rest = None;
            if self.menu.is_none() && self.drag == Drag::None && self.hover == Hit::Network {
                self.show_hint();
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

    /// Reads the settings again and shows what they say.
    fn apply_settings(&mut self) {
        self.close_menu(None);
        self.dismiss_preview();
        self.settings = settings::get();
        self.rebuild_entries();
        self.drop_hint();
        self.sign_rest = None;
        self.hover = Hit::Background;
        self.add_damage(self.screen());
        self.refresh_hover();
    }

    // --- Painting -------------------------------------------------------------

    fn paint_window(&self, painter: &mut Painter<'_, '_>, managed: &Managed, focused: bool) {
        let frame = managed.frame;
        let radius = if managed.maximized { 0 } else { theme::RADIUS_PANEL };
        if !managed.maximized {
            painter.shadow(
                frame,
                radius,
                if focused { theme::SHADOW_FOCUSED } else { theme::SHADOW_PLAIN },
            );
        }
        // The line around the window is what stays visible of this.
        painter.round(frame, radius, theme::BORDER);

        let bar = managed.title_bar();
        let chrome = if focused { theme::CHROME } else { theme::CHROME_INACTIVE };
        painter.round_corners(bar, radius - 1, chrome, Corners::TOP);
        painter.fill(Rect::new(bar.x, bar.bottom() - 1, bar.w, 1), theme::DIVIDER);
        let text = if focused { theme::TEXT } else { theme::TEXT_MUTED };
        painter.icon(managed.window.icon(), icons::SMALL, bar.x + 10, bar.y + (bar.h - icons::SMALL as i32) / 2, text);
        let buttons_left = bar.right() - FRAME_BUTTONS.len() as i32 * TITLE_BUTTON;
        painter.text_fitted(
            bar.x + 10 + icons::SMALL as i32 + 8,
            text_y(bar),
            &managed.title,
            buttons_left - (bar.x + 10 + icons::SMALL as i32 + 8) - 8,
            text,
            Weight::Bold,
        );
        for button in FRAME_BUTTONS {
            let area = managed.button(button);
            let here = Hit::TitleButton(managed.id(), button);
            let held = self.drag == Drag::Button(managed.id(), button);
            let lit = self.hover == here && (held || self.drag == Drag::None);
            let mut glyph = text;
            if lit {
                let fill = match (button, held) {
                    (FrameButton::Close, _) => theme::DANGER,
                    (_, true) => theme::PRESSED,
                    (_, false) => theme::HOVER_CHROME,
                };
                if button == FrameButton::Close {
                    glyph = theme::ON_ACCENT;
                    painter.round_corners(area, radius - 1, fill, Corners::TOP_RIGHT);
                } else {
                    painter.fill(area, fill);
                }
            }
            let icon = match button {
                FrameButton::Close => Icon::Close,
                FrameButton::Maximize if managed.maximized => Icon::Restore,
                FrameButton::Maximize => Icon::Maximize,
                FrameButton::Minimize => Icon::Minimize,
            };
            painter.icon_centred(icon, icons::SMALL, area, glyph);
        }

        let client = managed.client();
        let (ox, oy) = painter.origin();
        managed.window.with_surface(|surface| {
            let source = surface.canvas();
            let part = Rect::new(0, 0, client.w, client.h);
            painter
                .canvas()
                .copy_from_round_bottom(&source, part, client.x - ox, client.y - oy, (radius - 1).max(0));
        });
    }

    /// Paints the part of the background that lies in `rect`, a rectangle
    /// of the screen: what its program has drawn there.
    fn paint_backdrop(&self, painter: &mut Painter<'_, '_>, managed: &Managed, rect: Rect) {
        let client = managed.client();
        let visible = client.intersect(&rect);
        if visible.is_empty() {
            return;
        }
        let (ox, oy) = painter.origin();
        managed.window.with_surface(|surface| {
            let source = surface.canvas();
            let part = visible.translate(-client.x, -client.y);
            painter.canvas().copy_from(&source, part, visible.x - ox, visible.y - oy);
        });
    }

    fn paint_taskbar(&self, painter: &mut Painter<'_, '_>) {
        let bar = self.taskbar();
        painter.fill(bar, theme::CHROME);
        painter.fill(Rect::new(bar.x, bar.y, bar.w, 1), theme::BORDER);

        let launcher = self.launcher();
        let open = matches!(self.menu, Some((MenuOwner::System, _)));
        if open {
            painter.round(launcher, theme::RADIUS_CONTROL, theme::PRESSED);
        } else if self.hover == Hit::Launcher {
            painter.round(launcher, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
        }
        painter.icon(
            Icon::Logo,
            icons::LARGE,
            launcher.x + 8,
            launcher.y + (launcher.h - icons::LARGE as i32) / 2,
            theme::ACCENT,
        );
        painter.bold(launcher.x + 8 + icons::LARGE as i32 + 8, text_y(launcher), "Menu", theme::TEXT);

        for (position, entry) in self.entries.iter().enumerate() {
            let area = self.task_button(position);
            let members: Vec<&Managed> = entry
                .windows
                .iter()
                .filter_map(|&id| self.index_of(id))
                .map(|index| &self.windows[index])
                .collect();
            let Some(first) = members.first() else {
                continue;
            };
            let many = members.len() > 1;
            let focused = members.iter().any(|managed| self.focus == Some(managed.id()));
            // The button whose windows a click has brought up.
            let showing = many
                && self
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.pinned && preview.program == entry.program);
            if focused {
                painter.panel(area, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
                // The mark of the window in front.
                let mark = (area.w / 3).clamp(12, 48);
                painter.round(
                    Rect::new(area.x + (area.w - mark) / 2, area.bottom() - 3, mark, 3),
                    1,
                    theme::ACCENT,
                );
            } else if showing {
                painter.round(area, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if self.hover == Hit::TaskButton(entry.key()) {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            let hidden = members.iter().all(|managed| managed.minimized);
            let color = if hidden { theme::TEXT_MUTED } else { theme::TEXT };
            painter.icon(first.window.icon(), icons::SMALL, area.x + 9, area.y + (area.h - icons::SMALL as i32) / 2, color);
            let text_x = area.x + 9 + icons::SMALL as i32 + 8;
            let mut text_right = area.right() - 8;
            // Several windows: the name of the program, and how many.
            if many && area.w >= 64 {
                let count = format!("{}", members.len());
                let width = font::text_width(&count) + 12;
                let badge = Rect::new(area.right() - 7 - width, area.y + (area.h - 18) / 2, width, 18);
                painter.round(badge, 9, if focused { theme::SELECTION } else { theme::PRESSED });
                painter.text(badge.x + 6, text_y(badge), &count, theme::TEXT);
                text_right = badge.x - 6;
            }
            let label = if many { entry.program.title() } else { first.title.as_str() };
            if text_right - text_x >= 3 * CELL_W as i32 {
                painter.text_fitted(text_x, text_y(area), label, text_right - text_x, color, Weight::Regular);
            }
        }

        let sign = self.sign_rect();
        if self.hover == Hit::Network {
            painter.round(sign, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
        }
        let (picture, color) = self.network.picture();
        painter.icon(
            picture,
            icons::LARGE,
            sign.x + (sign.w - icons::LARGE as i32) / 2,
            sign.y + (sign.h - icons::LARGE as i32) / 2,
            color,
        );

        let clock = self.clock_rect();
        let (date, time) = self.clock_text();
        let mut x = clock.x + 12;
        if self.settings.show_date {
            x = painter.text(x, text_y(clock), &date, theme::TEXT_MUTED) + 14;
        }
        painter.bold(x, text_y(clock), &time, theme::TEXT);
    }

    fn paint_hint(&self, painter: &mut Painter<'_, '_>, hint: &Hint) {
        painter.shadow(hint.rect, theme::RADIUS_CONTROL, theme::SHADOW_PLAIN);
        painter.panel(hint.rect, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        painter.text(hint.rect.x + 12, text_y(hint.rect), &hint.text, theme::TEXT);
    }

    fn paint_notice(&self, painter: &mut Painter<'_, '_>, notice: &Notice) {
        let rect = notice.rect;
        painter.shadow(rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        painter.icon(Icon::Info, icons::LARGE, rect.x + 14, rect.y + 14, theme::ACCENT);
        for (row, line) in notice.lines.iter().enumerate() {
            painter.text(
                rect.x + 2 * 14 + icons::LARGE as i32,
                rect.y + 14 + 2 + row as i32 * 20,
                line,
                theme::TEXT,
            );
        }
    }

    /// The panel beside the pointer: the picture and the name of what is
    /// carried, and the sign for what letting go here would do: nothing
    /// more for a move, a plus for a copy, a crossed circle where nothing
    /// takes it.
    fn paint_carried(&self, painter: &mut Painter<'_, '_>, shown: &Shown) {
        let rect = shown.rect;
        let small = icons::SMALL as i32;
        painter.shadow(rect, theme::RADIUS_CONTROL, theme::SHADOW_PLAIN);
        painter.panel(rect, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        let icon_y = rect.y + (rect.h - small) / 2;
        painter.icon(shown.icon, icons::SMALL, rect.x + 8, icon_y, theme::TEXT);
        painter.text_fitted(
            rect.x + 8 + small + 6,
            text_y(rect),
            &shown.label,
            CARRIED_LABEL_WIDTH,
            theme::TEXT,
            Weight::Regular,
        );
        let sign_x = rect.right() - 10 - small;
        match self.carry.effect() {
            Effect::Copy => painter.icon(Icon::Plus, icons::SMALL, sign_x, icon_y, theme::ACCENT),
            Effect::Nothing => painter.icon(self.no_entry, icons::SMALL, sign_x, icon_y, theme::DANGER),
            Effect::Move | Effect::Use => {}
        }
    }

    /// Paints one damaged rectangle into the back buffer.
    fn paint(&mut self, rect: Rect) {
        let (width, height) = (self.fb.width, self.fb.height);
        // The back buffer is taken out for the time of the painting, so that
        // the rest of the desktop can be read while it is drawn on.
        let mut pixels = core::mem::take(&mut self.back);
        {
            let mut back = Canvas::from_slice(&mut pixels, width, height, width);
            let mut canvas = back.region(rect);
            canvas.clear(theme::backdrop(self.settings.backdrop).to_native());
            // Everything is drawn in the coordinates of the screen.
            let mut painter = Painter::with_origin(&mut canvas, rect.x, rect.y);

            for managed in self.windows.iter().filter(|managed| !managed.minimized) {
                if managed.outer().intersect(&rect).is_empty() {
                    continue;
                }
                if managed.backdrop {
                    self.paint_backdrop(&mut painter, managed, rect);
                } else {
                    self.paint_window(&mut painter, managed, self.focus == Some(managed.id()));
                }
            }
            if !self.taskbar().intersect(&rect).is_empty() {
                self.paint_taskbar(&mut painter);
            }
            if let Some(notice) = &self.notice {
                self.paint_notice(&mut painter, notice);
            }
            if let Some(hint) = &self.hint {
                self.paint_hint(&mut painter, hint);
            }
            if let Some(preview) = &self.preview {
                preview.paint(&mut painter);
            }
            if let Some((_, menu)) = &self.menu {
                menu.paint(&mut painter);
            }
            if let Some(shown) = &self.carried {
                self.paint_carried(&mut painter, shown);
            }

            let (px, py) = self.pointer;
            if !self.pointer_rect().intersect(&rect).is_empty() {
                for dy in -POINTER_REACH..POINTER_REACH {
                    for dx in -POINTER_REACH..POINTER_REACH {
                        if let Some(color) = self.pointer_shape.dot(dx, dy) {
                            canvas.put_pixel(px + dx - rect.x, py + dy - rect.y, color.to_native());
                        }
                    }
                }
            }
        }
        self.back = pixels;
    }

    /// Paints everything that is damaged and copies it to the screen.
    fn update_screen(&mut self) {
        let damage = core::mem::take(&mut self.damage);
        for rect in damage {
            self.paint(rect);
            let (width, height) = (self.fb.width, self.fb.height);
            let back = Canvas::from_slice(&mut self.back, width, height, width);
            // SAFETY: the framebuffer was described by the firmware and is
            // mapped; it holds `stride * height` pixels. While the desktop
            // runs, nothing else draws on it: the boot console has released
            // the screen, and the panic screen only appears once everything
            // else has stopped for good.
            let mut screen =
                unsafe { Canvas::from_raw(self.fb.base as *mut u32, self.fb.width, self.fb.height, self.fb.stride) };
            screen.copy_from(&back, rect, rect.x, rect.y);
        }
    }

    /// Runs the desktop until [`request_stop`] is called.
    pub fn run(mut self) {
        DESKTOP_TASK.store(task::current().index() + 1, Ordering::Release);
        input::set_consumer(Some(task::current()));
        self.add_damage(self.screen());
        let mut last_poll = time::ticks();
        // A time server answered before the desktop was there: the clock
        // begins with the time from the network.
        if matches!(crate::net::info().clock, crate::net::ClockNow::Set { .. }) {
            let (date, time) = self.clock_text();
            mirror!("clock shows {date} {time}, from the network");
        }

        while !STOP.load(Ordering::Acquire) {
            self.run_commands();
            // The keys that wait in the queue are for the window that is in
            // front now, also when it has only just been put there.
            self.update_focus();
            while let Some(event) = input::pop() {
                match event {
                    Event::Key(key) => self.on_key(key),
                    Event::Mouse(packet) => self.on_mouse(packet),
                }
            }
            if REDRAW.swap(false, Ordering::AcqRel) {
                self.collect_window_damage();
            }
            if SETTINGS_CHANGED.swap(false, Ordering::AcqRel) {
                self.apply_settings();
            }
            if NETWORK_CHANGED.swap(false, Ordering::AcqRel) {
                self.read_network();
            }
            self.hear_answer();
            self.tick();
            self.update_focus();
            #[cfg(feature = "test-mirror")]
            let frame = (!self.damage.is_empty()).then(super::timing::now);
            self.update_screen();
            #[cfg(feature = "test-mirror")]
            if let Some(began) = frame {
                super::timing::FRAMES.add(super::timing::now().wrapping_sub(began));
            }
            SHOWING.store(true, Ordering::Release);

            let now = time::ticks();
            if now.saturating_sub(last_poll) * time::MS_PER_TICK >= IDLE_WAKEUP_MS {
                last_poll = now;
                ps2::poll();
            }
            // The pointer has come to rest on a button, or has left what
            // the button brought up: what follows from that is due soon.
            // So is what resting on the taskbar with something carried
            // brings, and the menu of an item the pointer rests on.
            let soon = self.resting.is_some()
                || self.left_preview.is_some()
                || self.carry.is_carrying()
                || self.menu_rest.is_some()
                || self.sign_rest.is_some();
            task::wait_timeout(if soon { HOVER_WAKEUP_MS } else { IDLE_WAKEUP_MS });
        }

        input::set_consumer(None);
        SHOWING.store(false, Ordering::Release);
        DESKTOP_TASK.store(0, Ordering::Release);
        // Commands that came too late are dropped with their windows.
        COMMANDS.lock().clear();
        carry::set_holder(None);
        carry::forget();
    }
}
