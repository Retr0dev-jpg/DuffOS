//! Notices: what the desktop tells the user when no window is there to tell
//! it, in a panel above the taskbar.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Command, Desktop, post};
use crate::gui::canvas::Rect;
use crate::gui::font;
use crate::gui::icons::{self, Icon};
use crate::gui::painter::Painter;
use crate::gui::theme;
use crate::time;

/// How long a notice stays on the screen.
const NOTICE_TICKS: u64 = 8 * time::TICK_HZ;
/// Characters in a line of a notice.
const NOTICE_COLUMNS: usize = 44;
/// The most lines of a notice. The longest that the system has to say, that a
/// program was closed and why, fits into them in every language there is.
const NOTICE_LINES: usize = 8;

/// Something that happened, for the user to know, in the language in use.
pub struct Notification<'a> {
    /// What happened, in a few words and without a full stop.
    pub title: &'a str,
    /// What there is to say about it, in whole sentences.
    pub text: &'a str,
}

/// Tells the user something in a small panel above the taskbar.
pub fn notice(text: &str) {
    post(Command::Notice(String::from(text)));
}

/// Tells the user that something happened: a notice with the title and, as
/// the next sentence, the text. Any task may call this.
pub fn notify(notification: Notification<'_>) {
    notice(&format!("{}. {}", notification.title, notification.text));
}

/// Something the desktop tells the user in a panel of its own.
pub(super) struct Notice {
    lines: Vec<String>,
    pub(super) rect: Rect,
    pub(super) until: u64,
}

impl Desktop {
    pub(super) fn show_notice(&mut self, text: &str) {
        if let Some(old) = self.notice.take() {
            self.add_damage(old.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        }
        // Broken into lines at spaces.
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            match lines.last_mut() {
                Some(line) if line.chars().count() + 1 + word.chars().count() <= NOTICE_COLUMNS => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(String::from(word)),
            }
        }
        lines.truncate(NOTICE_LINES);
        let width = lines.iter().map(|line| font::text_width(line)).max().unwrap_or(0) + icons::LARGE as i32 + 3 * 14;
        let height = (lines.len() as i32 * 20).max(icons::LARGE as i32) + 2 * 14;
        let work = self.work();
        let rect = Rect::new(work.right() - width - 16, work.bottom() - height - 16, width, height);
        self.add_damage(rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        mirror!("notice: {}", lines.join(" "));
        self.notice = Some(Notice {
            lines,
            rect,
            until: time::ticks() + NOTICE_TICKS,
        });
    }

    pub(super) fn drop_notice(&mut self) {
        if let Some(old) = self.notice.take() {
            self.add_damage(old.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)));
        }
    }

    pub(super) fn paint_notice(&self, painter: &mut Painter<'_, '_>, notice: &Notice) {
        let rect = notice.rect;
        painter.shadow(rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        painter.icon(Icon::Info, icons::LARGE, rect.x + 14, rect.y + 14, theme::ACCENT);
        for (row, line) in notice.lines.iter().enumerate() {
            painter.text(
                rect.x + 2 * 14 + icons::LARGE as i32,
                rect.y + 14 + 2 + row as i32 * 20,
                line,
                theme::TEXT,
            );
        }
    }
}
