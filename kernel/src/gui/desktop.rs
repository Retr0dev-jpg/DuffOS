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
//! of its windows to choose from ([`super::preview`]). On the background
//! itself there are a few icons that open folders and programs.
//!
//! Drawing is done on a copy of the screen in ordinary memory (the back
//! buffer). Only the rectangles in which something changed are painted
//! again there, from back to front, and then copied to the framebuffer, so
//! nothing ever flickers.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_fs::Timestamp;
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};
use duffos_kcore::mouse::{Buttons, MousePacket};
use duffos_registry::programs;

use super::canvas::{Canvas, Corners, Rect};
use super::font::{self, CELL_W, Weight};
use super::icons::{self, Icon};
use super::menu::{Menu, MenuItem};
use super::painter::{Painter, text_y};
use super::preview::{Preview, Spot};
use super::theme;
use super::window::{Cursor, MouseButton, Window, WindowEvent};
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
const DO_OPEN: u16 = 16;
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

/// Room for an icon of the desktop and its label.
const SHORTCUT_CELL: (i32, i32) = (96, 88);
/// Icons in a column.
const SHORTCUT_ROWS: usize = 3;
/// Space between the icons and the edges of the screen.
const SHORTCUT_MARGIN: i32 = 16;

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
    /// Tell the user something that no window is there to tell.
    Notice(String),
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

/// Tells the desktop that a setting has changed. Called by the settings
/// service.
pub fn settings_changed() {
    SETTINGS_CHANGED.store(true, Ordering::Release);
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

/// What the icons of the desktop are called.
pub fn shortcut_labels() -> Vec<&'static str> {
    SHORTCUTS.iter().map(|shortcut| shortcut.label()).collect()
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
    /// The desktop itself.
    Background,
    Launcher,
    /// A button on the taskbar: that of a window, or that of all windows
    /// of a program, which goes by the first of them.
    TaskButton(u32),
    /// The taskbar where it is empty, and the clock.
    Taskbar,
    Title(u32),
    TitleButton(u32, FrameButton),
    Edge(u32, Edges),
    Client(u32),
    /// The open menu: one of its items, or the space between them.
    Menu(Option<usize>),
    /// The windows a button of the taskbar has brought up: one of them, or
    /// the space around them.
    Preview(Option<Spot>),
    /// An icon on the desktop.
    Shortcut(Shortcut),
    Notice,
}

/// An icon on the desktop: something to open with a double click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shortcut {
    Computer,
    Home,
    Documents,
    Notepad,
    CommandPrompt,
    Settings,
}

/// The icons on the desktop. They stand in columns of [`SHORTCUT_ROWS`],
/// the first column at the right edge of the screen.
const SHORTCUTS: [Shortcut; 6] = [
    Shortcut::Computer,
    Shortcut::Home,
    Shortcut::Documents,
    Shortcut::Notepad,
    Shortcut::CommandPrompt,
    Shortcut::Settings,
];

