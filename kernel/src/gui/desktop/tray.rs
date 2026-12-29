//! The right end of the taskbar: the clock, and at its left the signs, small
//! pictures of how something stands, with what they say while the pointer
//! rests on them.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_guard::panel::Panel;
use duffos_kcore::keyboard::layout::Choice;
use duffos_lang::{Moment, locale, shown, t, tf, tr, tr_name};
use duffos_net::State as NetState;
use duffos_registry::programs;
use duffos_registry::system::layout_title;

use super::geometry::Hit;
use super::sound::SoundSign;
use super::{Command, Desktop, TASK_BUTTON_HEIGHT, TASKBAR_HEIGHT, notice, notices, post, signs_changed};
use crate::acpi::devices;
use crate::apps;
use crate::boot;
use crate::drivers::framebuffer::Color;
use crate::drivers::usb::programs::with_a_camera;
use crate::gui::canvas::Rect;
use crate::gui::font::{self, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::menu::Menu;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::settings;

/// Width of a sign in the taskbar: its picture and the room around it.
const SIGN_WIDTH: i32 = 34;
/// Where the text begins that stands beside the picture of a sign, and the room
/// that is left behind it.
const BESIDE: (i32, i32) = (31, 7);
/// Height of the panel in which a sign says how things stand.
const HINT_HEIGHT: i32 = 30;
/// What stands beside the clock in safe mode.
const SAFE_MODE: &str = t!("Safe mode");
/// What Settings is started with to show its page on the network, the one on
/// the firewall, and the one on the battery.
const NETWORK_PAGE: &str = "network";
pub const FIREWALL_PAGE: &str = "firewall";
const POWER_PAGE: &str = "power";

/// What a sign looks like.
pub(super) enum Face {
    /// A picture, and the colour of its lines.
    Picture(Icon, Color),
    /// Two or three letters.
    Letters(&'static str),
    /// A battery: its picture and the colour of its lines, how full it is and
    /// the colour of that, and the text at its right.
    Battery {
        picture: Icon,
        lines: Color,
        percent: u8,
        filling: Color,
        beside: String,
    },
}

impl Face {
    /// The room that it takes in the taskbar.
    fn width(&self) -> i32 {
        match self {
            Face::Battery { beside, .. } if !beside.is_empty() => BESIDE.0 + font::text_width(beside) + BESIDE.1,
            _ => SIGN_WIDTH,
        }
    }
}

/// A sign in the taskbar, at the left of the clock: a picture of how
/// something stands, a line that says the same in words while the pointer
/// rests on the sign, and what a click on it does.
pub(super) trait TraySign: Send {
    /// What the sign stands for, in one word. The lines that the tests read
    /// call it that.
    fn name(&self) -> &'static str;

    /// Reads again how things stand, and returns whether the sign has
    /// something else to show or to say than before.
    fn read(&mut self) -> bool;

    /// What the sign looks like.
    fn face(&self) -> Face;

    /// The line the sign says.
    fn hint(&self) -> String;

    /// What a click on the sign does.
    fn click(&self);

    /// Whether a click has it say its line, also if the pointer has not rested on it.
    fn speaks_on_click(&self) -> bool {
        false
    }

    /// The wheel was turned over the sign, by so many notches towards the user. Returns
    /// whether that is good for anything here.
    fn wheel(&self, _notches: i32) -> bool {
        false
    }

    /// Whether the sign is in the taskbar at all. One that has nothing to say
    /// takes no room there.
    fn is_there(&self) -> bool {
        true
    }
}

/// The signs, from the clock to the left. The order in which they are to
/// stand there, whichever of them exist: the network, the sound, the
/// battery, the bell of the notices, the layout of the keyboard, the camera.
pub(super) fn signs() -> Vec<Box<dyn TraySign>> {
    vec![
        Box::new(NetworkSign::now()),
        Box::new(SoundSign::now()),
        Box::new(BatterySign::now()),
        Box::new(BellSign { missed: notices::missed() }),
        Box::new(LayoutSign { layouts: settings::layouts() }),
        Box::new(CameraSign { programs: with_a_camera() }),
    ]
}

/// The sign of the network: how the network stands, and the line that says
/// so.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NetworkSign {
    state: NetState,
    /// The firewall lets nothing through.
    is_blocked: bool,
    words: String,
}

impl NetworkSign {
    /// The sign for the network as it stands now.
    fn now() -> Self {
        let status = crate::net::info().status();
        Self {
            state: status.state,
            is_blocked: status.blocked,
            words: status.hint(),
        }
    }
}

impl TraySign for NetworkSign {
    fn name(&self) -> &'static str {
        "Network"
    }

    fn read(&mut self) -> bool {
        let sign = Self::now();
        let changed = sign != *self;
        *self = sign;
        changed
    }

    fn face(&self) -> Face {
        match self.state {
            NetState::Connected => Face::Picture(Icon::Network, theme::TEXT),
            NetState::NoAddress => Face::Picture(Icon::NetworkWaiting, theme::TEXT_MUTED),
            NetState::NoCable if self.is_blocked => Face::Picture(Icon::NetworkBlocked, theme::TEXT_MUTED),
            NetState::NoCable => Face::Picture(Icon::NetworkNoCable, theme::TEXT_MUTED),
            NetState::NoAdapter => Face::Picture(Icon::NetworkNone, theme::TEXT_FAINT),
        }
    }

    fn hint(&self) -> String {
        self.words.clone()
    }

    fn click(&self) {
        // Where the firewall blocks everything, that is what one wants to change.
        let (page, title) = if self.is_blocked { (FIREWALL_PAGE, "Firewall") } else { (NETWORK_PAGE, "Network") };
        mirror!("network sign: opens Settings on its page {title}");
        open_settings(page);
    }
}

