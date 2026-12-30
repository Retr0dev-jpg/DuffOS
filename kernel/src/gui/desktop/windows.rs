//! The windows on the desktop: which is in front and has the keyboard,
//! their places and sizes, how they come and go, and their buttons on the
//! taskbar with the small pictures those bring up.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use duffos_gfx::frame::{self, Stand};
use duffos_kcore::places::{Edges, Place};
use duffos_lang::tr;

use super::geometry::{FrameButton, Hit};
use super::menus::MenuOwner;
use super::mouse::Drag;
use super::{BORDER, Desktop, TASK_BUTTONS, TITLE_HEIGHT, WINDOWS, WINDOWS_OPENED, frame_size, notice};
use crate::apps::Identity;
use crate::gui::canvas::Rect;
use crate::gui::preview::Preview;
use crate::gui::window::{Window, WindowEvent};
use crate::user;

/// How much of the screen stays free on either side of a window that is
/// given the size its program asks for.
const ASKED_MARGIN: i32 = 8;
/// Where the first window goes that has no place of its own, and how far
/// from it the next ones go.
const CASCADE_START: (i32, i32) = (72, 48);
const CASCADE_STEP: i32 = 30;
const CASCADE_COUNT: usize = 8;

/// A button on the taskbar: a window, or all windows of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TaskEntry {
    /// The program the windows belong to.
    pub(super) program: Arc<Identity>,
    /// The numbers of the windows, in the order they were opened in.
    pub(super) windows: Vec<u32>,
}

impl TaskEntry {
    /// What tells the button from the others: its first window.
    pub(super) fn key(&self) -> u32 {
        self.windows.first().copied().unwrap_or(0)
    }

    /// Whether the button stands for more than one window.
    pub(super) fn many(&self) -> bool {
        self.windows.len() > 1
    }
}

/// A window and its place on the screen.
pub(super) struct Managed {
    pub(super) window: Arc<Window>,
    /// The program the window belongs to.
    pub(super) program: Arc<Identity>,
    /// The title as it was last read from the window.
    pub(super) title: String,
    pub(super) title_version: u32,
    /// The whole window, frame included.
    pub(super) frame: Rect,
    /// The place on the screen the window was put in, if it was: all of the
    /// screen, a half or a quarter. The frame follows from it.
    pub(super) place: Option<Place>,
    /// The frame the window goes back to when it leaves that place.
    pub(super) restore: Rect,
    /// It has the whole screen, and its frame is around that, where nobody sees it. How it
    /// stands afterwards is in the two above.
    pub(super) is_whole: bool,
    pub(super) minimized: bool,
    /// When it was last used, as [`Desktop::used`] counts.
    used: u64,
    /// The window is the background of the screen: it has no frame, and
    /// its place is behind all others.
    pub(super) backdrop: bool,
}

impl Managed {
    pub(super) fn id(&self) -> u32 {
        self.window.id()
    }

    /// Whether it is a tool: of the main window of its program, and with no button of
    /// its own on the taskbar.
    pub(super) fn is_tool(&self) -> bool {
        self.window.tool_of().is_some()
    }

    /// The number of the window it belongs to if it is a tool, and its own if not. All
    /// that have the same stand together, and come and go together.
    pub(super) fn main(&self) -> u32 {
        self.window.group()
    }

    pub(super) fn title_bar(&self) -> Rect {
        frame::title_bar(self.frame)
    }

    /// The part that belongs to the program.
    pub(super) fn client(&self) -> Rect {
        if self.backdrop { self.frame } else { frame::client(self.frame) }
    }

    pub(super) fn button(&self, button: FrameButton) -> Rect {
        frame::button(self.frame, button)
    }

    /// How it stands on the screen.
    pub(super) fn stand(&self) -> Stand {
        match self.place {
            _ if self.is_whole => Stand::Full,
            None => Stand::Loose,
            Some(Place::Full) => Stand::Full,
            Some(_) => Stand::Beside,
        }
    }

    /// What a point of the window stands for: one on the line around it for
    /// the point beside the line. A place puts that line at the edge of the
    /// screen, and there a pointer ends that is thrown at the bar to scroll
    /// with; it is to find the bar, and not a title that comes along.
    pub(super) fn beside_line(&self, (x, y): (i32, i32)) -> (i32, i32) {
        if self.backdrop || !self.frame.contains(x, y) {
            return (x, y);
        }
        let inner = self.frame.inset(BORDER);
        (x.min(inner.right() - 1).max(inner.x), y.min(inner.bottom() - 1).max(inner.y))
    }