impl Shortcut {
    fn label(self) -> &'static str {
        match self {
            Shortcut::Computer => "Computer",
            Shortcut::Home => "Home",
            Shortcut::Documents => "Documents",
            Shortcut::Notepad => "Notepad",
            Shortcut::CommandPrompt => "Command Prompt",
            Shortcut::Settings => "Settings",
        }
    }

    /// The label as it is written below the picture, line by line.
    fn lines(self) -> &'static [&'static str] {
        match self {
            Shortcut::Computer => &["Computer"],
            Shortcut::Home => &["Home"],
            Shortcut::Documents => &["Documents"],
            Shortcut::Notepad => &["Notepad"],
            Shortcut::CommandPrompt => &["Command", "Prompt"],
            Shortcut::Settings => &["Settings"],
        }
    }

    fn icon(self) -> Icon {
        match self {
            Shortcut::Computer => Icon::Monitor,
            Shortcut::Home => Icon::HomeFolder,
            Shortcut::Documents => Icon::DocumentsFolder,
            Shortcut::Notepad => Icon::Notepad,
            Shortcut::CommandPrompt => Icon::Terminal,
            Shortcut::Settings => Icon::Gear,
        }
    }

    /// The program of the system the icon starts, by its id, and what that
    /// program is to open.
    fn target(self) -> (&'static str, Option<&'static str>) {
        match self {
            Shortcut::Computer => (programs::EXPLORER, Some("/")),
            Shortcut::Home => (programs::EXPLORER, Some("/Home")),
            Shortcut::Documents => (programs::EXPLORER, Some("/Home/Documents")),
            Shortcut::Notepad => (programs::NOTEPAD, None),
            Shortcut::CommandPrompt => (programs::PROMPT, None),
            Shortcut::Settings => (programs::SETTINGS, None),
        }
    }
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
    /// The desktop, for one of its icons.
    Shortcut(Shortcut),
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
        if self.maximized {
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

/// Something the desktop tells the user in a panel of its own.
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
    /// has the focus.
    windows: Vec<Managed>,
    /// Number of the window that has the focus, as the windows were told.
    focus: Option<u32>,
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
    /// The icon of the desktop that is marked.
    selected: Option<Shortcut>,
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
            pointer: (fb.width as i32 / 2, fb.height as i32 / 2),
            pointer_shape: Pointer::Arrow,
            buttons: Buttons::default(),
            modifiers: Modifiers::default(),
            drag: Drag::None,
            hover: Hit::Background,
            inside: None,
            last_click: None,
            menu: None,
            listed: Vec::new(),
            notice: None,
            entries: Vec::new(),
            preview: None,
            resting: None,
            left_preview: None,
            selected: None,
            switching: None,
            cascade: 0,
            clock: fs::clock(),
            clock_read: time::ticks(),
            damage: Vec::new(),
            settings,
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

    /// The button on the taskbar that is number `position` from the left.
    fn task_button(&self, position: usize) -> Rect {
        let launcher = self.launcher();
        let start = launcher.right() + 12;
        let room = (self.clock_rect().x - 8 - start).max(0);
        let count = self.entries.len().max(1) as i32;
        let gap = 6;
        let width = ((room - gap * (count - 1)) / count).clamp(28, TASK_BUTTON_WIDTH);
        Rect::new(start + position as i32 * (width + gap), launcher.y, width, TASK_BUTTON_HEIGHT)
    }

    /// The place on the taskbar of the button that goes by `key`.
    fn entry_position(&self, key: u32) -> Option<usize> {
        self.entries.iter().position(|entry| entry.key() == key)
    }

    /// Where an icon of the desktop is; nowhere if the screen has no room
    /// for it.
    fn shortcut_rect(&self, shortcut: Shortcut) -> Rect {
        let index = SHORTCUTS.iter().position(|other| *other == shortcut).unwrap_or(0);
        let (column, row) = ((index / SHORTCUT_ROWS) as i32, (index % SHORTCUT_ROWS) as i32);
        let work = self.work();
        let cell = Rect::new(
            work.right() - SHORTCUT_MARGIN - (column + 1) * SHORTCUT_CELL.0,
            work.y + SHORTCUT_MARGIN + row * SHORTCUT_CELL.1,
            SHORTCUT_CELL.0,
            SHORTCUT_CELL.1,
        );
        if cell.x >= work.x && cell.bottom() <= work.bottom() {
            cell.inset(2)
        } else {
            Rect::default()
        }
    }

    fn index_of(&self, id: u32) -> Option<usize> {
        self.windows.iter().position(|managed| managed.id() == id)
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
        if let Some((_, menu)) = &self.menu
            && menu.rect.contains(x, y)
        {
            return Hit::Menu(menu.item_at(x, y));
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
            for (position, entry) in self.entries.iter().enumerate() {
                if self.task_button(position).contains(x, y) {
                    return Hit::TaskButton(entry.key());
                }
            }
            return Hit::Taskbar;
        }
        for managed in self.windows.iter().rev().filter(|managed| !managed.minimized) {
            let (id, frame) = (managed.id(), managed.frame);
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
        if self.settings.desktop_icons
            && let Some(shortcut) = SHORTCUTS
                .into_iter()
                .find(|shortcut| self.shortcut_rect(*shortcut).contains(x, y))
        {
            return Hit::Shortcut(shortcut);
        }
        Hit::Background
    }

    /// The part of the screen that shows what the pointer being over `hit`
    /// looks like.
    fn hit_rect(&self, hit: Hit) -> Rect {
        match hit {
            Hit::Launcher => self.launcher(),
            Hit::TaskButton(key) => self
                .entry_position(key)
                .map(|position| self.task_button(position))
                .unwrap_or_default(),
            Hit::Preview(_) => self.preview.as_ref().map(|preview| preview.rect).unwrap_or_default(),
            Hit::Shortcut(shortcut) => self.shortcut_rect(shortcut),
            Hit::TitleButton(id, button) => self
                .index_of(id)
                .map(|index| self.windows[index].button(button))
                .unwrap_or_default(),
            Hit::Menu(_) => self.menu.as_ref().map(|(_, menu)| menu.rect).unwrap_or_default(),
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
    fn update_focus(&mut self) {
        let front = self.windows.iter().rev().find(|managed| !managed.minimized).map(Managed::id);
        if front == self.focus {
            return;
        }
        for (id, focused) in [(self.focus, false), (front, true)] {
            if let Some(index) = id.and_then(|id| self.index_of(id)) {
                self.windows[index].window.send(WindowEvent::Focus(focused));
                self.damage_window(index);
            }
        }
        self.focus = front;
        self.damage_taskbar();
        match front.and_then(|id| self.index_of(id)) {
            Some(index) => mirror!("focus {} {}", self.windows[index].id(), self.windows[index].title),
            None => mirror!("focus none"),
        }
    }

    /// Brings a window to the front and back on the screen if it was
    /// minimized.
    fn activate(&mut self, id: u32) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let mut managed = self.windows.remove(index);
        managed.minimized = false;
        self.windows.push(managed);
        self.damage_window(self.windows.len() - 1);
        self.damage_taskbar();
    }

    /// Takes a window off the screen; its button on the taskbar stays. The
    /// window goes behind all others, so that Alt+Tab comes to it last.
    fn minimize(&mut self, id: u32) {
        if let Some(index) = self.index_of(id) {
            self.damage_window(index);
            let mut managed = self.windows.remove(index);
            managed.minimized = true;
            self.windows.insert(0, managed);
            self.damage_taskbar();
            mirror!("window {id} minimized");
        }
    }

    /// Alt+Tab. The first press brings the window to the front that was
    /// there before the one in front; while Alt stays down, each further
    /// press goes one window further back in the order in which the windows
    /// were last used, and around. With Shift it goes the other way. The
    /// windows that are passed on the way stay where they were.
    fn switch_window(&mut self, forward: bool) {
        let (mut order, at) = match self.switching.take() {
            Some(round) => round,
            None => (
                self.windows.iter().rev().map(|managed| (managed.id(), managed.minimized)).collect(),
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
        let at = if forward { (at + 1) % count } else { (at + count - 1) % count };
        // Everything back to where it stood when the round began; a window
        // that was opened since stays in front of those.
        let place = |id: u32| order.iter().position(|&(other, _)| other == id);
        self.windows.sort_by_key(|managed| core::cmp::Reverse(place(managed.id()).map_or(0, |place| place + 1)));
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
        });
        self.damage_window(self.windows.len() - 1);
        self.damage_taskbar();
        WINDOWS_OPENED.fetch_add(1, Ordering::Release);
        WINDOWS.store(self.windows.len(), Ordering::Release);
        self.rebuild_entries();
    }

    fn remove_window(&mut self, id: u32) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.damage_window(index);
        self.windows.remove(index);
        WINDOWS.store(self.windows.len(), Ordering::Release);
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
    }

    // --- The buttons of the taskbar and what they bring up ----------------------

    /// Works out the buttons of the taskbar again: one for each window, or,
    /// if the settings say so, one for all windows of a program. They stand
    /// in the order in which their first windows were opened.
    fn rebuild_entries(&mut self) {
        let mut windows: Vec<(u32, Arc<Identity>)> =
            self.windows.iter().map(|managed| (managed.id(), managed.program.clone())).collect();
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

    // --- The icons of the desktop -------------------------------------------------

    /// Marks an icon of the desktop, or none.
    fn select_shortcut(&mut self, shortcut: Option<Shortcut>) {
        if shortcut == self.selected {
            return;
        }
        for changed in [self.selected, shortcut].into_iter().flatten() {
            self.add_damage(self.shortcut_rect(changed));
        }
        self.selected = shortcut;
        if let Some(shortcut) = shortcut {
            mirror!("icon {} selected", shortcut.label());
        }
    }

    /// Opens what an icon of the desktop stands for.
    fn open_shortcut(&mut self, shortcut: Shortcut) {
        let (program, argument) = shortcut.target();
        mirror!("icon {} opened", shortcut.label());
        if let Err(error) = apps::launch_own(program, argument.map(String::from)) {
            notice(&format!("{} cannot be opened: {error}.", shortcut.label()));
        }
    }

    // --- Menus and notices ----------------------------------------------------

    fn open_menu(&mut self, owner: MenuOwner, items: Vec<MenuItem>, x: i32, y: i32, above: bool) {
        self.close_menu(None);
        self.close_preview();
        if items.is_empty() {
            return;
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

    /// Takes the menu off the screen. `chosen` is the item the user picked,
    /// if any.
    fn close_menu(&mut self, chosen: Option<usize>) {
        let Some((owner, menu)) = self.menu.take() else {
            return;
        };
        self.add_damage(menu.outer());
        self.add_damage(self.launcher());
        if matches!(self.hover, Hit::Menu(_)) {
            self.hover = Hit::Background;
        }
        let item = chosen.and_then(|index| menu.items.get(index));
        match item {
            Some(item) => mirror!("menu chose {}", item.label),
            None => mirror!("menu closed"),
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
            MenuOwner::Shortcut(shortcut) => {
                if id == Some(DO_OPEN) {
                    self.open_shortcut(shortcut);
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
            DO_SHOW_DESKTOP => {
                // From the front to the back, which keeps their order.
                let ids: Vec<u32> = self.windows.iter().rev().map(Managed::id).collect();
                for id in ids {
                    self.minimize(id);
                }
            }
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

    // --- Commands -------------------------------------------------------------

    fn run_commands(&mut self) {
        let commands = core::mem::take(&mut *COMMANDS.lock());
        for command in commands {
            match command {
                Command::Add { window, at, program } => self.add_window(window, at, program),
                Command::Remove(id) => self.remove_window(id),
                Command::Raise(id) => self.activate(id),
                Command::Menu { window, x, y, items } => {
                    if let Some(index) = self.index_of(window) {
                        let client = self.windows[index].client();
                        self.open_menu(MenuOwner::Window(window), items, client.x + x, client.y + y, false);
                    }
                }
                Command::Notice(text) => self.show_notice(&text),
            }
        }
    }

    // --- Keyboard -------------------------------------------------------------

    fn on_key(&mut self, event: KeyEvent) {
        self.modifiers = event.modifiers;
        // Letting go of Alt ends a round of Alt+Tab.
        if !event.modifiers.alt {
            self.switching = None;
        }
        if !event.pressed {
            return;
        }
        let modifiers = event.modifiers;
        // The keys that belong to the desktop, whatever is on the screen.
        match event.key {
            Key::Tab if modifiers.alt => {
                self.close_menu(None);
                self.close_preview();
                self.drag = Drag::None;
                self.switch_window(!modifiers.shift);
                return;
            }
            Key::Function(4) if modifiers.alt => {
                self.close_menu(None);
                self.close_preview();
                if let Some(id) = self.focus {
                    self.close_window(id);
                }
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

    /// A key while a menu is open: the menu takes it.
    fn menu_key(&mut self, key: Key) {
        match key {
            Key::Escape => self.close_menu(None),
            Key::Up | Key::Down => {
                if let Some((_, menu)) = self.menu.as_mut() {
                    menu.step(key == Key::Down);
                    let rect = menu.rect;
                    self.add_damage(rect);
                }
            }
            Key::Enter => {
                if let Some(index) = self.menu.as_ref().and_then(|(_, menu)| menu.hovered) {
                    self.close_menu(Some(index));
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
            _ => self.hover,
        };
        if hit != self.hover {
            self.add_damage(self.hit_rect(self.hover));
            self.add_damage(self.hit_rect(hit));
            self.hover = hit;
            if let (Hit::Menu(item), Some((_, menu))) = (hit, self.menu.as_mut()) {
                // The pointer leaving an item for the space between items
                // does not take the mark from it.
                if item.is_some() {
                    menu.hovered = item;
                }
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
        mirror!("press {button:?} at {x} {y}: {hit:?}");

        // A menu is open: a press on one of its items chooses it, a press
        // anywhere else puts the menu away and then counts as usual.
        if self.menu.is_some() {
            match hit {
                Hit::Menu(Some(index)) => {
                    if button == MouseButton::Left {
                        self.close_menu(Some(index));
                    }
                    return;
                }
                Hit::Menu(None) => return,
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

        // A press anywhere but on an icon of the desktop takes the mark off
        // the icon that had it.
        if !matches!(hit, Hit::Shortcut(_)) {
            self.select_shortcut(None);
        }

        match (hit, button) {
            (Hit::Notice, _) => self.drop_notice(),
            (Hit::Launcher, MouseButton::Left | MouseButton::Right) => self.toggle_launcher(),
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
            (Hit::Shortcut(shortcut), MouseButton::Left) => {
                self.select_shortcut(Some(shortcut));
                if self.count_click(hit) == 2 {
                    self.last_click = None;
                    self.open_shortcut(shortcut);
                }
            }
            (Hit::Shortcut(shortcut), MouseButton::Right) => {
                self.select_shortcut(Some(shortcut));
                let items = vec![MenuItem::new(DO_OPEN, "Open")];
                self.open_menu(MenuOwner::Shortcut(shortcut), items, x, y, false);
            }
            (Hit::Taskbar, MouseButton::Right) => {
                let items = vec![
                    MenuItem::new(DO_TASK_MANAGER, "Task Manager").icon(Icon::Activity),
                    MenuItem::separator(),
                    MenuItem::new(DO_SHOW_DESKTOP, "Show the desktop"),
                ];
                self.open_menu(MenuOwner::System, items, x, self.taskbar().y - 6, true);
            }
            (Hit::Background, MouseButton::Right) => {
                // The three programs of the system one works with.
                let mut items = self.launcher_items();
                items.truncate(3);
                items.push(MenuItem::separator());
                items.push(MenuItem::new(DO_SHOW_DESKTOP, "Show the desktop"));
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
                self.add_damage(self.clock_rect());
                self.clock = clock;
                self.add_damage(self.clock_rect());
            }
        }
        if self.notice.as_ref().is_some_and(|notice| now >= notice.until) {
            self.drop_notice();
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
        if !self.settings.desktop_icons {
            self.selected = None;
        }
        self.rebuild_entries();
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

        let clock = self.clock_rect();
        let (date, time) = self.clock_text();
        let mut x = clock.x + 12;
        if self.settings.show_date {
            x = painter.text(x, text_y(clock), &date, theme::TEXT_MUTED) + 14;
        }
        painter.bold(x, text_y(clock), &time, theme::TEXT);
    }

    /// The icons of the desktop, each with its label below it.
    fn paint_shortcuts(&self, painter: &mut Painter<'_, '_>) {
        let backdrop = theme::backdrop(self.settings.backdrop);
        let side = icons::HUGE as i32;
        for shortcut in SHORTCUTS {
            let cell = self.shortcut_rect(shortcut);
            if cell.is_empty() {
                continue;
            }
            if self.selected == Some(shortcut) {
                painter.panel(
                    cell,
                    theme::RADIUS_CONTROL,
                    backdrop.blend(theme::ACCENT, 46),
                    backdrop.blend(theme::ACCENT, 120),
                );
            } else if self.hover == Hit::Shortcut(shortcut) {
                painter.round(cell, theme::RADIUS_CONTROL, backdrop.blend(theme::SURFACE, 130));
            }
            painter.icon(shortcut.icon(), icons::HUGE, cell.x + (cell.w - side) / 2, cell.y + 8, theme::TEXT);
            for (row, line) in shortcut.lines().iter().enumerate() {
                painter.text(
                    cell.x + (cell.w - font::text_width(line)) / 2,
                    cell.y + 8 + side + 5 + row as i32 * 17,
                    line,
                    theme::TEXT,
                );
            }
        }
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

            if self.settings.desktop_icons {
                self.paint_shortcuts(&mut painter);
            }
            for managed in self.windows.iter().filter(|managed| !managed.minimized) {
                if managed.outer().intersect(&rect).is_empty() {
                    continue;
                }
                self.paint_window(&mut painter, managed, self.focus == Some(managed.id()));
            }
            if !self.taskbar().intersect(&rect).is_empty() {
                self.paint_taskbar(&mut painter);
            }
            if let Some(notice) = &self.notice {
                self.paint_notice(&mut painter, notice);
            }
            if let Some(preview) = &self.preview {
                preview.paint(&mut painter);
            }
            if let Some((_, menu)) = &self.menu {
                menu.paint(&mut painter);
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
            let soon = self.resting.is_some() || self.left_preview.is_some();
            task::wait_timeout(if soon { HOVER_WAKEUP_MS } else { IDLE_WAKEUP_MS });
        }

        input::set_consumer(None);
        SHOWING.store(false, Ordering::Release);
        DESKTOP_TASK.store(0, Ordering::Release);
        // Commands that came too late are dropped with their windows.
        COMMANDS.lock().clear();
    }
}
