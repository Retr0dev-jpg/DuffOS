//! Where everything on the desktop is, what a point of the screen belongs
//! to, and which parts of the screen have to be painted again.

use duffos_gfx::damage;
pub(super) use duffos_gfx::frame::{BUTTONS as FRAME_BUTTONS, FrameButton};
use duffos_kcore::places::Edges;
use duffos_lang::tr;

use super::menus::MenuOwner;
use super::windows::Managed;
use super::{Desktop, TASK_BUTTON_HEIGHT, TASKBAR_HEIGHT};
use super::{history, sound};
use crate::gui::canvas::Rect;
use crate::gui::font;
use crate::gui::icons;
use crate::gui::preview::Spot;

/// Width of a window's button on the taskbar, if there is room.
const TASK_BUTTON_WIDTH: i32 = 190;
/// The narrowest it gets when many share the room: there is still room for the picture.
const MIN_TASK_BUTTON_WIDTH: i32 = 28;
/// Space between two of them.
const TASK_BUTTON_GAP: i32 = 6;
/// Width of the button that opens the list of programs.
const LAUNCHER_WIDTH: i32 = 96;
/// Where its word begins, behind the picture.
pub(super) const LAUNCHER_TEXT: i32 = 8 + icons::LARGE as i32 + 8;
/// How far outside of a window's frame the pointer still takes its edge.
const GRIP_OUTSIDE: i32 = 5;
/// How far inside.
const GRIP_INSIDE: i32 = 3;
/// How close to a corner the pointer takes both edges.
const GRIP_CORNER: i32 = 16;

/// What a point of the screen belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// The desktop itself, where no program has it. (Where one has, the
    /// background is the client area of that program's window.)
    Background,
    Launcher,
    /// A button on the taskbar: that of a window, or that of all windows
    /// of a program, which goes by the first of them.
    TaskButton(u32),
    /// The taskbar where it is empty.
    Taskbar,
    Clock,
    /// A sign in the taskbar: its place, counted from the clock.
    Sign(usize),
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
    /// A notice on the screen, by its number, and whether it is the cross that
    /// puts it away.
    Notice(u32, bool),
    /// The list of the notices: something in it, or the space around that.
    History(Option<history::Spot>),
    /// The panel of the sound: something in it, or the space around that.
    Sound(Option<sound::Spot>),
}

impl Desktop {
    // --- Geometry -----------------------------------------------------------

    pub(super) fn screen(&self) -> Rect {
        Rect::new(0, 0, self.fb.width as i32, self.fb.height as i32)
    }

    /// The part of the screen that windows can use.
    pub(super) fn work(&self) -> Rect {
        let screen = self.screen();
        Rect::new(0, 0, screen.w, (screen.h - TASKBAR_HEIGHT).max(0))
    }

    pub(super) fn taskbar(&self) -> Rect {
        let screen = self.screen();
        Rect::new(0, screen.h - TASKBAR_HEIGHT, screen.w, TASKBAR_HEIGHT)
    }

    /// Whether the taskbar is there: not while the window in front has the whole screen, unless
    /// something is open that belongs to the taskbar.
    pub(super) fn has_taskbar(&self) -> bool {
        let front = self.windows.iter().rev().find(|managed| !managed.minimized && !managed.backdrop).map(Managed::main);
        let fills = |managed: &Managed| managed.is_whole && Some(managed.main()) == front;
        !self.windows.iter().any(fills)
            || matches!(&self.menu, Some((owner, _)) if !matches!(owner, MenuOwner::Window(_)))
            || self.preview.is_some()
            || self.history.is_some()
            || self.sound_panel.as_ref().is_some_and(|panel| !panel.is_brief())
    }

    /// Has the place of the taskbar painted when it has gone or is back.
    pub(super) fn follow_taskbar(&mut self) {
        let has_taskbar = self.has_taskbar();
        if core::mem::replace(&mut self.had_taskbar, has_taskbar) != has_taskbar {
            mirror!("taskbar {}", if has_taskbar { "is back" } else { "gives way to the window in front" });
            self.damage_taskbar();
            // The sign of the camera is in the one place or in the other.
            self.add_damage(self.camera_mark_rect().inset(-1));
            self.refresh_hover();
        }
    }

    pub(super) fn launcher(&self) -> Rect {
        let bar = self.taskbar();
        let width = (LAUNCHER_TEXT + font::text_width(tr("Menu")) + 8).max(LAUNCHER_WIDTH);
        Rect::new(8, bar.y + (TASKBAR_HEIGHT - TASK_BUTTON_HEIGHT) / 2 + 1, width, TASK_BUTTON_HEIGHT)
    }

    /// The button on the taskbar that is number `position` from the left.
    pub(super) fn task_button(&self, position: usize) -> Rect {
        let launcher = self.launcher();
        let count = self.entries.len().max(1) as i32;
        let width = ((self.task_room() + TASK_BUTTON_GAP) / count - TASK_BUTTON_GAP).clamp(MIN_TASK_BUTTON_WIDTH, TASK_BUTTON_WIDTH);
        let x = launcher.right() + 12 + position as i32 * (width + TASK_BUTTON_GAP);
        Rect::new(x, launcher.y, width, TASK_BUTTON_HEIGHT)
    }

