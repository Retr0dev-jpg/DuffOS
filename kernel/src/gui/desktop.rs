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

use super::canvas::{Canvas, Corners, Rect};
use super::font::{self, CELL_W, Weight};
use super::icons::{self, Icon};
use super::menu::{Menu, MenuItem};
use super::painter::{Painter, text_y};
use super::theme;
use super::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::apps::{self, Kind};
use crate::drivers::framebuffer::{Color, FramebufferInfo};
use crate::drivers::ps2;
use crate::input::{self, Event};
use crate::power::{self, Action};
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
const DO_NOTEPAD: u16 = 1;
const DO_EXPLORER: u16 = 2;
const DO_PROMPT: u16 = 3;
const DO_RESTART: u16 = 4;
const DO_SHUT_DOWN: u16 = 5;
const DO_SHOW_DESKTOP: u16 = 6;
const DO_RESTORE: u16 = 10;
const DO_MINIMIZE: u16 = 11;
const DO_MAXIMIZE: u16 = 12;
const DO_CLOSE: u16 = 13;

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
/// What the rest of the system asks of the desktop.
static COMMANDS: Mutex<Vec<Command>> = Mutex::new("desktop-commands", Vec::new());

/// Something the rest of the system asks of the desktop.
pub enum Command {
    /// Put a window on the screen, in front of the others: with the top-left
    /// corner of its frame at `at`, or wherever there is room.
    Add { window: Arc<Window>, at: Option<(i32, i32)> },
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
    /// The button of a window on the taskbar.
    TaskButton(u32),
    /// The taskbar where it is empty, and the clock.
    Taskbar,
    Title(u32),
    TitleButton(u32, FrameButton),
    Edge(u32, Edges),
    Client(u32),
    /// The open menu: one of its items, or the space between them.
    Menu(Option<usize>),
    Notice,
}

/// Whom the open menu belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuOwner {
    /// A program: it is told what was chosen.
    Window(u32),
    /// The desktop: the list of programs, or what a right click on the
    /// background or the taskbar shows.
    System,
    /// The desktop, for one window: what a right click on its title bar or
    /// its button on the taskbar shows.
    Frame(u32),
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
    notice: Option<Notice>,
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
}

impl Desktop {
    /// A desktop for the given screen, without windows. Returns `None` if
    /// there is not enough memory for the copy of the screen.
    pub fn new(fb: FramebufferInfo) -> Option<Self> {
        let mut back = Vec::new();
        back.try_reserve_exact(fb.width.checked_mul(fb.height)?).ok()?;
        back.resize(fb.width * fb.height, theme::DESKTOP.to_native());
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
            notice: None,
            switching: None,
            cascade: 0,
            clock: fs::clock(),
            clock_read: time::ticks(),
            damage: Vec::new(),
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
        let width = font::text_width(&date) + font::text_width(&time) + 14 + 2 * 12;
        Rect::new(bar.right() - width, bar.y + 1, width, TASKBAR_HEIGHT - 1)
    }

    /// The button on the taskbar of the window that is number `position` in
    /// the order in which the windows were opened.
    fn task_button(&self, position: usize) -> Rect {
        let launcher = self.launcher();
        let start = launcher.right() + 12;
        let room = (self.clock_rect().x - 8 - start).max(0);
        let count = self.windows.len().max(1) as i32;
        let gap = 6;
        let width = ((room - gap * (count - 1)) / count).clamp(28, TASK_BUTTON_WIDTH);
        Rect::new(start + position as i32 * (width + gap), launcher.y, width, TASK_BUTTON_HEIGHT)
    }

