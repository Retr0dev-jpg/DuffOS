//! How loud it is: the sign of the sound in the taskbar, and the panel above it.
//!
//! A click on the sign opens the panel, with a slider, a button for silence, and a line for
//! each device if there are several. It has the keyboard while it is open: the arrows make it
//! louder and softer, M makes it silent, Tab goes through what can be clicked on. The keys
//! for the volume, which many keyboards have, work without it: a small form of the panel
//! comes up for a moment then, says how loud it is, and is in nobody's way.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_audio::device;
use duffos_gfx::controls::{self, Look, Slider, Touch};
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_kcore::settings::DeviceName;
use duffos_lang::{tf, tr};
use duffos_registry::system::Sound;

use super::geometry::Hit;
use super::mouse::Drag;
use super::tray::{Face, TraySign, open_settings};
use super::{Command, Desktop, post};
use crate::audio::{self, Device};
use crate::gui::canvas::Rect;
use crate::gui::font::{self, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::window::MouseButton;
use crate::{settings, time};

const WIDTH: i32 = 320;
/// Distance from the edge of the screen and from the taskbar.
const LIFT: i32 = 8;
/// Blank space at the sides.
const PADDING: i32 = 14;
/// Height of the line with the name of the device, with the room above it.
const HEAD: i32 = 36;
/// Side of the button for silence, and with it the height of the line with the slider.
const BUTTON: i32 = 32;
/// Room for "100 %".
const PERCENT: i32 = 5 * font::CELL_W as i32;
/// Height of the line of a device.
const LINE: i32 = 30;
/// Blank space between the parts, and above and below the slider in the small form.
const GAP: i32 = 10;
/// How long the small form stays after the last key, in ticks.
const BRIEF_TICKS: u64 = 2 * time::TICK_HZ;
/// What Settings is started with to show its page on the sound.
const PAGE: &str = "sound";

/// How the sound stands.
struct State {
    /// What it can come out of.
    devices: Vec<Device>,
    sound: Sound,
}

impl State {
    fn now() -> Self {
        Self { devices: audio::devices(), sound: settings::get().sound }
    }

    /// What it comes out of. `None` if there is nothing.
    fn device(&self) -> Option<&Device> {
        self.devices.iter().find(|device| device.is_in_use)
    }

    fn percent(&self) -> u8 {
        self.sound.level(self.device().is_some_and(|device| device.is_headphones))
    }

    /// The loudspeaker with as many waves as fits how loud it is.
    fn picture(&self) -> Icon {
        match self.percent() {
            _ if self.sound.muted => Icon::SoundMuted,
            0 => Icon::SoundNone,
            1..=33 => Icon::SoundLow,
            34..=66 => Icon::SoundMiddle,
            _ => Icon::Sound,
        }
    }

    /// Those one can choose from: what nothing is plugged into is left out. None if there is
    /// no choice.
    fn choice(&self) -> Vec<usize> {
        let can_play = |&at: &usize| !self.devices[at].is_empty || self.devices[at].is_in_use;
        let choice: Vec<usize> = (0..self.devices.len()).filter(can_play).collect();
        if choice.len() > 1 { choice } else { Vec::new() }
    }
}

/// The sign of the sound: a loudspeaker with more waves the louder it is. It is not there
/// without a device to hear something with.
pub(super) struct SoundSign {
    state: State,
}

impl SoundSign {
    pub(super) fn now() -> Self {
        Self { state: State::now() }
    }
}

impl TraySign for SoundSign {
    fn name(&self) -> &'static str {
        "Sound"
    }

    fn read(&mut self) -> bool {
        let state = State::now();
        let said = (self.state.picture(), self.hint());
        self.state = state;
        said != (self.state.picture(), self.hint())
    }

    fn face(&self) -> Face {
        Face::Picture(self.state.picture(), if self.state.sound.muted { theme::TEXT_MUTED } else { theme::TEXT })
    }

    fn hint(&self) -> String {
        let device = self.state.device().map_or("", |device| device::shown_short(&device.name));
        match self.state.sound.muted {
            true => tf!("{device}: muted", device = device),
            false => tf!("{device}: {percent} %", device = device, percent = self.state.percent()),
        }
    }

    fn click(&self) {
        post(Command::Sound);
    }

    fn wheel(&self, notches: i32) -> bool {
        turn(-notches);
        true
    }

    fn is_there(&self) -> bool {
        self.state.device().is_some()
    }
}