/// Settings, on one of its pages. If it is open already, it comes to the front
/// and is told which page was asked for.
pub(super) fn open_settings(page: &str) {
    if let Err(error) = apps::launch_own(programs::SETTINGS, Some(String::from(page))) {
        notice(&tf!("Settings cannot be opened: {error}.", error = shown(&error)));
    }
}

/// The sign of the battery, on a computer that has one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BatterySign {
    is_there: bool,
    is_plugged_in: bool,
    is_low: bool,
    percent: Option<u8>,
    /// The per cent stand beside it.
    shows_percent: bool,
    words: String,
}

impl BatterySign {
    /// The sign for the battery as it stands now.
    fn now() -> Self {
        let status = devices::status();
        Self {
            is_there: status.has_battery,
            is_plugged_in: status.is_plugged_in,
            is_low: status.is_low(),
            percent: status.percent,
            shows_percent: settings::get().battery_percentage,
            words: status.hint(),
        }
    }
}

impl TraySign for BatterySign {
    fn name(&self) -> &'static str {
        "Battery"
    }

    fn read(&mut self) -> bool {
        let sign = Self::now();
        let changed = sign != *self;
        *self = sign;
        changed
    }

    fn face(&self) -> Face {
        let Some(percent) = self.percent else {
            return Face::Picture(Icon::BatteryNone, theme::TEXT_FAINT);
        };
        let (picture, lines) = match (self.is_plugged_in, self.is_low) {
            (true, _) => (Icon::BatteryCharging, theme::TEXT),
            (false, true) => (Icon::BatteryLow, theme::DANGER),
            (false, false) => (Icon::Battery, theme::TEXT),
        };
        Face::Battery {
            picture,
            lines,
            percent,
            filling: if self.is_low { theme::DANGER } else { theme::TEXT },
            beside: if self.shows_percent { format!("{percent}%") } else { String::new() },
        }
    }

    fn hint(&self) -> String {
        self.words.clone()
    }

    fn click(&self) {
        mirror!("battery sign: opens Settings on its page Power");
        open_settings(POWER_PAGE);
    }

    fn is_there(&self) -> bool {
        self.is_there
    }
}

/// The sign of the notices: a bell, while some have been missed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BellSign {
    /// How many.
    missed: usize,
}

impl TraySign for BellSign {
    fn name(&self) -> &'static str {
        "Bell"
    }

    fn read(&mut self) -> bool {
        let missed = notices::missed();
        core::mem::replace(&mut self.missed, missed) != missed
    }

    fn face(&self) -> Face {
        Face::Picture(Icon::Bell, theme::TEXT)
    }

    fn hint(&self) -> String {
        match self.missed {
            0 => String::from(tr("Nothing new.")),
            1 => String::from(tr("1 new notification")),
            missed => tf!("{count} new notifications", count = missed),
        }
    }

    /// The list of the notices.
    fn click(&self) {
        post(Command::History);
    }

    fn is_there(&self) -> bool {
        self.missed > 0
    }
}

/// The sign of the layout that the keyboards have, while there is another one to
/// change to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LayoutSign {
    layouts: Choice,
}