    /// Everything the window puts on the screen, its shadow included.
    pub(super) fn outer(&self) -> Rect {
        if self.backdrop { self.frame } else { self.stand().reach(self.frame) }
    }

    /// The part of the screen in which nothing can be seen of what is behind it.
    pub(super) fn covers(&self) -> Rect {
        if self.backdrop {
            // As far as its picture goes.
            let (width, height) = self.window.size();
            let picture = Rect::new(self.frame.x, self.frame.y, width as i32, height as i32);
            return self.frame.intersect(&picture);
        }
        self.stand().covers(self.frame)
    }

    /// The smallest frame the window can have.
    pub(super) fn min_frame(&self) -> (i32, i32) {
        let (width, height) = self.window.min_size();
        let (width, height) = frame_size(width, height);
        (width as i32, height as i32)
    }

    /// The edges the pointer can take hold of to change the size. A place
    /// puts some of them at the edge of what windows can use (`work`): there
    /// is nowhere to pull those to, and a pointer that is thrown to the top
    /// of the screen is to find the title there.
    pub(super) fn handles(&self, work: Rect) -> Edges {
        let loose = self.place.is_none() && !self.is_whole;
        Edges {
            left: loose || self.frame.x > work.x,
            right: loose || self.frame.right() < work.right(),
            top: loose || self.frame.y > work.y,
            bottom: loose || self.frame.bottom() < work.bottom(),
        }
    }
}

impl Desktop {
    // --- Windows ------------------------------------------------------------

