//! The right end of the taskbar: the clock, and at its left the sign of the
//! network with what it says while the pointer rests on it.

use alloc::format;
use alloc::string::String;

use duffos_net::State as NetState;
use duffos_registry::programs;

use super::{Desktop, TASK_BUTTON_HEIGHT, TASKBAR_HEIGHT, notice};
use crate::apps;
use crate::drivers::framebuffer::Color;
use crate::gui::canvas::Rect;
use crate::gui::font;
use crate::gui::icons::Icon;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;

/// Width of the sign of the network in the taskbar, at the left of the
/// clock: its picture and the room around it.
const SIGN_WIDTH: i32 = 34;
/// Height of the panel the sign says it in.
const HINT_HEIGHT: i32 = 30;
/// What Settings is started with to show its page on the network.
const NETWORK_PAGE: &str = "network";

/// The sign of the network in the taskbar: how the network stands, and
/// the line that says so while the pointer rests on the sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sign {
    state: NetState,
    words: String,
}

impl Sign {
    /// The sign for the network as it stands now.
    pub(super) fn read() -> Self {
        let status = crate::net::info().status();
        Self {
            state: status.state,
            words: status.hint(),
        }
    }

    /// The picture of the sign, and the colour of its lines.
    pub(super) fn picture(&self) -> (Icon, Color) {
        match self.state {
            NetState::Connected => (Icon::Network, theme::TEXT),
            NetState::NoAddress => (Icon::NetworkWaiting, theme::TEXT_MUTED),
            NetState::NoCable => (Icon::NetworkNoCable, theme::TEXT_MUTED),
            NetState::NoAdapter => (Icon::NetworkNone, theme::TEXT_FAINT),
        }
    }
}

/// What the sign of the network says, in a small panel above it.
pub(super) struct Hint {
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

    /// The sign of the network, at the left of the clock.
    pub(super) fn sign_rect(&self) -> Rect {
        let launcher = self.launcher();
        Rect::new(self.clock_rect().x - SIGN_WIDTH, launcher.y, SIGN_WIDTH, TASK_BUTTON_HEIGHT)
    }

    /// The right end of the taskbar: the sign of the network and the clock.
    pub(super) fn tray_rect(&self) -> Rect {
        let (bar, sign) = (self.taskbar(), self.sign_rect());
        Rect::new(sign.x, bar.y + 1, bar.right() - sign.x, TASKBAR_HEIGHT - 1)
    }

    /// Shows above the sign of the network how the network stands.
    pub(super) fn show_hint(&mut self) {
        self.drop_hint();
        let text = self.network.words.clone();
        let width = font::text_width(&text) + 2 * 12;
        let (sign, work) = (self.sign_rect(), self.work());
        let x = (sign.x + (sign.w - width) / 2).min(work.right() - width - 8).max(8);
        let rect = Rect::new(x, work.bottom() - HINT_HEIGHT - 8, width, HINT_HEIGHT);
        self.add_damage(rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        mirror!("network sign says: {text}");
        self.hint = Some(Hint { text, rect });
    }

    pub(super) fn drop_hint(&mut self) {
        if let Some(old) = self.hint.take() {
            self.add_damage(old.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        }
    }

    /// Reads how the network stands. If that is not what the sign shows,
    /// the sign is drawn anew, and so is what it is saying.
    pub(super) fn read_network(&mut self) {
        let sign = Sign::read();
        if sign == self.network {
            return;
        }
        mirror!("network sign: {}", sign.words);
        self.network = sign;
        self.add_damage(self.sign_rect());
        if self.hint.is_some() {
            self.show_hint();
        }
    }

    /// A click on the sign of the network: Settings, on its page for the
    /// network. Settings that is open already comes to the front and is
    /// told which page was asked for.
    pub(super) fn open_network_settings(&mut self) {
        self.sign_rest = None;
        self.drop_hint();
        mirror!("network sign: opens Settings on its page Network");
        if let Err(error) = apps::launch_own(programs::SETTINGS, Some(String::from(NETWORK_PAGE))) {
            notice(&format!("Settings cannot be opened: {error}."));
        }
    }

    pub(super) fn paint_hint(&self, painter: &mut Painter<'_, '_>, hint: &Hint) {
        painter.shadow(hint.rect, theme::RADIUS_CONTROL, theme::SHADOW_PLAIN);
        painter.panel(hint.rect, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        painter.text(hint.rect.x + 12, text_y(hint.rect), &hint.text, theme::TEXT);
    }
}