impl TraySign for LayoutSign {
    fn name(&self) -> &'static str {
        "Layout"
    }

    fn read(&mut self) -> bool {
        let layouts = settings::layouts();
        core::mem::replace(&mut self.layouts, layouts) != layouts
    }

    fn face(&self) -> Face {
        Face::Letters(self.layouts.layout.sign)
    }

    fn hint(&self) -> String {
        tf!("Keyboard: {name}", name = tr(layout_title(self.layouts.layout)))
    }

    /// The next layout, as the system key and the space bar do it.
    fn click(&self) {
        if settings::change_layout() {
            signs_changed();
        }
    }

    fn is_there(&self) -> bool {
        self.layouts.next().is_some()
    }
}

/// The sign of the camera, while a program has one: whoever sits in front of it is to know, and by
/// which program he is seen. No program can put a window over the taskbar, and where one of the system has the
/// whole screen the sign is above that ([`Desktop::paint_camera_mark`]). A menu does not hide the sign
/// ([`Desktop::camera_below_menu`]), and no program is asked whether it may be there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CameraSign {
    /// The names of the programs, in English as they come.
    programs: Vec<String>,
}

impl TraySign for CameraSign {
    fn name(&self) -> &'static str {
        "Camera"
    }

    fn read(&mut self) -> bool {
        let programs = with_a_camera();
        let changed = programs != self.programs;
        self.programs = programs;
        changed
    }

    fn face(&self) -> Face {
        Face::Picture(Icon::Camera, theme::DANGER)
    }

    fn hint(&self) -> String {
        let names: Vec<&str> = self.programs.iter().map(|name| tr_name(name)).collect();
        tf!("The camera is on: {programs}", programs = names.join(", "))
    }

    /// Nothing but its line: who it is, is what one wants to know.
    fn click(&self) {
        mirror!("camera sign: says who it is");
    }

    fn speaks_on_click(&self) -> bool {
        true
    }

    fn is_there(&self) -> bool {
        !self.programs.is_empty()
    }
}

/// What a sign says, in a small panel above it.
pub(super) struct Hint {
    /// Which sign says it: its place, counted from the clock.
    sign: usize,
    text: String,
    pub(super) rect: Rect,
}

impl Desktop {
    /// The date and the time, as the language in use writes them.
    pub(super) fn clock_text(&self) -> (String, String) {
        let moment = Moment {
            year: self.clock.year,
            month: self.clock.month,
            day: self.clock.day,
            hour: self.clock.hour,
            minute: self.clock.minute,
        };
        (locale().date_short(&moment), locale().time(&moment))
    }

    pub(super) fn clock_rect(&self) -> Rect {
        let bar = self.taskbar();
        let (date, time) = self.clock_text();
        let date = if self.settings.show_date { font::text_width(&date) + 14 } else { 0 };
        let width = date + font::text_width(&time) + 2 * 12;
        Rect::new(bar.right() - width, bar.y + 1, width, TASKBAR_HEIGHT - 1)
    }

    /// What stands at the left of the clock in safe mode, so that nobody wonders why the
    /// computer looks another way. It takes no room otherwise.
    pub(super) fn mark_rect(&self) -> Rect {
        let clock = self.clock_rect();
        let width = if boot::safe_mode() { font::text_width(tr(SAFE_MODE)) + 2 * 10 } else { 0 };
        Rect::new(clock.x - width, clock.y, width, clock.h)
    }

    /// The sign that is number `sign` from the clock to the left. One that is
    /// not there takes no room.
    pub(super) fn sign_rect(&self, sign: usize) -> Rect {
        let right = self.mark_rect().x - self.width_of_signs(sign);
        let width = self.width_of_signs(sign + 1) - self.width_of_signs(sign);
        Rect::new(right - width, self.launcher().y, width, TASK_BUTTON_HEIGHT)
    }

    /// The room that the first `count` signs take, counted from the clock, or from what stands beside it.
    fn width_of_signs(&self, count: usize) -> i32 {
        self.signs[..count].iter().filter(|sign| sign.is_there()).map(|sign| sign.face().width()).sum()
    }