/// Changes the sound. What is done to the volume is done to the one that is heard, which may
/// be that of headphones.
fn change(what: impl FnOnce(&mut Sound, bool)) {
    let has_headphones = State::now().device().is_some_and(|device| device.is_headphones);
    settings::change_sound(|sound| what(sound, has_headphones));
}

/// Makes it louder by so many steps, or softer.
fn turn(steps: i32) {
    change(|sound, has_headphones| sound.turn(has_headphones, steps));
}

/// What of the panel the pointer or the keyboard can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    Mute,
    Slider,
    /// The line of a device, by its place among all of them.
    Device(usize),
    Settings,
}

pub(super) struct SoundPanel {
    pub(super) rect: Rect,
    /// The place of the sign that it belongs to.
    pub(super) sign: usize,
    /// The small form, which a key has brought up: when it goes, in ticks.
    until: Option<u64>,
    state: State,
    slider: Slider,
    /// What the keyboard is on.
    cursor: Option<Spot>,
}

impl SoundPanel {
    /// Whether it is the small form, which goes by itself and leaves the keyboard to the
    /// window in front.
    pub(super) fn is_brief(&self) -> bool {
        self.until.is_some()
    }

    fn outer(&self) -> Rect {
        self.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
    }

    /// How high it has to be for what is in it.
    fn height(&self) -> i32 {
        if self.is_brief() {
            return BUTTON + 2 * GAP;
        }
        let lines = self.state.choice().len() as i32 * LINE;
        let list = if lines > 0 { lines + 2 * GAP } else { GAP };
        HEAD + BUTTON + list + theme::CONTROL_HEIGHT + PADDING
    }

    fn mute_button(&self) -> Rect {
        let top = if self.is_brief() { GAP } else { HEAD };
        Rect::new(self.rect.x + PADDING - 6, self.rect.y + top, BUTTON, BUTTON)
    }

    fn slider_rect(&self) -> Rect {
        let button = self.mute_button();
        let x = button.right() + 8;
        let right = self.rect.right() - PADDING - PERCENT - 10;
        Rect::new(x, button.y + (BUTTON - Slider::HEIGHT) / 2, right - x, Slider::HEIGHT)
    }

    /// The lines of the devices, each with the place of the device.
    fn lines(&self) -> Vec<(usize, Rect)> {
        if self.is_brief() {
            return Vec::new();
        }
        let top = self.mute_button().bottom() + GAP;
        let line = |(row, at)| (at, Rect::new(self.rect.x + 6, top + row as i32 * LINE, WIDTH - 12, LINE));
        self.state.choice().into_iter().enumerate().map(line).collect()
    }

    fn settings_button(&self) -> Rect {
        let width = controls::button_width(tr("Sound settings..."));
        let y = self.rect.bottom() - PADDING - theme::CONTROL_HEIGHT;
        Rect::new(self.rect.right() - PADDING - width, y, width, theme::CONTROL_HEIGHT)
    }

    /// What a point of the screen is on.
    pub(super) fn spot_at(&self, x: i32, y: i32) -> Option<Spot> {
        if self.mute_button().contains(x, y) {
            return Some(Spot::Mute);
        }
        if self.slider.contains(x, y) {
            return Some(Spot::Slider);
        }
        if let Some((at, _)) = self.lines().iter().find(|(_, line)| line.contains(x, y)) {
            return Some(Spot::Device(*at));
        }
        (!self.is_brief() && self.settings_button().contains(x, y)).then_some(Spot::Settings)
    }

    /// Puts the keyboard on the next thing it can be on, or on the one before.
    fn step(&mut self, forward: bool) {
        let mut stops = alloc::vec![Spot::Mute, Spot::Slider];
        stops.extend(self.lines().iter().map(|&(at, _)| Spot::Device(at)));
        stops.push(Spot::Settings);
        let count = stops.len();
        let at = self.cursor.and_then(|cursor| stops.iter().position(|&stop| stop == cursor));
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        };
        self.cursor = Some(stops[next]);
    }
}

impl Desktop {
    /// The sign whose panel is open.
    pub(super) fn sound_panel_of(&self) -> Option<usize> {
        self.sound_panel.as_ref().filter(|panel| !panel.is_brief()).map(|panel| panel.sign)
    }

    /// Opens the panel, for the sign that was clicked on.
    pub(super) fn open_sound(&mut self) {
        self.close_panels();
        self.show_sound(None);
    }

