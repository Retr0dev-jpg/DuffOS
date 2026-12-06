//! The desktop: a plain background, the windows of the programs and the
//! mouse pointer.
//!
//! One task runs the desktop. It takes the events of the input subsystem,
//! moves the pointer, lets the user bring a window to the front by clicking
//! it and move it by its title bar, and passes everything else on to the
//! window it concerns. Keys go to the window in front, which is the one that
//! has the focus; Alt+Tab brings the next window to the front.
//!
//! Drawing is done on a copy of the screen in ordinary memory (the back
//! buffer). Only the rectangles in which something changed are painted
//! again there, from back to front, and then copied to the framebuffer, so
//! nothing ever flickers.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_kcore::mouse::{Buttons, MousePacket};

use super::canvas::{Canvas, Rect};
use super::font::{CELL_H, TextStyle};
use super::window::{Window, WindowEvent};
use crate::drivers::framebuffer::{Color, FramebufferInfo};
use crate::drivers::ps2;
use crate::input::{self, Event};
use crate::task::{self, TaskId};
use crate::time;

const BACKGROUND: Color = Color::hex(0x3A6EA5);
const FRAME: Color = Color::hex(0x101010);
const TITLE_FOCUSED: Color = Color::hex(0x0A246A);
const TITLE_UNFOCUSED: Color = Color::hex(0x7F7F7F);
const TITLE_TEXT_FOCUSED: Color = Color::hex(0xFFFFFF);
const TITLE_TEXT_UNFOCUSED: Color = Color::hex(0xD4D0C8);
const POINTER_OUTLINE: Color = Color::hex(0x000000);
const POINTER_FILL: Color = Color::hex(0xFFFFFF);

/// Width of the line around a window.
const BORDER: i32 = 1;
/// Height of the title bar.
const TITLE_HEIGHT: i32 = CELL_H as i32 + 6;
/// Distance of the title text from the left edge of the title bar.
const TITLE_INDENT: i32 = 6;
/// How much of a window must stay on the screen when it is moved.
const KEEP_VISIBLE: i32 = 48;

