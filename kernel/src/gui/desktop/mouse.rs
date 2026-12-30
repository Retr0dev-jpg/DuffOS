//! The mouse: what the pointer is over, what its buttons and its wheel do,
//! and what is carried with it from one window to another.

use alloc::format;
use alloc::string::String;
use alloc::vec;

use duffos_guard::panel::Press;
use duffos_kcore::drag::{Effect, Over, Rested, Step, Steps};
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};
use duffos_kcore::mouse::{Buttons, MousePacket, Path, PointerPacket, Turns, pixel_at};
use duffos_kcore::places::{self, Edges};
use duffos_lang::tr;

use super::geometry::{FrameButton, Hit};
use super::menus::{DO_SHOW_DESKTOP, DO_TASK_MANAGER, MenuOwner};
use super::paint::Pointer;
use super::{Desktop, PREVIEW_DELAY_TICKS, TITLE_HEIGHT};
use crate::gui::canvas::Rect;
use crate::gui::carry;
use crate::gui::font::{self, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::preview::Spot;
use crate::gui::theme;
use crate::gui::window::{BACKDROP_ID, Cursor, MouseButton, WindowEvent};
use crate::time;

/// How much of a window must stay on the screen when it is moved.
pub(super) const KEEP_VISIBLE: i32 = 80;
/// Two presses count as a double click if they are at most this many ticks
/// and this many pixels apart.
pub(super) const DOUBLE_CLICK_TICKS: u64 = 50;
const DOUBLE_CLICK_DISTANCE: i32 = 4;
/// A title is dragged, and not only clicked on, once the pointer is more than
/// this many pixels away from where it was pressed.
const MOVE_DISTANCE: i32 = 4;

/// Height of the panel that shows beside the pointer what is carried.
const CARRIED_HEIGHT: i32 = 28;
/// The widest its label is shown.
const CARRIED_LABEL_WIDTH: i32 = 220;
/// Where the panel stands from the pointer: to the right and below.
const CARRIED_OFFSET: (i32, i32) = (14, 20);

/// What the pointer is doing while a button is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Drag {
    None,
    /// Moving a window by its title.
    Move {
        id: u32,
        /// Where in its frame the pointer holds it.
        grab: (i32, i32),
        /// Where the pointer was when it began.
        from: (i32, i32),
        /// Where the corner of the window was then, or is to go back to if
        /// the window had a place.
        back: (i32, i32),
        /// The pointer has gone far enough for this to be no click: a window
        /// that has a place leaves it, and at the edges of the screen places
        /// are given.
        moved: bool,
    },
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
    /// The handle of the bar that moves the list of the notices is held.
    Scrollbar,
    /// The knob in the panel of the sound is held.
    Volume,
}

/// The press of a mouse button that further presses are counted from.
pub(super) struct Click {
    hit: Hit,
    x: i32,
    y: i32,
    tick: u64,
    count: u8,
}

/// What is shown beside the pointer of what is carried.
pub(super) struct Shown {
    icon: Icon,
    label: String,
    /// Where the panel was last put.
    pub(super) rect: Rect,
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

impl Desktop {
    // --- Mouse ----------------------------------------------------------------