    fn show_sound(&mut self, until: Option<u64>) {
        let Some(sign) = self.signs.iter().position(|sign| sign.name() == "Sound" && sign.is_there()) else {
            return;
        };
        self.drop_hint();
        self.sign_rest = None;
        self.add_damage(self.sign_rect(sign));
        let state = State::now();
        self.sound_panel = Some(SoundPanel { rect: Rect::default(), sign, until, state, slider: Slider::new(), cursor: None });
        self.follow_sound();
    }

    pub(super) fn close_sound(&mut self) {
        let Some(panel) = self.sound_panel.take() else {
            return;
        };
        self.add_damage(panel.outer());
        self.add_damage(self.sign_rect(panel.sign));
        if self.drag == Drag::Volume {
            self.drag = Drag::None;
        }
        mirror!("sound panel closed");
        self.refresh_hover();
    }

    /// Has the panel show how things stand now, if there is one.
    pub(super) fn follow_sound(&mut self) {
        let Some(mut panel) = self.sound_panel.take() else {
            return;
        };
        let state = State::now();
        let Some(name) = state.device().map(|device| device::shown(&device.name)) else {
            // The device is gone, and the sign with it.
            self.sound_panel = Some(panel);
            self.close_sound();
            return;
        };
        self.add_damage(panel.outer());
        panel.state = state;
        let (sign, work) = (self.sign_rect(panel.sign), self.work());
        let x = (sign.x + (sign.w - WIDTH) / 2).min(work.right() - LIFT - WIDTH).max(LIFT);
        let height = panel.height();
        let rect = Rect::new(x, work.bottom() - LIFT - height, WIDTH, height);
        let is_elsewhere = core::mem::replace(&mut panel.rect, rect) != rect;
        let percent = panel.state.percent();
        let before = panel.slider.value();
        panel.slider.set(panel.slider_rect(), percent.into(), 100);
        self.add_damage(panel.outer());
        if is_elsewhere {
            let names: Vec<String> = panel.lines().iter().map(|&(at, _)| device::shown(&panel.state.devices[at].name)).collect();
            let names = if names.is_empty() { name } else { names.join(" | ") };
            mirror!("sound panel at {} {} {} {}: {names}", rect.x, rect.y, rect.w, rect.h);
        }
        if is_elsewhere || before != panel.slider.value() {
            mirror!("sound panel: {percent} %");
        }
        self.sound_panel = Some(panel);
    }

    /// The small form of the panel goes when nobody has touched a key for a while, unless the
    /// pointer has something to do with it.
    pub(super) fn sound_passes(&mut self) {
        let is_wanted = self.drag == Drag::Volume || matches!(self.hover, Hit::Sound(_));
        let Some(until) = self.sound_panel.as_mut().and_then(|panel| panel.until.as_mut()) else {
            return;
        };
        let now = time::ticks();
        if is_wanted {
            *until = now + BRIEF_TICKS;
        } else if now >= *until {
            self.close_sound();
        }
    }

    /// A key for the volume was pressed, whatever window has the keyboard.
    pub(super) fn sound_by_key(&mut self, what: impl FnOnce(&mut Sound, bool)) {
        if !audio::is_heard() {
            return;
        }
        change(what);
        self.read_signs();
        let until = time::ticks() + BRIEF_TICKS;
        match self.sound_panel.as_mut() {
            Some(panel) => panel.until = panel.until.map(|_| until),
            None => self.show_sound(Some(until)),
        }
        audio::try_volume();
    }

    /// A key while the panel is open: it goes to the panel.
    pub(super) fn sound_key(&mut self, event: &KeyEvent) {
        let Some(panel) = self.sound_panel.as_mut() else {
            return;
        };
        match event.key {
            Key::Escape => self.close_sound(),
            Key::Tab => {
                panel.step(!event.modifiers.shift);
                self.follow_sound();
            }
            Key::Character('m' | 'M') => self.use_sound_spot(Spot::Mute),
            Key::Enter | Key::Character(' ') => {
                if let Some(spot) = panel.cursor {
                    self.use_sound_spot(spot);
                }
            }
            _ => {
                if let Some(percent) = panel.slider.key(event, Sound::STEP.into()) {
                    self.set_volume(percent);
                    audio::try_volume();
                }
            }
        }
    }

    fn set_volume(&mut self, percent: u64) {
        change(|sound, has_headphones| sound.set_level(has_headphones, percent as u8));
        self.read_signs();
    }