    /// The sign a point of the screen belongs to.
    pub(super) fn sign_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.signs.len()).find(|&sign| self.sign_rect(sign).contains(x, y))
    }

    /// The right end of the taskbar: the signs and the clock.
    pub(super) fn tray_rect(&self) -> Rect {
        let bar = self.taskbar();
        let x = self.mark_rect().x - self.width_of_signs(self.signs.len());
        Rect::new(x, bar.y + 1, bar.right() - x, TASKBAR_HEIGHT - 1)
    }

    /// Shows above a sign the line it says.
    pub(super) fn show_hint(&mut self, sign: usize) {
        self.drop_hint();
        let text = self.signs[sign].hint();
        let (area, work) = (self.sign_rect(sign), self.work());
        // A program can have any name, and the sign of the camera says it.
        let width = (font::text_width(&text) + 2 * 12).min(work.w - 2 * 8);
        let x = (area.x + (area.w - width) / 2).min(work.right() - width - 8).max(8);
        let rect = Rect::new(x, work.bottom() - HINT_HEIGHT - 8, width, HINT_HEIGHT);
        self.add_damage(rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        mirror!("{} sign says: {text}", self.signs[sign].name().to_ascii_lowercase());
        self.hint = Some(Hint { sign, text, rect });
    }

    pub(super) fn drop_hint(&mut self) {
        if let Some(old) = self.hint.take() {
            self.add_damage(old.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        }
    }

    /// Has the signs read how things stand. One that has something else to
    /// show or to say since is drawn anew, and so is what it is saying.
    pub(super) fn read_signs(&mut self) {
        for sign in 0..self.signs.len() {
            let was_there = self.signs[sign].is_there();
            let width = self.sign_rect(sign).w;
            if !self.signs[sign].read() {
                continue;
            }
            let is_there = self.signs[sign].is_there();
            if !was_there && !is_there {
                continue;
            }
            let name = self.signs[sign].name().to_ascii_lowercase();
            if is_there {
                mirror!("{name} sign: {}", self.signs[sign].hint());
            } else {
                mirror!("{name} sign: gone");
            }
            let speaks = self.hint.as_ref().is_some_and(|hint| hint.sign == sign);
            if self.sign_rect(sign).w != width {
                // The buttons of the windows and the signs beside it move, and there
                // may be room for more buttons or for fewer.
                self.damage_taskbar();
                self.rebuild_entries();
                self.drop_hint();
            } else {
                self.add_damage(self.sign_rect(sign));
            }
            if speaks && is_there {
                self.show_hint(sign);
            }
        }
        self.follow_sound();
        if self.guard.is_full() || !self.has_taskbar() {
            self.add_damage(self.camera_mark_rect().inset(-1));
        }
    }

    /// A click on a sign: it says no more, and does what it is there for.
    pub(super) fn click_sign(&mut self, sign: usize) {
        self.sign_rest = None;
        self.drop_hint();
        self.signs[sign].click();
        if self.signs[sign].speaks_on_click() {
            self.show_hint(sign);
        }
    }

    /// The wheel was turned over a sign. If that changes something, the sign says it at once.
    pub(super) fn turn_sign(&mut self, sign: usize, notches: i32) {
        if self.signs[sign].wheel(notches) {
            self.read_signs();
            let speaks = self.hint.as_ref().is_some_and(|hint| hint.sign == sign);
            if !speaks && self.sound_panel.is_none() {
                self.sign_rest = None;
                self.show_hint(sign);
            }
        }
    }

    /// The right end of the taskbar.
    pub(super) fn paint_tray(&self, painter: &mut Painter<'_, '_>) {
        for (position, sign) in self.signs.iter().enumerate().filter(|(_, sign)| sign.is_there()) {
            let area = self.sign_rect(position);
            if self.sound_panel_of() == Some(position) {
                painter.round(area, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if self.hover == Hit::Sign(position) {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            match sign.face() {
                Face::Picture(picture, color) => painter.icon_centred(picture, icons::LARGE, area, color),
                Face::Letters(letters) => {
                    let x = area.x + (area.w - font::text_width(letters)) / 2;
                    painter.bold(x, text_y(area), letters, theme::TEXT);
                }
                Face::Battery { picture, lines, percent, filling, beside } => {
                    let place = Rect::new(area.x, area.y, SIGN_WIDTH, area.h);
                    let [left, top, full, height] = icons::BATTERY_FILLING;
                    // One that is not quite empty does not look empty.
                    let width = (i32::from(percent) * full + 50) / 100;
                    let width = if percent > 0 { width.max(1) } else { 0 };
                    let size = icons::LARGE as i32;
                    let (x, y) = (place.x + (place.w - size) / 2, place.y + (place.h - size) / 2);
                    painter.fill(Rect::new(x + left, y + top, width, height), filling);
                    painter.icon_centred(picture, icons::LARGE, place, lines);
                    painter.text(area.x + BESIDE.0, text_y(area), &beside, theme::TEXT);
                }
            }
        }

        if boot::safe_mode() {
            let mark = self.mark_rect();
            painter.text(mark.x + 10, text_y(mark), tr(SAFE_MODE), theme::TEXT);
        }

        let clock = self.clock_rect();
        if self.history.is_some() || self.hover == Hit::Clock {
            let ground = if self.history.is_some() { theme::PRESSED } else { theme::HOVER_CHROME };
            let area = Rect::new(clock.x + 4, self.launcher().y, clock.w - 8, TASK_BUTTON_HEIGHT);
            painter.round(area, theme::RADIUS_CONTROL, ground);
        }
        let (date, time) = self.clock_text();
        let mut x = clock.x + 12;
        if self.settings.show_date {
            x = painter.text(x, text_y(clock), &date, theme::TEXT_MUTED) + 14;
        }
        painter.bold(x, text_y(clock), &time, theme::TEXT);
    }

    /// The number of the sign of the camera, while it is there.
    pub(super) fn camera_sign(&self) -> Option<usize> {
        self.signs.iter().position(|sign| sign.speaks_on_click() && sign.is_there())
    }

    /// Where the sign of the camera has to be painted again, because a menu lies over it: one that was
    /// open before the camera went on, or one of a program that is higher than the screen. No program
    /// may hide the sign that way. Without a taskbar the sign is elsewhere, and above all menus.
    pub(super) fn camera_below_menu(&self) -> Option<Rect> {
        let area = self.sign_rect(self.camera_sign().filter(|_| self.has_taskbar())?);
        // The shadow of a menu may fall on it: it is seen in there.
        let hides = |menu: &Menu| !menu.rect.intersect(&area).is_empty();
        let (_, menu) = self.menu.as_ref()?;
        (hides(menu) || menu.sub.as_ref().is_some_and(|(_, sub)| hides(sub))).then_some(area)
    }

    /// Paints that sign.
    pub(super) fn paint_camera_sign(&self, painter: &mut Painter<'_, '_>, area: Rect) {
        painter.fill(area, theme::CHROME);
        if let Some(Face::Picture(picture, color)) = self.camera_sign().map(|position| self.signs[position].face()) {
            painter.icon_centred(picture, icons::LARGE, area, color);
        }
    }

    /// The place at the upper right that belongs to the camera while there is no taskbar: a full panel is
    /// all there is to see, or a window has the whole screen. As wide as the screen, for what it says may
    /// have changed.
    pub(super) fn camera_mark_rect(&self) -> Rect {
        let screen = self.screen();
        Rect::new(screen.x, screen.y + 8, screen.w, HINT_HEIGHT)
    }

    /// The sign of the camera where there is no taskbar: a program that has it goes on while the
    /// computer is locked, or behind a window that has the whole screen. It says its line by itself,
    /// because nothing can rest on it.
    pub(super) fn paint_camera_mark(&self, painter: &mut Painter<'_, '_>) {
        let Some(sign) = self.camera_sign().map(|position| &self.signs[position]) else {
            return;
        };
        let (Face::Picture(picture, color), text) = (sign.face(), sign.hint()) else {
            return;
        };
        let place = self.camera_mark_rect();
        let at_the_right = |width: i32| Rect::new(place.right() - 8 - width, place.y, width, place.h);
        // A program can have any name, but the picture is to be seen whatever that is.
        let whole = at_the_right((SIGN_WIDTH + font::text_width(&text) + 12).min(place.w - 2 * 8));
        // On a small screen the panel may reach up here. The picture always has room beside it.
        let covers = |panel: &Panel| !panel.area().intersect(&whole).is_empty();
        let has_words = !self.guard.panel().is_some_and(covers);
        let area = if has_words { whole } else { at_the_right(SIGN_WIDTH) };
        painter.panel(area, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        painter.icon_centred(picture, icons::LARGE, Rect::new(area.x, area.y, SIGN_WIDTH, area.h), color);
        if has_words {
            painter.text_fitted(area.x + SIGN_WIDTH, text_y(area), &text, area.w - SIGN_WIDTH - 12, theme::TEXT, Weight::Regular);
        }
    }

    pub(super) fn paint_hint(&self, painter: &mut Painter<'_, '_>, hint: &Hint) {
        painter.shadow(hint.rect, theme::RADIUS_CONTROL, theme::SHADOW_PLAIN);
        painter.panel(hint.rect, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        painter.text_fitted(hint.rect.x + 12, text_y(hint.rect), &hint.text, hint.rect.w - 2 * 12, theme::TEXT, Weight::Regular);
    }
}