    /// Finds out again what the pointer is over, and shows it.
    pub(super) fn refresh_hover(&mut self) {
        let (x, y) = self.pointer;
        let hit = match self.drag {
            // While something is being dragged, nothing else lights up.
            Drag::None => match self.hit(x, y) {
                Hit::Menu(_) | Hit::Submenu(_) if self.menu_untouched => Hit::Background,
                hit => hit,
            },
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
            // Of two menus beside each other the one loses its mark when the pointer comes to
            // the other, and it need not have come from there.
            let mut other_menu = Rect::default();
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
                        if sub.hovered.take().is_some() {
                            other_menu = sub.rect;
                        }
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
                        if menu.hovered.replace(*parent) != Some(*parent) {
                            other_menu = menu.rect;
                        }
                    }
                    self.menu_rest = None;
                }
                _ => self.menu_rest = None,
            }
            self.add_damage(other_menu);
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
            // The pointer has come to a sign, or has left one: that one
            // says no more.
            self.sign_rest = matches!(hit, Hit::Sign(_)).then(time::ticks);
            self.drop_hint();
        }

        let shape = match (self.drag, hit) {
            _ if self.guard.is_open() => self.guard.pointer(self.pointer).unwrap_or(Pointer::Arrow),
            (Drag::Resize { edges, .. }, _) | (Drag::None, Hit::Edge(_, edges)) => Pointer::for_edges(edges),
            (Drag::Client(id), _) | (Drag::None, Hit::Client(id)) => {
                match self.index_of(id).map(|index| self.windows[index].window.cursor()) {
                    Some(Cursor::Text) => Pointer::Text,
                    Some(Cursor::Hidden) => Pointer::Hidden,
                    _ => Pointer::Arrow,
                }
            }
            _ => Pointer::Arrow,
        };
        self.pointer_shape = shape;
    }

    /// The position of the pointer in the client area of a window.
    fn in_client(&self, index: usize) -> (i32, i32) {
        let managed = &self.windows[index];
        let (client, (x, y)) = (managed.client(), managed.beside_line(self.pointer));
        (x - client.x, y - client.y)
    }

    /// Moves the pointer along this path, as far as the screen goes.
    fn move_pointer(&mut self, path: Path) {
        let screen = self.screen();
        let (x, y) = path.from(self.pointer, (screen.w, screen.h));
        self.move_pointer_to(x, y);
    }

    /// Moves the pointer to a place on the screen, with everything that follows
    /// from that.
    fn move_pointer_to(&mut self, x: i32, y: i32) {
        if (x, y) == self.pointer {
            return;
        }
        self.pointer = (x, y);
        self.menu_untouched = false;
        if self.guard.is_open() {
            self.guard_mouse(Press::Move);
            self.refresh_hover();
            return;
        }

        match self.drag {
            Drag::Move { id, grab, from, back, moved } => {
                let moved = moved || (x - from.0).abs().max((y - from.1).abs()) > MOVE_DISTANCE;
                if let Some(index) = self.index_of(id)
                    && (moved || self.windows[index].place.is_none())
                {
                    let Some(grab) = self.come_loose(index, grab) else {
                        self.drag = Drag::None;
                        return;
                    };
                    self.drag = Drag::Move { id, grab, from, back, moved };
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
                    let min = self.windows[index].min_frame();
                    let frame = places::pulled(frame, edges, (x - from.0, y - from.1), min, self.work());
                    // With another size it is no longer what its place is.
                    if frame != self.windows[index].frame {
                        self.give_place(index, None, frame);
                    }
                }
            }
            Drag::Client(id) => {
                if let Some(index) = self.index_of(id) {
                    let (x, y) = self.in_client(index);
                    self.windows[index].window.send(WindowEvent::MouseMove { x, y });
                }
            }
            Drag::Carry => self.carry_moved(),
            Drag::Scrollbar => self.drag_history(),
            Drag::Volume => self.drag_volume(),
            Drag::None | Drag::Button(..) => {}
        }
        self.refresh_hover();
        // The user has gone to a notice, or away from it.
        self.notices_held = matches!(self.hover, Hit::Notice(..));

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

    /// Counts the presses that follow each other quickly on the same thing. What counts is when
    /// they came: if the desktop has drawn a large window between the two, they were still quick.
    pub(super) fn count_click(&mut self, hit: Hit) -> u8 {
        let (x, y) = self.pointer;
        let came = self.came;
        let count = match &self.last_click {
            Some(last)
                if last.hit == hit
                    && came.saturating_sub(last.tick) <= DOUBLE_CLICK_TICKS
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
            tick: came,
            count,
        });
        count
    }

    fn on_press(&mut self, button: MouseButton) {
        self.system_key.used();
        let (x, y) = self.pointer;
        let mut hit = self.hit(x, y);
        match hit {
            Hit::Sign(sign) => mirror!("press {button:?} at {x} {y}: {}", self.signs[sign].name()),
            // The background is the background, whether a program has it or not.
            Hit::Client(BACKDROP_ID) => mirror!("press {button:?} at {x} {y}: {:?}", Hit::Background),
            _ => mirror!("press {button:?} at {x} {y}: {hit:?}"),
        }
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
                Hit::Menu(None) | Hit::Submenu(None) => {
                    if button == MouseButton::Left {
                        self.press_menu_arrow();
                    }
                    return;
                }
                _ => {
                    let was_launcher = matches!(self.menu, Some((MenuOwner::System | MenuOwner::Programs, _)));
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
        // The list of the notices is open: a press in it is for the list, one on
        // the clock closes it, and one anywhere else closes it and then counts
        // as usual.
        if self.history.is_some() {
            match hit {
                Hit::History(spot) => {
                    self.press_history(spot, button);
                    return;
                }
                Hit::Clock if button == MouseButton::Left => {
                    self.close_history();
                    return;
                }
                _ => {
                    self.close_history();
                    hit = self.hit(x, y);
                }
            }
        }
        // It is the same with the panel of the sound and its sign. The one that a key has
        // brought up is in nobody's way: it goes by itself.
        if let Some(panel) = &self.sound_panel {
            let (is_brief, is_its_sign) = (panel.is_brief(), hit == Hit::Sign(panel.sign));
            match hit {
                Hit::Sound(spot) => {
                    self.press_sound(spot, button);
                    return;
                }
                _ if is_brief => {}
                Hit::Sign(_) if is_its_sign && button == MouseButton::Left => {
                    self.close_sound();
                    return;
                }
                _ => {
                    self.close_sound();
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
            (Hit::Notice(number, false), MouseButton::Left) => self.answer_notice(number),
            (Hit::Notice(number, _), _) => self.put_away_notice(number),
            (Hit::Clock, MouseButton::Left) => self.toggle_history(false),
            (Hit::Launcher, MouseButton::Left | MouseButton::Right) => self.toggle_launcher(),
            (Hit::Sign(sign), MouseButton::Left) => self.click_sign(sign),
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
                        if self.focused_main() == Some(key) {
                            self.minimize(key);
                        } else {
                            self.activate(key);
                        }
                    }
                    (false, _) => self.frame_menu(key, x, self.taskbar().y - 6, true),
                }
            }
            (Hit::Taskbar | Hit::Clock | Hit::Sign(_), MouseButton::Right) => {
                let items = vec![
                    MenuItem::new(DO_TASK_MANAGER, tr("Task Manager")).icon(Icon::Activity),
                    MenuItem::separator(),
                    MenuItem::new(DO_SHOW_DESKTOP, tr("Show the desktop")),
                ];
                self.open_menu(MenuOwner::System, items, x, self.taskbar().y - 6, true);
            }
            (Hit::Background, MouseButton::Right) => {
                // No program has the background, so there is no menu of the
                // icons: the little that the desktop offers by itself.
                let items = vec![
                    MenuItem::new(DO_TASK_MANAGER, tr("Task Manager")).icon(Icon::Activity),
                    MenuItem::separator(),
                    MenuItem::new(DO_SHOW_DESKTOP, tr("Show the desktop")),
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
                } else if let Some(index) = self.index_of(id) {
                    let managed = &self.windows[index];
                    let frame = managed.frame;
                    let loose = if managed.place.is_some() { managed.restore } else { frame };
                    self.drag = Drag::Move {
                        id,
                        grab: (x - frame.x, y - frame.y),
                        from: (x, y),
                        back: (loose.x, loose.y),
                        moved: false,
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
            Drag::Scrollbar if button == MouseButton::Left => {
                self.drag = Drag::None;
                self.release_history();
            }
            Drag::Volume if button == MouseButton::Left => {
                self.drag = Drag::None;
                self.release_volume();
            }
            Drag::Move { id, back, .. } if button == MouseButton::Left => self.let_go_of_window(id, back),
            Drag::Resize { id, .. } if button == MouseButton::Left => {
                self.drag = Drag::None;
                if let Some(index) = self.index_of(id) {
                    self.tell_frame(index);
                }
            }
            _ => {}
        }
    }

    /// A mouse was moved, or something on it was pressed or turned.
    pub(super) fn on_mouse(&mut self, packet: MousePacket, turns: Turns) {
        let path = self.travel.follow(&packet, turns, self.settings.mouse_speed);
        self.move_pointer(path);
        // Not while a button is held: the click that chooses the other hand in
        // Settings would end as one of the other button.
        if self.buttons == Buttons::NONE {
            self.in_left_hand = self.settings.left_handed;
        }
        let buttons = if self.in_left_hand { packet.buttons.for_left_hand() } else { packet.buttons };
        self.apply_buttons(buttons, packet.wheel);
    }

    /// The same on a touchpad. What the user has chosen about the mouse does not hold for it: it has a
    /// speed of its own, and it lies in the middle, where a finger is a finger of either hand.
    pub(super) fn on_touchpad(&mut self, packet: MousePacket, turns: Turns) {
        self.move_pointer(Path::in_pixels(&packet, turns));
        self.apply_buttons(packet.buttons, packet.wheel);
    }

    /// A pen or a finger is somewhere, or something on a tablet was pressed. The
    /// choices about the mouse do not hold here: a finger is the left button for
    /// everybody, and an emulator that plays a tablet has the hand of its user
    /// in it already.
    pub(super) fn on_pointer(&mut self, packet: PointerPacket) {
        let screen = self.screen();
        self.move_pointer_to(pixel_at(packet.x, screen.w), pixel_at(packet.y, screen.h));
        self.apply_buttons(packet.buttons, packet.wheel);
    }

    /// Does what the buttons and the wheel are for, where the pointer is.
    fn apply_buttons(&mut self, buttons: Buttons, wheel: i8) {
        let before = core::mem::replace(&mut self.buttons, buttons);
        if self.guard.is_open() {
            if before.left != buttons.left {
                self.guard_button(buttons.left);
            }
            return;
        }
        if self.guard.keeps_buttons(self.pointer, before, buttons) {
            self.refresh_hover();
            return;
        }
        let changes = [
            (MouseButton::Left, before.left, buttons.left),
            (MouseButton::Right, before.right, buttons.right),
            (MouseButton::Middle, before.middle, buttons.middle),
        ];
        for (button, was, is) in changes {
            match (was, is) {
                (false, true) => self.on_press(button),
                (true, false) => self.on_release(button, buttons),
                _ => {}
            }
        }
        if buttons.back && !before.back {
            self.on_side_button(Key::Left);
        }
        if buttons.forward && !before.forward {
            self.on_side_button(Key::Right);
        }
        self.tell_holder();
        if wheel != 0 && self.menu.is_some() {
            self.wheel_menu(wheel.into());
        } else if wheel != 0 {
            let (x, y) = self.pointer;
            let hit = self.hit(x, y);
            match hit {
                Hit::History(_) => self.wheel_history(wheel as i32),
                Hit::Sound(_) => self.wheel_sound(wheel as i32),
                Hit::Sign(sign) => self.turn_sign(sign, wheel as i32),
                _ => {}
            }
            if let Hit::Client(id) = hit
                && let Some(index) = self.index_of(id)
            {
                let (x, y) = self.in_client(index);
                self.windows[index].window.send(WindowEvent::Wheel {
                    x,
                    y,
                    delta: wheel as i32,
                });
            }
        }
        self.refresh_hover();
    }

    /// One of the buttons at the side of the mouse was pressed, "back" or
    /// "forward". On the keyboard that is Alt with the arrow to the left or to
    /// the right, and those are the keys that the window under the pointer gets.
    fn on_side_button(&mut self, arrow: Key) {
        self.system_key.used();
        let (x, y) = self.pointer;
        mirror!("press {} at {x} {y}", if arrow == Key::Left { "Back" } else { "Forward" });
        if self.drag != Drag::None {
            return;
        }
        self.close_panels();
        if let Hit::Client(id) = self.hit(x, y)
            && Some(id) != self.backdrop()
        {
            self.activate(id);
            let modifiers = Modifiers { alt: true, ..Modifiers::default() };
            self.send_to(id, WindowEvent::Key(KeyEvent { key: arrow, pressed: true, modifiers, character: None }));
        }
    }

    // --- Carrying from one window to another ------------------------------------

    /// Says which window a drag can begin in: the one that holds the mouse
    /// by its left button.
    pub(super) fn tell_holder(&self) {
        carry::set_holder(match self.drag {
            Drag::Client(id) if self.buttons.left => Some(id),
            _ => None,
        });
    }

    /// Takes the mouse from whatever holds it, without the button being let
    /// go: another window was asked for by a key. Something that is carried
    /// is carried no further; `why` is for the tests.
    pub(super) fn end_hold(&mut self, why: &str) {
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
    pub(super) fn begin_carry(&mut self, id: u32) {
        let Some((icon, label)) = carry::take_up(id) else {
            return;
        };
        // The button may have been let go while the program was still
        // handing it over: then it is let go at once, where the pointer is.
        // If something else has the mouse by now, nothing is carried.
        let held = match self.drag {
            Drag::Client(holder) if holder == id && self.buttons.left => true,
            Drag::None if !self.guard.is_open() => false,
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
    pub(super) fn send_to(&self, id: u32, event: WindowEvent) {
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
    pub(super) fn carry_moved(&mut self) {
        if !self.carry.is_carrying() {
            return;
        }
        let steps = self.carry.pointer(self.carried_over(), time::ticks());
        self.take_steps(steps);
    }

    /// Does what the rules of a drag say follows from something.
    pub(super) fn take_steps(&mut self, steps: Steps) {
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
                    carry::let_go();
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
    pub(super) fn hear_answer(&mut self) {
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
    pub(super) fn call_off_carry(&mut self, why: &str) {
        if !self.carry.is_carrying() {
            return;
        }
        mirror!("the carrying was called off: {why}");
        let steps = self.carry.call_off();
        self.end_carry(steps);
    }

    /// Nothing is carried any more: the panel goes, and the windows are
    /// told what the rules say they are to be told.
    pub(super) fn end_carry(&mut self, steps: Steps) {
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
    pub(super) fn carry_rested(&mut self) {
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

    /// The panel beside the pointer: the picture and the name of what is
    /// carried, and the sign for what letting go here would do: nothing
    /// more for a move, a plus for a copy, a crossed circle where nothing
    /// takes it.
    pub(super) fn paint_carried(&self, painter: &mut Painter<'_, '_>, shown: &Shown) {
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
            Effect::Copy => painter.icon(Icon::Plus, icons::SMALL, sign_x, icon_y, theme::ACCENT_MARK),
            Effect::Nothing => painter.icon(self.no_entry, icons::SMALL, sign_x, icon_y, theme::DANGER),
            Effect::Move | Effect::Use => {}
        }
    }
}
