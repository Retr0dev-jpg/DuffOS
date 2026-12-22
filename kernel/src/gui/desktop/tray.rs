//! The right end of the taskbar: the clock, and at its left the signs, small
//! pictures of how something stands, with what they say while the pointer
//! rests on them.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_net::State as NetState;
use duffos_registry::programs;

use super::geometry::Hit;
use super::{Desktop, TASK_BUTTON_HEIGHT, TASKBAR_HEIGHT, notice};
use crate::apps;
use crate::drivers::framebuffer::Color;
use crate::gui::canvas::Rect;
use crate::gui::font;
use crate::gui::icons::{self, Icon};
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;

/// Width of a sign in the taskbar: its picture and the room around it.
const SIGN_WIDTH: i32 = 34;
/// Height of the panel in which a sign says how things stand.
const HINT_HEIGHT: i32 = 30;
/// What Settings is started with to show its page on the network.
const NETWORK_PAGE: &str = "network";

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

    /// The picture of the sign, and the colour of its lines.
    fn picture(&self) -> (Icon, Color);

    /// The line the sign says.
    fn hint(&self) -> String;

    /// What a click on the sign does.
    fn click(&self);
}

/// The signs, from the clock to the left. The order in which they are to
/// stand there, whichever of them exist: the network, the sound, the
/// battery, the bell of the notices, the layout of the keyboard.
pub(super) fn signs() -> Vec<Box<dyn TraySign>> {
    vec![Box::new(NetworkSign::now())]
}

/// The sign of the network: how the network stands, and the line that says
/// so.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NetworkSign {
    state: NetState,
    words: String,
}

impl NetworkSign {
    /// The sign for the network as it stands now.
    fn now() -> Self {
        let status = crate::net::info().status();
        Self {
            state: status.state,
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

    fn picture(&self) -> (Icon, Color) {
        match self.state {
            NetState::Connected => (Icon::Network, theme::TEXT),
            NetState::NoAddress => (Icon::NetworkWaiting, theme::TEXT_MUTED),
            NetState::NoCable => (Icon::NetworkNoCable, theme::TEXT_MUTED),
            NetState::NoAdapter => (Icon::NetworkNone, theme::TEXT_FAINT),
        }
    }

    fn hint(&self) -> String {
        self.words.clone()
    }

    /// Settings, on its page for the network. Settings that is open already
    /// comes to the front and is told which page was asked for.
    fn click(&self) {
        mirror!("network sign: opens Settings on its page Network");
        if let Err(error) = apps::launch_own(programs::SETTINGS, Some(String::from(NETWORK_PAGE))) {
            notice(&format!("Settings cannot be opened: {error}."));
        }
    }
}

/// What a sign says, in a small panel above it.
pub(super) struct Hint {
    /// Which sign says it: its place, counted from the clock.
    sign: usize,
    text: String,
    rect: Rect,
}

impl Desktop {
    pub(super) fn clock_text(&self) -> (String, String) {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let month = MONTHS.get((self.clock.month as usize).wrapping_sub(1)).copied().unwrap_or("?");
        (
            format!("{} {} {}", self.clock.day, month, self.clock.year),
            format!("{:02}:{:02}", self.clock.hour, self.clock.minute),
        )
    }

    pub(super) fn clock_rect(&self) -> Rect {
        let bar = self.taskbar();
        let (date, time) = self.clock_text();
        let date = if self.settings.show_date { font::text_width(&date) + 14 } else { 0 };
        let width = date + font::text_width(&time) + 2 * 12;
        Rect::new(bar.right() - width, bar.y + 1, width, TASKBAR_HEIGHT - 1)
    }

    /// The sign that is number `sign` from the clock to the left.
    pub(super) fn sign_rect(&self, sign: usize) -> Rect {
        let launcher = self.launcher();
        let right = self.clock_rect().x - sign as i32 * SIGN_WIDTH;
        Rect::new(right - SIGN_WIDTH, launcher.y, SIGN_WIDTH, TASK_BUTTON_HEIGHT)
    }

    /// The sign a point of the screen belongs to.
    pub(super) fn sign_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.signs.len()).find(|&sign| self.sign_rect(sign).contains(x, y))
    }

    /// The right end of the taskbar: the signs and the clock.
    pub(super) fn tray_rect(&self) -> Rect {
        let bar = self.taskbar();
        let x = self.clock_rect().x - self.signs.len() as i32 * SIGN_WIDTH;
        Rect::new(x, bar.y + 1, bar.right() - x, TASKBAR_HEIGHT - 1)
    }

    /// Shows above a sign the line it says.
    pub(super) fn show_hint(&mut self, sign: usize) {
        self.drop_hint();
        let text = self.signs[sign].hint();
        let width = font::text_width(&text) + 2 * 12;
        let (area, work) = (self.sign_rect(sign), self.work());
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
            if !self.signs[sign].read() {
                continue;
            }
            mirror!("{} sign: {}", self.signs[sign].name().to_ascii_lowercase(), self.signs[sign].hint());
            self.add_damage(self.sign_rect(sign));
            if self.hint.as_ref().is_some_and(|hint| hint.sign == sign) {
                self.show_hint(sign);
            }
        }
    }

    /// A click on a sign: it says no more, and does what it is there for.
    pub(super) fn click_sign(&mut self, sign: usize) {
        self.sign_rest = None;
        self.drop_hint();
        self.signs[sign].click();
    }

    /// The right end of the taskbar.
    pub(super) fn paint_tray(&self, painter: &mut Painter<'_, '_>) {
        for (position, sign) in self.signs.iter().enumerate() {
            let area = self.sign_rect(position);
            if self.hover == Hit::Sign(position) {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            let (picture, color) = sign.picture();
            painter.icon_centred(picture, icons::LARGE, area, color);
        }

        let clock = self.clock_rect();
        let (date, time) = self.clock_text();
        let mut x = clock.x + 12;
        if self.settings.show_date {
            x = painter.text(x, text_y(clock), &date, theme::TEXT_MUTED) + 14;
        }
        painter.bold(x, text_y(clock), &time, theme::TEXT);
    }

    pub(super) fn paint_hint(&self, painter: &mut Painter<'_, '_>, hint: &Hint) {
        painter.shadow(hint.rect, theme::RADIUS_CONTROL, theme::SHADOW_PLAIN);
        painter.panel(hint.rect, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        painter.text(hint.rect.x + 12, text_y(hint.rect), &hint.text, theme::TEXT);
    }
}