    /// The place of a window on the taskbar: the windows stand there in the
    /// order in which they were opened.
    fn task_position(&self, id: u32) -> usize {
        self.windows.iter().filter(|other| other.id() < id).count()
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
        if self.notice.as_ref().is_some_and(|notice| notice.rect.contains(x, y)) {
            return Hit::Notice;
        }
        if self.taskbar().contains(x, y) {
            if self.launcher().contains(x, y) {
                return Hit::Launcher;
            }
            for managed in &self.windows {
                if self.task_button(self.task_position(managed.id())).contains(x, y) {
                    return Hit::TaskButton(managed.id());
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
        Hit::Background
    }

    /// The part of the screen that shows what the pointer being over `hit`
    /// looks like.
    fn hit_rect(&self, hit: Hit) -> Rect {
        match hit {
            Hit::Launcher => self.launcher(),
            Hit::TaskButton(id) => self.task_button(self.task_position(id)),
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
    fn add_window(&mut self, window: Arc<Window>, at: Option<(i32, i32)>) {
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
        let title = window.title();
        mirror!("window {} opened: {} at {} {} {} {}", window.id(), title, frame.x, frame.y, frame.w, frame.h);
        self.windows.push(Managed {
            title_version: window.title_version(),
            title,
            window,
            frame,
            restore: frame,
            maximized: false,
            minimized: false,
        });
        self.damage_window(self.windows.len() - 1);
        self.damage_taskbar();
        WINDOWS_OPENED.fetch_add(1, Ordering::Release);
        WINDOWS.store(self.windows.len(), Ordering::Release);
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
    }

    // --- Menus and notices ----------------------------------------------------

    fn open_menu(&mut self, owner: MenuOwner, items: Vec<MenuItem>, x: i32, y: i32, above: bool) {
        self.close_menu(None);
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
        }
    }

    /// Carries out an item of the desktop's own menus.
    fn system_action(&mut self, action: u16) {
        let launch = |kind: Kind| {
            if let Err(error) = apps::launch(kind, None) {
                notice(&format!("{} cannot be opened: {error}.", kind.title()));
            }
        };
        match action {
            DO_NOTEPAD => launch(Kind::Notepad),
            DO_EXPLORER => launch(Kind::FileExplorer),
            DO_PROMPT => launch(Kind::CommandPrompt),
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

    fn launcher_items() -> Vec<MenuItem> {
        vec![
            MenuItem::new(DO_NOTEPAD, "Notepad").icon(Icon::Notepad),
            MenuItem::new(DO_EXPLORER, "File Explorer").icon(Icon::Folder),
            MenuItem::new(DO_PROMPT, "Command Prompt").icon(Icon::Terminal),
            MenuItem::separator(),
            MenuItem::new(DO_RESTART, "Restart").icon(Icon::Restart),
            MenuItem::new(DO_SHUT_DOWN, "Shut down").icon(Icon::Power),
        ]
    }

    fn toggle_launcher(&mut self) {
        if matches!(self.menu, Some((MenuOwner::System, _))) {
            self.close_menu(None);
            return;
        }
        let launcher = self.launcher();
        self.open_menu(
            MenuOwner::System,
            Self::launcher_items(),
            launcher.x,
            self.taskbar().y - 6,
            true,
        );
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
                Command::Add { window, at } => self.add_window(window, at),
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
                self.drag = Drag::None;
                self.switch_window(!modifiers.shift);
                return;
            }
            Key::Function(4) if modifiers.alt => {
                self.close_menu(None);
                if let Some(id) = self.focus {
                    self.close_window(id);
                }
                return;
            }
            Key::System => {
                self.toggle_launcher();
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
            (Hit::TaskButton(id), MouseButton::Left) => {
                let in_front = self.focus == Some(id);
                if in_front {
                    self.minimize(id);
                } else {
                    self.activate(id);
                }
            }
            (Hit::TaskButton(id), MouseButton::Right) => self.frame_menu(id, x, self.taskbar().y - 6, true),
            (Hit::Taskbar, MouseButton::Right) => {
                let items = vec![MenuItem::new(DO_SHOW_DESKTOP, "Show the desktop")];
                self.open_menu(MenuOwner::System, items, x, self.taskbar().y - 6, true);
            }
            (Hit::Background, MouseButton::Right) => {
                let mut items = Self::launcher_items();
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

        for managed in &self.windows {
            let id = managed.id();
            let area = self.task_button(self.task_position(id));
            let focused = self.focus == Some(id);
            if focused {
                painter.panel(area, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
                // The mark of the window in front.
                let mark = (area.w / 3).clamp(12, 48);
                painter.round(
                    Rect::new(area.x + (area.w - mark) / 2, area.bottom() - 3, mark, 3),
                    1,
                    theme::ACCENT,
                );
            } else if self.hover == Hit::TaskButton(id) {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            let color = if managed.minimized { theme::TEXT_MUTED } else { theme::TEXT };
            painter.icon(managed.window.icon(), icons::SMALL, area.x + 9, area.y + (area.h - icons::SMALL as i32) / 2, color);
            let text_x = area.x + 9 + icons::SMALL as i32 + 8;
            if area.right() - 8 - text_x >= 3 * CELL_W as i32 {
                painter.text_fitted(text_x, text_y(area), &managed.title, area.right() - 8 - text_x, color, Weight::Regular);
            }
        }

        let clock = self.clock_rect();
        let (date, time) = self.clock_text();
        let x = painter.text(clock.x + 12, text_y(clock), &date, theme::TEXT_MUTED);
        painter.bold(x + 14, text_y(clock), &time, theme::TEXT);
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
            canvas.clear(theme::DESKTOP.to_native());
            // Everything is drawn in the coordinates of the screen.
            let mut painter = Painter::with_origin(&mut canvas, rect.x, rect.y);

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
            self.tick();
            self.update_focus();
            self.update_screen();
            SHOWING.store(true, Ordering::Release);

            let now = time::ticks();
            if now.saturating_sub(last_poll) * time::MS_PER_TICK >= IDLE_WAKEUP_MS {
                last_poll = now;
                ps2::poll();
            }
            task::wait_timeout(IDLE_WAKEUP_MS);
        }

        input::set_consumer(None);
        SHOWING.store(false, Ordering::Release);
        DESKTOP_TASK.store(0, Ordering::Release);
        // Commands that came too late are dropped with their windows.
        COMMANDS.lock().clear();
    }
}
