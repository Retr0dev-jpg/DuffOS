//! The menus: those of the desktop itself (the list of programs, the menus
//! of a window's frame and of a button on the taskbar), and those that
//! programs show for their windows.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use duffos_kcore::places::Place;
use duffos_lang::{shown, tf, tr};
use duffos_registry::programs;

use super::geometry::Hit;
use super::{Desktop, notice};
use crate::apps::{self, Identity};
use crate::gui::canvas::Rect;
use crate::gui::icons::Icon;
use crate::gui::menu::{Menu, MenuItem};
use crate::gui::window::WindowEvent;
use crate::power::{self, Action};
use crate::users;

// What the menus of the desktop itself can do.
const DO_LOCK: u16 = 2;
const DO_SIGN_OUT: u16 = 3;
const DO_RESTART: u16 = 4;
const DO_SHUT_DOWN: u16 = 5;
pub(super) const DO_SHOW_DESKTOP: u16 = 6;
pub(super) const DO_TASK_MANAGER: u16 = 8;
const DO_RESTORE: u16 = 10;
const DO_MINIMIZE: u16 = 11;
const DO_MAXIMIZE: u16 = 12;
const DO_CLOSE: u16 = 13;
const DO_NEW_WINDOW: u16 = 14;
const DO_CLOSE_ALL: u16 = 15;
/// Start a program of the list of programs: this for the first one of the
/// list as it was when the menu opened, the next number for the next.
const DO_PROGRAM: u16 = 100;

/// Whom the open menu belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MenuOwner {
    /// A program: it is told what was chosen.
    Window(u32),
    /// The desktop: the list of programs.
    Programs,
    /// The desktop: what a right click on the background or the taskbar shows.
    System,
    /// The desktop, for one window: what a right click on its title bar or
    /// its button on the taskbar shows.
    Frame(u32),
    /// The desktop, for all windows of a program: what a right click on
    /// their button on the taskbar shows.
    Group(Arc<Identity>),
}

/// The keys of a shortcut, such as "Ctrl+Shift+N", with the names that are
/// printed on the keyboards of the language in use. A program names them in
/// English, whatever it speaks itself. A test of `xtask` (`words`) holds this against
/// all the shortcuts that the programs of the system have.
fn keys_in_words(keys: &str) -> String {
    let names: Vec<&str> = keys
        .split('+')
        .map(|key| match key {
            "Enter" => tr("Enter"),
            "Space" => tr("Space"),
            "Shift" => tr("Shift"),
            "Del" => tr("Del"),
            "Delete" => tr("Delete|key"),
            "Left" => tr("Left|key"),
            "Right" => tr("Right|key"),
            other => other,
        })
        .collect();
    names.join("+")
}