/// The mouse pointer: `X` is outline, `.` is fill. The tip is the top-left
/// corner.
const POINTER: [&[u8]; 19] = [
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
const POINTER_WIDTH: i32 = 12;
const POINTER_HEIGHT: i32 = POINTER.len() as i32;

/// Two presses count as a double click if they are at most this many ticks
/// and this many pixels apart.
const DOUBLE_CLICK_TICKS: u64 = 50;
const DOUBLE_CLICK_DISTANCE: i32 = 4;

/// The desktop sleeps this long at most, then looks whether the keyboard
/// controller has something that did not announce itself.
const IDLE_WAKEUP_MS: u64 = 250;
/// More damaged rectangles than this are merged into one.
const MAX_DAMAGE_RECTS: usize = 8;

/// Slot number of the desktop's task plus one; zero while it does not run.
static DESKTOP_TASK: AtomicUsize = AtomicUsize::new(0);
/// A window has new contents for the screen.
static REDRAW: AtomicBool = AtomicBool::new(false);
/// The desktop has been asked to end.
static STOP: AtomicBool = AtomicBool::new(false);
/// The desktop has put its first picture on the screen.
static SHOWING: AtomicBool = AtomicBool::new(false);

fn wake_desktop() {
    if let Some(slot) = DESKTOP_TASK.load(Ordering::Acquire).checked_sub(1) {
        task::wake(TaskId::from_index(slot));
    }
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

/// A window and its place on the screen.
struct Placed {
    window: Arc<Window>,
    /// Top-left corner of the frame.
    x: i32,
    y: i32,
}

impl Placed {
    /// The whole window, frame included.
    fn frame(&self) -> Rect {
        Rect::new(
            self.x,
            self.y,
            self.window.width() as i32 + 2 * BORDER,
            self.window.height() as i32 + TITLE_HEIGHT + 3 * BORDER,
        )
    }

    fn title_bar(&self) -> Rect {
        Rect::new(self.x + BORDER, self.y + BORDER, self.window.width() as i32, TITLE_HEIGHT)
    }

    /// The part that belongs to the program.
    fn client(&self) -> Rect {
        Rect::new(
            self.x + BORDER,
            self.y + TITLE_HEIGHT + 2 * BORDER,
            self.window.width() as i32,
            self.window.height() as i32,
        )
    }
}

/// Size of the frame around a client area of the given size, for placing
/// windows before they are created.
pub fn frame_size(client_width: usize, client_height: usize) -> (usize, usize) {
    (
        client_width + 2 * BORDER as usize,
        client_height + TITLE_HEIGHT as usize + 3 * BORDER as usize,
    )
}

/// The press of the mouse button that could become a double click.
struct Click {
    /// Address of the window, which is only compared, never used.
    window: usize,
    x: i32,
    y: i32,
    tick: u64,
}

/// The desktop's state. Created by the boot sequence, then moved into the
/// desktop's task.
pub struct Desktop {
    fb: FramebufferInfo,
    /// The screen as it should be, `fb.width * fb.height` native pixels.
    back: Vec<u32>,
    /// The windows from back to front. The last one has the focus.
    windows: Vec<Placed>,
    pointer: (i32, i32),
    buttons: Buttons,
    /// While the front window is being moved: where in its frame the
    /// pointer holds it.
    drag: Option<(i32, i32)>,
    last_click: Option<Click>,
    /// The parts of the screen that have to be painted again.
    damage: Vec<Rect>,
    title_focused: TextStyle,
    title_unfocused: TextStyle,
}

impl Desktop {
    /// A desktop for the given screen, without windows. Returns `None` if
    /// there is not enough memory for the copy of the screen.
    pub fn new(fb: FramebufferInfo) -> Option<Self> {
        let mut back = Vec::new();
        back.try_reserve_exact(fb.width.checked_mul(fb.height)?).ok()?;
        back.resize(fb.width * fb.height, BACKGROUND.to_native());
        Some(Self {
            fb,
            back,
            windows: Vec::new(),
            pointer: (fb.width as i32 / 2, fb.height as i32 / 2),
            buttons: Buttons::default(),
            drag: None,
            last_click: None,
            damage: Vec::new(),
            title_focused: TextStyle::new(TITLE_TEXT_FOCUSED, TITLE_FOCUSED),
            title_unfocused: TextStyle::new(TITLE_TEXT_UNFOCUSED, TITLE_UNFOCUSED),
        })
    }

    /// Puts a window on the desktop, in front of the others, with the
    /// top-left corner of its frame at `(x, y)`.
    pub fn add_window(&mut self, window: Arc<Window>, x: i32, y: i32) {
        self.windows.push(Placed { window, x, y });
    }

    /// Number of windows on the desktop.
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    fn screen(&self) -> Rect {
        Rect::new(0, 0, self.fb.width as i32, self.fb.height as i32)
    }

    fn pointer_rect(&self) -> Rect {
        Rect::new(self.pointer.0, self.pointer.1, POINTER_WIDTH, POINTER_HEIGHT)
    }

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

    /// Index of the frontmost window at a point of the screen.
    fn window_at(&self, x: i32, y: i32) -> Option<usize> {
        self.windows.iter().rposition(|placed| placed.frame().contains(x, y))
    }

    /// Brings a window to the front, which also gives it the focus.
    fn raise(&mut self, index: usize) {
        if index + 1 == self.windows.len() {
            return;
        }
        // The title bar of the window that was in front changes colour.
        if let Some(front) = self.windows.last() {
            self.add_damage(front.frame());
        }
        let placed = self.windows.remove(index);
        self.add_damage(placed.frame());
        self.windows.push(placed);
    }

    fn on_key(&mut self, event: KeyEvent) {
        if !event.pressed {
            return;
        }
        if event.key == Key::Tab && event.modifiers.alt {
            // The window at the very back comes to the front, so repeated
            // presses go through all windows.
            if self.windows.len() > 1 {
                self.drag = None;
                self.raise(0);
            }
            return;
        }
        if let Some(front) = self.windows.last() {
            front.window.send(WindowEvent::Key(event));
        }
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

        if let (Some((grab_x, grab_y)), Some(front)) = (self.drag, self.windows.last()) {
            let frame = front.frame();
            // The title bar must stay where the pointer can reach it.
            let new_x = (x - grab_x).clamp(KEEP_VISIBLE - frame.w, screen.w - KEEP_VISIBLE);
            let new_y = (y - grab_y).clamp(0, (screen.h - TITLE_HEIGHT).max(0));
            if (new_x, new_y) != (frame.x, frame.y) {
                self.add_damage(frame);
                if let Some(front) = self.windows.last_mut() {
                    front.x = new_x;
                    front.y = new_y;
                }
                self.add_damage(frame.translate(new_x - frame.x, new_y - frame.y));
            }
        }
    }

    fn on_press(&mut self) {
        let (x, y) = self.pointer;
        let Some(index) = self.window_at(x, y) else {
            self.last_click = None;
            return;
        };
        self.raise(index);
        let Some(front) = self.windows.last() else {
            return;
        };
        if front.title_bar().contains(x, y) {
            self.drag = Some((x - front.x, y - front.y));
            self.last_click = None;
            return;
        }
        let client = front.client();
        if !client.contains(x, y) {
            return;
        }
        let now = time::ticks();
        let window = Arc::as_ptr(&front.window) as usize;
        let double = self.last_click.as_ref().is_some_and(|last| {
            last.window == window
                && now.saturating_sub(last.tick) <= DOUBLE_CLICK_TICKS
                && (last.x - x).abs() <= DOUBLE_CLICK_DISTANCE
                && (last.y - y).abs() <= DOUBLE_CLICK_DISTANCE
        });
        front.window.send(WindowEvent::MouseDown {
            x: x - client.x,
            y: y - client.y,
            double,
        });
        // A third press starts over instead of counting as another double.
        self.last_click = (!double).then_some(Click { window, x, y, tick: now });
    }

    fn on_mouse(&mut self, packet: MousePacket) {
        if packet.dx != 0 || packet.dy != 0 {
            self.move_pointer(packet.dx as i32, packet.dy as i32);
        }
        if packet.buttons.left && !self.buttons.left {
            self.on_press();
        }
        if !packet.buttons.left {
            self.drag = None;
        }
        if packet.wheel != 0 {
            let (x, y) = self.pointer;
            if let Some(index) = self.window_at(x, y) {
                self.windows[index].window.send(WindowEvent::Wheel(packet.wheel as i32));
            }
        }
        self.buttons = packet.buttons;
    }

    /// Finds out which windows have new contents.
    fn collect_window_damage(&mut self) {
        for index in 0..self.windows.len() {
            let placed = &self.windows[index];
            let dirty = placed.window.with_surface(|surface| surface.take_dirty());
            let client = placed.client();
            if !dirty.is_empty() {
                self.add_damage(dirty.translate(client.x, client.y));
            }
        }
    }

    /// Paints one damaged rectangle into the back buffer.
    fn paint(&mut self, rect: Rect) {
        let (width, height) = (self.fb.width, self.fb.height);
        let mut back = Canvas::from_slice(&mut self.back, width, height, width);
        let mut canvas = back.region(rect);
        // Everything below is drawn in the coordinates of the screen.
        let (ox, oy) = (rect.x, rect.y);

        canvas.clear(BACKGROUND.to_native());
        let front = self.windows.len().saturating_sub(1);
        for (index, placed) in self.windows.iter().enumerate() {
            let frame = placed.frame();
            if frame.intersect(&rect).is_empty() {
                continue;
            }
            let (bar, style) = if index == front {
                (TITLE_FOCUSED, &self.title_focused)
            } else {
                (TITLE_UNFOCUSED, &self.title_unfocused)
            };
            let title = placed.title_bar();
            let client = placed.client();
            canvas.frame_rect(frame.translate(-ox, -oy), FRAME.to_native());
            canvas.fill_rect(title.translate(-ox, -oy), bar.to_native());
            canvas.draw_text(
                title.x + TITLE_INDENT - ox,
                title.y + (TITLE_HEIGHT - CELL_H as i32) / 2 - oy,
                placed.window.title(),
                style,
            );
            // The line between the title bar and the client area.
            canvas.fill_rect(
                Rect::new(title.x - ox, title.bottom() - oy, title.w, BORDER),
                FRAME.to_native(),
            );
            placed.window.with_surface(|surface| {
                let source = surface.canvas();
                canvas.copy_from(&source, source.bounds(), client.x - ox, client.y - oy);
            });
        }

        let (px, py) = self.pointer;
        for (row, line) in POINTER.iter().enumerate() {
            for (column, &dot) in line.iter().enumerate() {
                let color = match dot {
                    b'X' => POINTER_OUTLINE,
                    b'.' => POINTER_FILL,
                    _ => continue,
                };
                canvas.put_pixel(px + column as i32 - ox, py + row as i32 - oy, color.to_native());
            }
        }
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
            while let Some(event) = input::pop() {
                match event {
                    Event::Key(key) => self.on_key(key),
                    Event::Mouse(packet) => self.on_mouse(packet),
                }
            }
            if REDRAW.swap(false, Ordering::AcqRel) {
                self.collect_window_damage();
            }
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
    }
}