    /// Tells the windows which of them has the focus now, if that changed.
    /// It is the window in front; the background has it instead when the
    /// user gave it to it, and when no window is on the screen. A window
    /// with tools does not have to be in front of them for that: among those
    /// it is the one that was used last.
    pub(super) fn update_focus(&mut self) {
        let on_screen = || self.windows.iter().rev().filter(|managed| !managed.minimized && !managed.backdrop);
        let front = on_screen().next().map(Managed::main);
        let front = on_screen()
            .filter(|managed| Some(managed.main()) == front)
            .max_by_key(|managed| managed.used)
            .map(Managed::id);
        let focus = match (front, self.backdrop()) {
            // The system asks something: no window has the keyboard.
            _ if self.guard.is_open() => None,
            (Some(front), _) if !self.desk_focus => Some(front),
            (_, Some(backdrop)) => Some(backdrop),
            (front, None) => front,
        };
        if focus == self.focus {
            return;
        }
        // Before the windows are told: a program that hears that it has the keyboard may use the clipboard at once.
        user::set_front(focus);
        for (id, focused) in [(self.focus, false), (focus, true)] {
            if let Some(index) = id.and_then(|id| self.index_of(id)) {
                self.windows[index].window.send(WindowEvent::Focus(focused));
                // The background has no frame that shows who has the focus:
                // its program draws what there is to show.
                if !self.windows[index].backdrop {
                    self.damage_frame(index);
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

    /// The window whose button on the taskbar stands for the one with the focus.
    pub(super) fn focused_main(&self) -> Option<u32> {
        self.focus.and_then(|id| self.index_of(id)).map(|index| self.windows[index].main())
    }

    /// Takes a window and its tools out of the pile, or a tool and all that it belongs
    /// to: from the back to the front, as they are to stand in it again.
    fn take_group(&mut self, main: u32) -> Vec<Managed> {
        let mut group: Vec<Managed> = self.windows.extract_if(.., |managed| managed.main() == main).collect();
        group.sort_by_key(|managed| (managed.is_tool(), managed.used));
        group
    }

    /// Brings a window to the front and back on the screen if it was
    /// minimized, and with it whatever belongs to it: its tools stay in front of
    /// it. The background stays behind everything: it is given the
    /// keyboard. As long as a panel of the system waits in front of a window for what the
    /// user chooses for its program, it is the panel that is given the keyboard.
    pub(super) fn activate(&mut self, id: u32) {
        let Some(mut index) = self.index_of(id) else {
            return;
        };
        let main = self.windows[index].main();
        if let Some(panel) = self.windows.iter().position(|other| other.main() == main && other.window.is_panel()) {
            index = panel;
        }
        if self.windows[index].backdrop {
            self.desk_focus = true;
            return;
        }
        self.desk_focus = false;
        self.used += 1;
        self.windows[index].used = self.used;
        for mut managed in self.take_group(self.windows[index].main()) {
            managed.minimized = false;
            self.windows.push(managed);
            self.damage_window(self.windows.len() - 1);
        }
        self.damage_taskbar();
    }

    /// Takes a window off the screen, and its tools with it; its button on the
    /// taskbar stays. A tool has none that could bring it back, so it takes
    /// along what it belongs to. The window goes behind all others, so that
    /// Alt+Tab comes to it last.
    pub(super) fn minimize(&mut self, id: u32) {
        if let Some(index) = self.index_of(id)
            && !self.windows[index].backdrop
        {
            let main = self.windows[index].main();
            let mut group = self.take_group(main);
            for managed in &mut group {
                self.add_damage(managed.outer());
                managed.minimized = true;
            }
            // Behind all others, and in front of the background.
            let behind = self.windows.iter().take_while(|managed| managed.backdrop).count();
            self.windows.splice(behind..behind, group);
            self.damage_taskbar();
            mirror!("window {main} minimized");
        }
    }

    /// Shows the desktop: takes every window off the screen and gives the
    /// background the keyboard. Asked again while no window is on the
    /// screen, it brings back the windows it took off.
    pub(super) fn show_desktop(&mut self) {
        // From the front to the back, which keeps their order.
        let on_screen: Vec<u32> = self
            .windows
            .iter()
            .rev()
            .filter(|managed| !managed.minimized && !managed.backdrop && !managed.is_tool())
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
    /// windows that are passed on the way stay where they were. Tools come along
    /// with the window they belong to.
    pub(super) fn switch_window(&mut self, forward: bool) {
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
                    .filter(|managed| !managed.backdrop && !managed.is_tool())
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
            core::cmp::Reverse(if managed.backdrop { usize::MAX } else { place(managed.main()).map_or(0, |place| place + 1) })
        });
        for managed in &mut self.windows {
            if let Some(&(_, minimized)) = order.iter().find(|&&(id, _)| id == managed.main()) {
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
    pub(super) fn set_frame(&mut self, index: usize, frame: Rect) -> bool {
        if self.windows[index].frame == frame {
            return true;
        }
        let width = (frame.w - 2 * BORDER).max(1) as usize;
        let height = (frame.h - 2 * BORDER - TITLE_HEIGHT).max(1) as usize;
        if !self.windows[index].window.resize(width, height) {
            notice(tr("There is not enough memory to make this window larger."));
            return false;
        }
        self.damage_window(index);
        self.windows[index].frame = frame;
        self.damage_window(index);
        true
    }

    /// Where a tool goes: on the window it belongs to, below the title of that one. A panel goes in the
    /// middle of it.
    fn on_main(&self, window: &Window) -> Option<(i32, i32)> {
        let main = &self.windows[self.index_of(window.tool_of()?)?];
        let (width, height) = window.size();
        let (width, height) = frame_size(width, height);
        let work = self.work();
        if window.is_panel() {
            let middle = |from: i32, room: i32, size: usize| from + (room - size as i32) / 2;
            let (x, y) = (middle(main.frame.x, main.frame.w, width), middle(main.frame.y, main.frame.h, height));
            return Some((x.min(work.right() - width as i32).max(work.x), y.min(work.bottom() - height as i32).max(work.y)));
        }
        // Each further one lets the title of the one before show.
        let step = self.windows.iter().filter(|other| other.window.tool_of() == window.tool_of()).count() as i32 * CASCADE_STEP;
        let x = main.frame.right() - width as i32 - TITLE_HEIGHT - step;
        let y = main.frame.y + 2 * TITLE_HEIGHT + step;
        Some((x.min(work.right() - width as i32).max(work.x), y.min(work.bottom() - height as i32).max(work.y)))
    }

    /// Puts a new window on the screen.
    pub(super) fn add_window(&mut self, window: Arc<Window>, at: Option<(i32, i32)>, program: Arc<Identity>) {
        let work = self.work();
        let (width, height) = window.size();
        let (frame_width, frame_height) = frame_size(width, height);
        let (mut w, mut h) = (frame_width as i32, frame_height as i32);
        let (x, y) = match at.or_else(|| self.on_main(&window)) {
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
        // Things may be to look otherwise since the window was made.
        window.follow_look();
        // The number first, then the title: the program runs meanwhile, and
        // a title it sets between the two is then seen as a change at the
        // next frame. The other way round it would be missed for good.
        let title_version = window.title_version();
        let title = window.title();
        let id = window.id();
        mirror!("window {id} opened: {} at {} {} {} {}", title, frame.x, frame.y, frame.w, frame.h);
        self.windows.push(Managed {
            title_version,
            title,
            window,
            program,
            frame,
            place: None,
            restore: frame,
            is_whole: false,
            minimized: false,
            used: 0,
            backdrop: false,
        });
        // A new window is in front and has the keyboard.
        self.activate(id);
        WINDOWS_OPENED.fetch_add(1, Ordering::Release);
        WINDOWS.store(self.count_windows(), Ordering::Release);
        self.rebuild_entries();
    }

    /// Makes a window the background of the screen. There is one at a
    /// time; the program manager sees to that.
    pub(super) fn add_backdrop(&mut self, window: Arc<Window>, program: Arc<Identity>) {
        if self.backdrop().is_some() {
            return;
        }
        let frame = self.work();
        // The screen may have been given another size since the window was made.
        window.resize(frame.w as usize, frame.h as usize);
        window.follow_look();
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
                place: None,
                restore: frame,
                is_whole: false,
                minimized: false,
                used: 0,
                backdrop: true,
            },
        );
        // It is not one of the windows that are counted, and has no button
        // on the taskbar.
        self.add_damage(frame);
    }

    pub(super) fn remove_window(&mut self, id: u32) {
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

    /// Gives a window the size its program asks for: no larger than the
    /// screen has room for, no smaller than the window may be. The window
    /// stays where it is if it fits there, and is moved up and to the left
    /// by as much as it takes if it stood inside the screen before. One
    /// that has a place, all of the screen or a part of it, stays in it, and
    /// has the size afterwards.
    pub(super) fn resize_window(&mut self, id: u32, size: (usize, usize)) {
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
        let has_place = managed.place.is_some() || managed.is_whole;
        let old = if has_place { managed.restore } else { managed.frame };
        let x = if old.right() <= work.right() { old.x.min(work.right() - width).max(work.x) } else { old.x };
        let y = if old.bottom() <= work.bottom() { old.y.min(work.bottom() - height).max(work.y) } else { old.y };
        let frame = Rect::new(x, y, width, height);
        if has_place {
            self.windows[index].restore = frame;
            return;
        }
        if frame != old && self.set_frame(index, frame) {
            self.tell_frame(index);
        }
    }

    /// Asks the program of a window to close it. The window comes to the
    /// front first, so that the user sees what the program may ask.
    pub(super) fn close_window(&mut self, id: u32) {
        self.activate(id);
        if let Some(index) = self.index_of(id) {
            self.windows[index].window.request_close();
        }
    }

    // --- The buttons of the taskbar and what they bring up ----------------------

    /// Works out the buttons of the taskbar again: one for each window, or,
    /// if the settings say so, one for all windows of a program. They stand
    /// in the order in which their first windows were opened. Tools have none.
    pub(super) fn rebuild_entries(&mut self) {
        let mut windows: Vec<(u32, Arc<Identity>)> = self
            .windows
            .iter()
            .filter(|managed| !managed.backdrop && !managed.is_tool())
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
        entries.truncate(self.most_task_buttons());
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
    pub(super) fn open_preview(&mut self, key: u32, pinned: bool) {
        self.close_menu(None);
        self.close_history();
        self.close_sound();
        self.show_preview(key, pinned);
    }

    pub(super) fn close_preview(&mut self) {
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
    pub(super) fn dismiss_preview(&mut self) {
        self.resting = None;
        self.close_preview();
    }

    /// Brings the preview up to date with the windows, if one is open. It
    /// goes when its program has fewer than two windows left.
    pub(super) fn sync_preview(&mut self) {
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
}