    /// Does what a click on something of the panel means.
    fn use_sound_spot(&mut self, spot: Spot) {
        match spot {
            Spot::Mute => {
                change(|sound, _| sound.muted = !sound.muted);
                self.read_signs();
                audio::try_volume();
            }
            Spot::Device(at) => {
                let Some(device) = self.sound_panel.as_ref().and_then(|panel| panel.state.devices.get(at)) else {
                    return;
                };
                mirror!("sound panel: chose {}", device.name);
                // Whoever takes what the system would take anyway wants what is plugged in
                // later as well.
                let output = if device.is_first_choice { None } else { DeviceName::new(&device.name) };
                change(|sound, _| sound.output = output);
                audio::try_volume();
            }
            Spot::Settings => {
                self.close_sound();
                mirror!("sound panel: opens Settings on its page Sound");
                open_settings(PAGE);
            }
            Spot::Slider => {}
        }
    }

    /// A press on the panel.
    pub(super) fn press_sound(&mut self, spot: Option<Spot>, button: MouseButton) {
        let Some(spot) = spot.filter(|_| button == MouseButton::Left) else {
            return;
        };
        if spot == Spot::Slider {
            self.drag = Drag::Volume;
            self.move_volume(Slider::press);
        } else {
            self.use_sound_spot(spot);
        }
    }

    /// The pointer moves with the knob held.
    pub(super) fn drag_volume(&mut self) {
        self.move_volume(Slider::drag);
    }

    pub(super) fn release_volume(&mut self) {
        self.move_volume(|slider, _| {
            slider.release();
            None
        });
        audio::try_volume();
    }

    /// Has something done with the slider, and makes it as loud as that says.
    fn move_volume(&mut self, act: impl FnOnce(&mut Slider, i32) -> Option<u64>) {
        let x = self.pointer.0;
        if let Some(panel) = self.sound_panel.as_mut() {
            let value = act(&mut panel.slider, x);
            let rect = panel.rect;
            self.add_damage(rect);
            if let Some(percent) = value {
                self.set_volume(percent);
                mirror!("sound panel: {percent} %");
            }
        }
    }

    /// The wheel was turned over the panel.
    pub(super) fn wheel_sound(&mut self, notches: i32) {
        turn(-notches);
        self.read_signs();
    }

    pub(super) fn paint_sound(&self, painter: &mut Painter<'_, '_>, panel: &SoundPanel) {
        let (rect, state) = (panel.rect, &panel.state);
        painter.shadow(rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        let hover = match self.hover {
            Hit::Sound(spot) => spot,
            _ => None,
        };
        let touch = |spot| Touch::new(hover == Some(spot), false).focused(panel.cursor == Some(spot));

        controls::icon_button(painter, panel.mute_button(), state.picture(), touch(Spot::Mute));
        panel.slider.paint(painter, touch(Spot::Slider));
        let slider = panel.slider_rect();
        let percent = alloc::format!("{} %", state.percent());
        let color = if state.sound.muted { theme::TEXT_MUTED } else { theme::TEXT };
        painter.text(rect.right() - PADDING - font::text_width(&percent), text_y(slider), &percent, color);
        if panel.is_brief() {
            return;
        }

        let name = state.device().map(|device| device::shown(&device.name)).unwrap_or_default();
        let head = Rect::new(rect.x + PADDING, rect.y, WIDTH - 2 * PADDING, HEAD);
        painter.text_fitted(head.x, text_y(head), &name, head.w, theme::TEXT, Weight::Bold);
        let lines = panel.lines();
        if let (Some((_, first)), Some((_, last))) = (lines.first(), lines.last()) {
            for y in [first.y - GAP / 2, last.bottom() + GAP / 2 - 1] {
                painter.fill(Rect::new(rect.x + 1, y, rect.w - 2, 1), theme::DIVIDER);
            }
        }
        for (at, line) in lines {
            let (device, touch) = (&state.devices[at], touch(Spot::Device(at)));
            if touch.hovered || touch.focused {
                painter.round(line, theme::RADIUS_CONTROL, theme::HOVER);
            }
            if touch.focused {
                painter.stroke(line, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
            }
            let x = rect.x + PADDING;
            let middle = line.y + (line.h - icons::SMALL as i32) / 2;
            if device.is_in_use {
                painter.icon(Icon::Check, icons::SMALL, x, middle, theme::ACCENT);
            }
            let words = x + icons::SMALL as i32 + 10;
            let room = line.right() - 8 - words;
            painter.text_fitted(words, text_y(line), &device::shown(&device.name), room, theme::TEXT, Weight::Regular);
        }
        controls::button(painter, panel.settings_button(), tr("Sound settings..."), Look::Plain, touch(Spot::Settings));
    }
}