impl Desktop {
    pub(super) fn open_menu(&mut self, owner: MenuOwner, mut items: Vec<MenuItem>, x: i32, y: i32, above: bool) {
        self.close_panels();
        if items.is_empty() {
            return;
        }
        self.settle_keys(&mut items);
        let bounds = if above { self.work() } else { self.room_for_menus() };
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
            let keys: Vec<&str> = menu.items.iter().map(|item| item.shortcut.as_str()).filter(|keys| !keys.is_empty()).collect();
            if !keys.is_empty() {
                mirror!("menu names the keys: {}", keys.join(" | "));
            }
        }
        self.menu = Some((owner, menu));
        self.menu_untouched = true;
        self.refresh_hover();
    }

    /// Where menus have their place: anywhere, but not over the taskbar while the sign of the camera
    /// is in it.
    fn room_for_menus(&self) -> Rect {
        if self.camera_sign().is_some() { self.work() } else { self.screen() }
    }

    /// The keys that do the same as an item are named beside it only if the
    /// settings say so, and as they are called in the language in use: in the
    /// menus of the desktop and in those of every program, which are all shown
    /// here.
    fn settle_keys(&self, items: &mut [MenuItem]) {
        for item in items {
            if self.settings.shortcut_hints {
                item.shortcut = keys_in_words(&item.shortcut);
            } else {
                item.shortcut.clear();
            }
            self.settle_keys(&mut item.children);
        }
    }

    /// Puts away whatever has come up over the windows because the user asked
    /// for it: a menu, the pictures of the windows, the list of the notices, the
    /// panel of the sound.
    pub(super) fn close_panels(&mut self) {
        self.close_menu(None);
        self.close_preview();
        self.close_history();
        self.close_sound();
    }

    /// The programs of the Menu are not the same as before. If it is open and
    /// would show something else now, it goes: what stands in it is chosen by
    /// its place.
    pub(super) fn follow_programs(&mut self) {
        if !matches!(self.menu, Some((MenuOwner::Programs, _))) {
            return;
        }
        let mut items = self.launcher_items();
        self.settle_keys(&mut items);
        if self.menu.as_ref().is_some_and(|(_, menu)| menu.items != items) {
            self.close_menu(None);
        }
    }

    /// Opens the menu of item number `index` of the open menu beside it,
    /// in place of the menu of another item. `by_key` says that a key
    /// asked for it: the first of its items is marked then.
    pub(super) fn open_submenu(&mut self, index: usize, by_key: bool) {
        let bounds = self.room_for_menus();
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
    pub(super) fn close_submenu(&mut self) {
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
    pub(super) fn submenu_follows(&mut self) {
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
    pub(super) fn close_menu(&mut self, chosen: Option<usize>) {
        self.end_menu(chosen, false);
    }

    /// Takes the menu off the screen, with the menu of an item that is
    /// open beside it. `chosen` is the item the user picked, if any: an
    /// item of the menu of an item if `inner` says so.
    pub(super) fn end_menu(&mut self, chosen: Option<usize>, inner: bool) {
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
                    if id.is_some() {
                        self.windows[index].window.may_paste();
                    }
                    self.windows[index].window.send(WindowEvent::Menu(id));
                }
            }
            MenuOwner::Programs | MenuOwner::System => {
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
    pub(super) fn system_action(&mut self, action: u16) {
        match action {
            DO_TASK_MANAGER => {
                if let Err(error) = apps::launch_own(programs::TASK_MANAGER, None) {
                    notice(&tf!("The Task Manager cannot be opened: {error}.", error = shown(&error)));
                }
            }
            DO_LOCK => {
                users::session::lock();
            }
            DO_SIGN_OUT => users::session::request_sign_out(),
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
                    apps::launch_for_desktop(program.clone(), None);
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
                } else if self.windows[index].place.is_some() {
                    self.put(id, None);
                }
            }
            DO_MINIMIZE => self.minimize(id),
            DO_MAXIMIZE => {
                let full = self.windows[index].place == Some(Place::Full);
                self.activate(id);
                if !full {
                    self.put(id, Some(Place::Full));
                }
            }
            DO_CLOSE => self.close_window(id),
            _ => {}
        }
    }

    /// The list of programs: the programs one works with (those of the
    /// system, then those the registry names), the tools of the system,
    /// what a user does who goes away, and what turns the computer off. The
    /// programs are the ones the program manager lists at this moment, each
    /// called what its file calls it.
    fn launcher_items(&mut self) -> Vec<MenuItem> {
        let is_tool = |id: &str| programs::of_the_system(id).is_some_and(|own| own.tool);
        let (tools, others): (Vec<_>, Vec<_>) = apps::listed().into_iter().partition(|listed| is_tool(&listed.id));
        self.listed.clear();
        let mut items = Vec::new();
        for group in [others, tools] {
            for listed in group {
                let action = DO_PROGRAM + self.listed.len() as u16;
                let mut item = MenuItem::new(action, listed.program.shown_title()).icon(listed.program.icon());
                if listed.id == programs::TASK_MANAGER {
                    item = item.shortcut("Ctrl+Shift+Esc");
                }
                items.push(item);
                self.listed.push(listed.program);
            }
            items.push(MenuItem::separator());
        }
        if users::has_accounts() {
            items.push(MenuItem::new(DO_LOCK, tr("Lock")).shortcut("System+L").icon(Icon::Lock));
            items.push(MenuItem::new(DO_SIGN_OUT, tr("Sign out")).icon(Icon::User));
        }
        items.push(MenuItem::new(DO_RESTART, tr("Restart")).icon(Icon::Restart));
        items.push(MenuItem::new(DO_SHUT_DOWN, tr("Shut down")).icon(Icon::Power));
        items
    }

    pub(super) fn toggle_launcher(&mut self) {
        if matches!(self.menu, Some((MenuOwner::System | MenuOwner::Programs, _))) {
            self.close_menu(None);
            return;
        }
        let launcher = self.launcher();
        let items = self.launcher_items();
        self.open_menu(MenuOwner::Programs, items, launcher.x, self.taskbar().y - 6, true);
    }

    pub(super) fn frame_menu(&mut self, id: u32, x: i32, y: i32, above: bool) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let (minimized, place) = (self.windows[index].minimized, self.windows[index].place);
        let items = vec![
            MenuItem::new(DO_RESTORE, tr("Restore")).enabled(minimized || place.is_some()),
            MenuItem::new(DO_MINIMIZE, tr("Minimize")).enabled(!minimized),
            MenuItem::new(DO_MAXIMIZE, tr("Maximize")).enabled(minimized || place != Some(Place::Full)),
            MenuItem::separator(),
            MenuItem::new(DO_CLOSE, tr("Close")).shortcut("Alt+F4").icon(Icon::Close),
        ];
        self.open_menu(MenuOwner::Frame(id), items, x, y, above);
    }

    /// The menu of a button that stands for several windows.
    pub(super) fn group_menu(&mut self, program: Arc<Identity>, x: i32) {
        let mut items = Vec::new();
        // Not for a program that has one window at most, or none when it is
        // started like this.
        if !program.single() && program.asks_for_window() {
            items.push(MenuItem::new(DO_NEW_WINDOW, tr("New window")).icon(program.icon()));
            items.push(MenuItem::separator());
        }
        items.push(MenuItem::new(DO_CLOSE_ALL, tr("Close all windows")).icon(Icon::Close));
        self.open_menu(MenuOwner::Group(program), items, x, self.taskbar().y - 6, true);
    }

    /// Carries out an item of the menu of a button for several windows.
    fn group_action(&mut self, program: Arc<Identity>, action: u16) {
        match action {
            DO_NEW_WINDOW => apps::launch_for_desktop(program, None),
            DO_CLOSE_ALL => {
                // In the order in which they were opened. A program that
                // has something to ask first does so in its window. The main
                // windows come last: with one of them all others of its program
                // go, asked or not.
                let mut all: Vec<(bool, u32)> = self
                    .windows
                    .iter()
                    .filter(|managed| managed.program == program)
                    .map(|managed| (managed.window.is_main(), managed.id()))
                    .collect();
                all.sort_unstable();
                for (_, id) in all {
                    self.close_window(id);
                }
            }
            _ => {}
        }
    }
}
