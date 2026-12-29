//! The keyboard: the keys that belong to the desktop, and whom all others
//! go to: the open menu, the pictures of the windows, the list of the notices,
//! the panel of the sound, or the window that has the focus.

use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};

use super::Desktop;
use super::menus::DO_TASK_MANAGER;
use crate::acpi::devices;
use crate::gui::menu::Move;
use crate::gui::window::{Media, WindowEvent};
use crate::input::Control;
use crate::{apps, audio, settings, users};

impl Desktop {
    /// A key that is there for the whole computer, whatever window has the
    /// keyboard. There is no sleep to turn it on yet: whoever brings it answers
    /// its keys here.
    pub(super) fn on_control(&mut self, control: Control) {
        self.system_key.used();
        mirror!("key for the computer: {control:?}");
        match control {
            Control::VolumeUp => self.sound_by_key(|sound, has_headphones| sound.turn(has_headphones, 1)),
            Control::VolumeDown => self.sound_by_key(|sound, has_headphones| sound.turn(has_headphones, -1)),
            Control::Mute => self.sound_by_key(|sound, _| sound.muted = !sound.muted),
            Control::BrightnessUp => devices::brightness_key(true),
            Control::BrightnessDown => devices::brightness_key(false),
            Control::PlayPause => self.tell_player(Media::PlayPause),
            Control::Next => self.tell_player(Media::Next),
            Control::Previous => self.tell_player(Media::Previous),
            Control::Stop => self.tell_player(Media::Stop),
            _ => {}
        }
    }

    /// A key for music goes to the program that played something last. One
    /// without a window has nobody who could hear it, and the one before it is
    /// told; without any nothing happens.
    fn tell_player(&self, media: Media) {
        let played = audio::players().into_iter().filter_map(apps::window_of);
        if let Some(index) = played.filter_map(|id| self.index_of(id)).next() {
            mirror!("window {} is told: {media:?}", self.windows[index].id());
            self.windows[index].window.send(WindowEvent::Media(media));
        }
    }

    pub(super) fn on_key(&mut self, event: KeyEvent) {
        let before = core::mem::replace(&mut self.modifiers, event.modifiers);
        if self.guard.keeps(&event) {
            self.guard_key(event);
            return;
        }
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
        if event.key == Key::System {
            if self.system_key.changed(event.pressed) {
                self.toggle_launcher();
            }
            return;
        }
        if !event.pressed {
            return;
        }
        self.system_key.used();
        // Escape, with whatever else is held: what is carried is carried
        // no further, and nothing else comes of the key.
        if event.key == Key::Escape && self.carry.is_carrying() {
            self.call_off_carry("Escape");
            return;
        }
        // With the system key held every key belongs to the desktop: what
        // stands on it is not typed.
        if self.system_key.is_held() {
            self.system_combination(event);
            return;
        }
        let modifiers = event.modifiers;
        // The keys that belong to the desktop, whatever is on the screen.
        match event.key {
            Key::Tab if modifiers.alt => {
                self.close_panels();
                self.end_hold("another window was asked for");
                self.switch_window(!modifiers.shift);
                return;
            }
            Key::Function(4) if modifiers.alt => {
                self.close_panels();
                // The background is not a window that can be closed.
                if let Some(id) = self.focus
                    && Some(id) != self.backdrop()
                {
                    self.close_window(id);
                }
                return;
            }
            Key::Character('d') if modifiers.ctrl && modifiers.alt => {
                self.close_panels();
                self.end_hold("the desktop was asked for");
                self.show_desktop();
                return;
            }
            Key::Escape if modifiers.ctrl && modifiers.shift => {
                self.close_panels();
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
            self.menu_key(event);
            return;
        }
        if self.preview.as_ref().is_some_and(|preview| preview.pinned) {
            self.preview_key(event.key);
            return;
        }
        if self.history.is_some() {
            self.history_key(event);
            return;
        }
        if self.sound_panel.as_ref().is_some_and(|panel| !panel.is_brief()) {
            self.sound_key(&event);
            return;
        }
        if let Some(index) = self.focus.and_then(|id| self.index_of(id)) {
            let shift_only = event.modifiers.shift && !event.modifiers.ctrl && !event.modifiers.alt;
            if event.is_ctrl('v') || (event.pressed && event.key == Key::Insert && shift_only) {
                self.windows[index].window.may_paste();
            }
            self.windows[index].window.send(WindowEvent::Key(event));
        }
    }

    /// A key while the system key is held: the arrows put the window that
    /// has the keyboard into a place on the screen, D shows the desktop, N the
    /// list of the notices, L locks the screen, and the space bar changes the layout of the
    /// keyboard.
    fn system_combination(&mut self, event: KeyEvent) {
        // With Shift, Ctrl or Alt as well it is another combination.
        if event.modifiers != Modifiers::default() {
            return;
        }
        match event.key {
            Key::Left | Key::Right | Key::Up | Key::Down => {
                self.close_panels();
                self.end_hold("the window was sent to another place");
                self.place_by_key(event.key);
            }
            Key::Character('d') => {
                self.close_panels();
                self.end_hold("the desktop was asked for");
                self.show_desktop();
            }
            Key::Character('n') => self.toggle_history(true),
            // Without accounts there is nobody to be locked out.
            Key::Character('l') => {
                users::session::lock();
            }
            // The sign in the taskbar says which layout it is now.
            Key::Character(' ') if settings::change_layout() => self.read_signs(),
            _ => {}
        }
    }

    /// A key while a menu is open: the menu takes it, or the menu of one
    /// of its items if that is open. The arrow to the right and Enter open
    /// the menu of the item the mark is on, the arrow to the left and
    /// Escape put it away again. A letter goes to the next item that begins with it.
    fn menu_key(&mut self, event: KeyEvent) {
        let KeyEvent { key, modifiers, character, .. } = event;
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
            Key::Up => self.move_mark(Move::Previous),
            Key::Down => self.move_mark(Move::Next),
            Key::Home => self.move_mark(Move::First),
            Key::End => self.move_mark(Move::Last),
            Key::PageUp => self.move_mark(Move::PageUp),
            Key::PageDown => self.move_mark(Move::PageDown),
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
            Key::Character(_) if !modifiers.ctrl && !modifiers.alt => {
                if let Some(letter) = character.filter(|character| character.is_alphanumeric()) {
                    self.move_mark(Move::Letter(letter));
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
}