    /// The room for the buttons of the windows, between the Menu and the signs.
    fn task_room(&self) -> i32 {
        (self.tray_rect().x - 8 - self.launcher().right() - 12).max(0)
    }

    /// How many buttons there is room for. The windows beyond that have none.
    pub(super) fn most_task_buttons(&self) -> usize {
        ((self.task_room() + TASK_BUTTON_GAP) / (MIN_TASK_BUTTON_WIDTH + TASK_BUTTON_GAP)) as usize
    }

    /// The place on the taskbar of the button that goes by `key`.
    pub(super) fn entry_position(&self, key: u32) -> Option<usize> {
        self.entries.iter().position(|entry| entry.key() == key)
    }

    pub(super) fn index_of(&self, id: u32) -> Option<usize> {
        self.windows.iter().position(|managed| managed.id() == id)
    }

    /// The number of the window that is the background, if a program has
    /// the background.
    pub(super) fn backdrop(&self) -> Option<u32> {
        self.windows.first().filter(|managed| managed.backdrop).map(Managed::id)
    }

    /// How many windows there are, the background not counted.
    pub(super) fn count_windows(&self) -> usize {
        self.windows.iter().filter(|managed| !managed.backdrop).count()
    }

    /// Finds out what a point of the screen belongs to.
    pub(super) fn hit(&self, x: i32, y: i32) -> Hit {
        // Nothing of the desktop can be reached behind the panel of the system.
        if self.guard.is_open() {
            return Hit::Background;
        }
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
        if let Some(history) = &self.history
            && history.rect.contains(x, y)
        {
            return Hit::History(history.spot_at(x, y));
        }
        if let Some(panel) = &self.sound_panel
            && panel.rect.contains(x, y)
        {
            return Hit::Sound(panel.spot_at(x, y));
        }
        if let Some((number, on_cross)) = self.notice_at(x, y) {
            return Hit::Notice(number, on_cross);
        }
        if self.has_taskbar() && self.taskbar().contains(x, y) {
            if self.launcher().contains(x, y) {
                return Hit::Launcher;
            }
            if let Some(sign) = self.sign_at(x, y) {
                return Hit::Sign(sign);
            }
            if self.clock_rect().contains(x, y) {
                return Hit::Clock;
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
            if !frame.inset(-GRIP_OUTSIDE).contains(x, y) {
                continue;
            }
            let handles = managed.handles(self.work());
            let mut edges = Edges {
                left: x < frame.x + GRIP_INSIDE,
                right: x >= frame.right() - GRIP_INSIDE,
                top: y < frame.y + GRIP_INSIDE,
                bottom: y >= frame.bottom() - GRIP_INSIDE,
            }
            .among(handles);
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
                return Hit::Edge(id, edges.among(handles));
            }
            // Beside the window, at an edge that is no handle.
            if !frame.contains(x, y) {
                continue;
            }
            for button in FRAME_BUTTONS {
                if managed.button(button).contains(x, y) {
                    return Hit::TitleButton(id, button);
                }
            }
            let (x, y) = managed.beside_line((x, y));
            if managed.client().contains(x, y) {
                return Hit::Client(id);
            }
            return Hit::Title(id);
        }
        Hit::Background
    }

    /// The part of the screen that shows what the pointer being over `hit`
    /// looks like.
    pub(super) fn hit_rect(&self, hit: Hit) -> Rect {
        match hit {
            Hit::Launcher => self.launcher(),
            Hit::Sign(sign) => self.sign_rect(sign),
            Hit::Clock => self.clock_rect(),
            Hit::Notice(number, _) => self.notice_rect(number),
            Hit::History(_) => self.history.as_ref().map(|history| history.rect).unwrap_or_default(),
            Hit::Sound(_) => self.sound_panel.as_ref().map(|panel| panel.rect).unwrap_or_default(),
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
    pub(super) fn add_damage(&mut self, rect: Rect) {
        self.back.add_damage(rect);
    }

    /// The same for a part of a window, as far as no window in front hides it.
    pub(super) fn damage_seen(&mut self, index: usize, part: Rect) {
        let in_front = self.windows[index + 1..].iter().filter(|front| !front.minimized);
        damage::seen(part, in_front.map(Managed::covers), &mut |rect| self.back.add_damage(rect));
    }

    pub(super) fn damage_taskbar(&mut self) {
        self.add_damage(self.taskbar());
    }

    pub(super) fn damage_window(&mut self, index: usize) {
        self.add_damage(self.windows[index].outer());
    }

    /// Takes note that a window has got the keyboard or lost it. That shows in its title bar and in
    /// its shadow; the picture of its program stays.
    pub(super) fn damage_frame(&mut self, index: usize) {
        let managed = &self.windows[index];
        let stays = managed.covers().intersect(&managed.client());
        managed.outer().around(&stays).into_iter().for_each(|part| self.add_damage(part));
    }
}
