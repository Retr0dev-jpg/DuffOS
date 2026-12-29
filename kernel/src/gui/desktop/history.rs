//! The list of the notices: a panel above the clock with the date and with
//! everything that was told since the start of the system, and the switch for
//! who does not want to be disturbed.
//!
//! A click on the clock opens it, and so does the system key with N. It has
//! the keyboard while it is open: the arrows and Tab go through what can be
//! clicked on, Enter does what a click does, Delete throws a notice away.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_desk::notices::{Kind, Notice, moved_down};
use duffos_gfx::controls::{self, Look, SWITCH_SIZE, Scrollbar, Touch};
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_lang::{locale, tr};

use super::geometry::Hit;
use super::mouse::Drag;
use super::notices::{Body, CROSS, SYSTEM, Source, paint_cross};
use super::Desktop;
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::window::MouseButton;
use crate::lang::moment;

const WIDTH: i32 = 340;
/// Distance from the edge of the screen and from the taskbar.
const LIFT: i32 = 8;
/// Blank space at the sides.
const PADDING: i32 = 12;
/// Height of the line with the date, and of the one with what can be switched.
const HEAD: i32 = 42;
const FOOT: i32 = 46;
/// Height of the list while there is nothing in it, and the most it has.
const EMPTY: i32 = 76;
const MOST: i32 = 440;
/// Height of a line of a notice.
const LINE: i32 = 18;
/// Blank space above and below a notice.
const ENTRY_PADDING: i32 = 9;
/// The most lines of the text of a notice. (The most that is on the screen, in
/// lines that are shorter.)
const TEXT_LINES: usize = 10;
/// Where the words of a notice begin, behind its picture.
const WORDS: i32 = PADDING + icons::SMALL as i32 + 10;
/// Characters in a line: what fits between the picture and the scroll bar.
const COLUMNS: usize = ((WIDTH - WORDS - theme::SCROLLBAR - 4) / font::CELL_W as i32) as usize;
/// How far one notch of the mouse wheel moves the list.
const WHEEL: i32 = 3 * LINE;

/// What of the list the pointer or the keyboard can be on. The notices go by
/// their numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    Entry(u32),
    /// The cross that throws a notice away.
    Close(u32),
    Scrollbar,
    Clear,
    DoNotDisturb,
}

/// A notice in the list.
struct Entry {
    number: u32,
    body: Body,
    /// When it was told, as the list shows it.
    when: String,
    /// Where it begins, from the beginning of the list, and its height.
    top: i32,
    height: i32,
}

/// The list of the notices, while it is open.
pub(super) struct History {
    pub(super) rect: Rect,
    date: String,
    entries: Vec<Entry>,
    /// How far the list is moved up.
    offset: i32,
    scrollbar: Scrollbar,
    /// What the keyboard is on.
    cursor: Option<Spot>,
}

impl History {
    fn outer(&self) -> Rect {
        self.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
    }

    /// The part of the panel that the notices are in.
    fn list(&self) -> Rect {
        let Rect { x, y, w, h } = self.rect.inset(1);
        Rect::new(x, y + HEAD - 1, w, h - HEAD - FOOT + 2)
    }

    /// Height of all notices together.
    fn length(&self) -> i32 {
        self.entries.last().map_or(0, |entry| entry.top + entry.height)
    }

    /// Where a notice is on the screen, as far as the list shows it.
    fn entry_rect(&self, entry: &Entry) -> Rect {
        let list = self.list();
        let bar = if self.scrollbar.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(list.x + 4, list.y + entry.top - self.offset + 1, list.w - 8 - bar, entry.height - 2)
    }

    /// Where each notice begins in the list, and which of them has to stay where it is when the list
    /// changes: the one under this point of the screen, or else the first that shows.
    fn places(&self, (x, y): (i32, i32)) -> (Vec<(u32, i32)>, usize) {
        let places = self.entries.iter().map(|entry| (entry.number, entry.top)).collect();
        let pointed = self.entries.iter().position(|entry| self.entry_rect(entry).contains(x, y));
        let at = pointed.filter(|_| self.list().contains(x, y));
        let first = || self.entries.iter().position(|entry| entry.top + entry.height > self.offset);
        (places, at.or_else(first).unwrap_or(0))
    }

    fn cross(&self, entry: &Entry) -> Rect {
        let rect = self.entry_rect(entry);
        Rect::new(rect.right() - 4 - CROSS, rect.y + ENTRY_PADDING - 4, CROSS, CROSS)
    }

    fn clear_button(&self) -> Rect {
        let width = controls::button_width(tr("Clear"));
        Rect::new(
            self.rect.x + PADDING,
            self.rect.bottom() - (FOOT + theme::CONTROL_HEIGHT) / 2,
            width,
            theme::CONTROL_HEIGHT,
        )
    }

    /// The words "Do not disturb" and the switch behind them.
    fn do_not_disturb(&self) -> (Rect, Rect) {
        let (width, height) = SWITCH_SIZE;
        let line = Rect::new(self.rect.x, self.rect.bottom() - FOOT, self.rect.w, FOOT);
        let switch = Rect::new(line.right() - PADDING - width, line.y + (FOOT - height) / 2, width, height);
        let words = font::text_width(tr("Do not disturb"));
        (Rect::new(switch.x - 10 - words, switch.y, words, height), switch)
    }

    /// What a point of the screen is on.
    pub(super) fn spot_at(&self, x: i32, y: i32) -> Option<Spot> {
        if self.scrollbar.contains(x, y) {
            return Some(Spot::Scrollbar);
        }
        if self.list().contains(x, y) {
            let entry = self.entries.iter().find(|entry| self.entry_rect(entry).contains(x, y))?;
            let on_cross = self.cross(entry).contains(x, y);
            return Some(if on_cross { Spot::Close(entry.number) } else { Spot::Entry(entry.number) });
        }
        let (words, switch) = self.do_not_disturb();
        if words.union(&switch).contains(x, y) {
            return Some(Spot::DoNotDisturb);
        }
        (!self.entries.is_empty() && self.clear_button().contains(x, y)).then_some(Spot::Clear)
    }

    /// What the keyboard goes through, from the top to the bottom.
    fn stops(&self) -> Vec<Spot> {
        let mut stops: Vec<Spot> = self.entries.iter().map(|entry| Spot::Entry(entry.number)).collect();
        if !stops.is_empty() {
            stops.push(Spot::Clear);
        }
        stops.push(Spot::DoNotDisturb);
        stops
    }

    /// Moves the list so that it begins `offset` pixels down.
    fn scroll_to(&mut self, offset: i32) {
        let list = self.list();
        self.offset = offset.min(self.length() - list.h).max(0);
        self.scrollbar.set(
            Rect::new(list.right() - theme::SCROLLBAR, list.y, theme::SCROLLBAR, list.h),
            self.length() as usize,
            list.h.max(0) as usize,
            self.offset as usize,
        );
    }

    /// Puts the keyboard on the next thing it can be on, or on the one before.
    fn step(&mut self, forward: bool) {
        let stops = self.stops();
        let count = stops.len();
        let at = self.cursor.and_then(|cursor| stops.iter().position(|&stop| stop == cursor));
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        };
        self.cursor = Some(stops[next]);
        // A notice that is out of sight comes into it, whole if it can.
        if let Spot::Entry(number) = stops[next]
            && let Some(entry) = self.entries.iter().find(|entry| entry.number == number)
        {
            let (top, bottom) = (entry.top, entry.top + entry.height);
            let offset = self.offset.max(bottom - self.list().h).min(top);
            self.scroll_to(offset);
        }
    }

    fn paint_entry(&self, painter: &mut Painter<'_, '_>, entry: &Entry, hover: Option<Spot>) {
        let rect = self.entry_rect(entry);
        let focused = self.cursor == Some(Spot::Entry(entry.number));
        let hovered = matches!(hover, Some(Spot::Entry(number) | Spot::Close(number)) if number == entry.number);
        if hovered || focused {
            painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER);
        }
        if focused {
            painter.stroke(rect, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        let body = &entry.body;
        let x = self.rect.x + WORDS;
        let mut y = rect.y + ENTRY_PADDING - 1;
        painter.icon(body.icon, icons::SMALL, self.rect.x + PADDING, y, theme::TEXT);

        // Who tells it and when; under the pointer the cross takes the place
        // of the time.
        let when = rect.right() - 6 - font::text_width(&entry.when);
        let room = when - 8 - x - if body.kind == Kind::Info { 0 } else { icons::SMALL as i32 + 6 };
        let from = body.from.as_deref().unwrap_or(SYSTEM);
        let end = painter.text_fitted(x, y, from, room, theme::TEXT_MUTED, Weight::Regular);
        if body.kind != Kind::Info && body.from.is_some() {
            painter.icon(Icon::Warning, icons::SMALL, end + 6, y, theme::TEXT);
        }
        if hovered {
            paint_cross(painter, self.cross(entry), hover == Some(Spot::Close(entry.number)));
        } else {
            painter.text(when, y, &entry.when, theme::TEXT_MUTED);
        }
        y += LINE;
        for line in &body.title {
            painter.bold(x, y, line, theme::TEXT);
            y += LINE;
        }
        for line in &body.text {
            painter.text(x, y, line, theme::TEXT);
            y += LINE;
        }
    }
}

impl Desktop {
    pub(super) fn toggle_history(&mut self, by_key: bool) {
        if self.history.is_some() {
            self.close_history();
            return;
        }
        self.close_menu(None);
        self.dismiss_preview();
        self.close_sound();
        self.drop_hint();
        self.look_at_notices();
        self.history = Some(History {
            rect: Rect::default(),
            date: String::new(),
            entries: Vec::new(),
            offset: 0,
            scrollbar: Scrollbar::new(true),
            cursor: None,
        });
        // The clock is drawn as pressed while the list is open.
        self.add_damage(self.clock_rect());
        // Takes the notices off the screen, and lays out the list.
        self.update_notices();
        if by_key && let Some(history) = self.history.as_mut() {
            history.step(true);
        }
    }

    pub(super) fn close_history(&mut self) {
        let Some(history) = self.history.take() else {
            return;
        };
        self.add_damage(history.outer());
        self.add_damage(self.clock_rect());
        if self.drag == Drag::Scrollbar {
            self.drag = Drag::None;
        }
        mirror!("history closed");
        self.refresh_hover();
    }

    /// Lays the list out anew, if it is open, for what there is to show now.
    pub(super) fn lay_out_history(&mut self) {
        let Some(mut history) = self.history.take() else {
            return;
        };
        let now = moment();
        let (before, at) = history.places(self.pointer);
        let list_before = history.list().y;
        let mut top = 0;
        history.entries = self.kept_notices(|notice: &Notice<Source>| {
            let body = Body::new(notice, COLUMNS, TEXT_LINES);
            let rows = 1 + body.title.len() + body.text.len();
            let height = rows as i32 * LINE + 2 * ENTRY_PADDING;
            let entry = Entry {
                number: notice.number,
                body,
                when: locale().when(&notice.about.at, &now),
                top,
                height,
            };
            top += height;
            entry
        });
        history.date = locale().date_with_weekday(&now);

        let work = self.work();
        let length = if history.entries.is_empty() { EMPTY } else { history.length() };
        let height = length.min(MOST).min(work.h - 2 * LIFT - HEAD - FOOT) + HEAD + FOOT;
        let rect = Rect::new(work.right() - LIFT - WIDTH, work.bottom() - LIFT - height, WIDTH, height);
        self.add_damage(history.outer());
        history.rect = rect;
        self.add_damage(history.outer());
        // While there is room the list grows upwards, and what is in it stays where it is. After that it is
        // moved for that: somebody may be about to click.
        let (after, _) = history.places(self.pointer);
        let offset = moved_down(&before, at, &after).map_or(history.offset, |by| history.offset + by + history.list().y - list_before);
        history.scroll_to(offset);
        let stops = history.stops();
        history.cursor = history.cursor.filter(|cursor| stops.contains(cursor));

        if cfg!(feature = "test-mirror") {
            let titles: Vec<String> = history
                .entries
                .iter()
                .map(|entry| {
                    let words = if entry.body.title.is_empty() { &entry.body.text } else { &entry.body.title };
                    words.join(" ")
                })
                .collect();
            mirror!(
                "history at {} {} {} {}: {}",
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                if titles.is_empty() { String::from("nothing new") } else { titles.join(" | ") }
            );
        }
        self.history = Some(history);
    }

    /// The part of the screen that shows whether something of the list is
    /// under the pointer.
    fn damage_history(&mut self) {
        if let Some(history) = &self.history {
            self.add_damage(history.rect);
        }
    }

    /// A press on the open list.
    pub(super) fn press_history(&mut self, spot: Option<Spot>, button: MouseButton) {
        if button != MouseButton::Left {
            return;
        }
        let Some(spot) = spot else {
            return;
        };
        if spot == Spot::Scrollbar {
            let (x, y) = self.pointer;
            self.drag = Drag::Scrollbar;
            self.move_history(|history| history.scrollbar.press(x, y));
        } else {
            self.use_spot(spot);
        }
    }

    /// The pointer moves with the bar of the list held.
    pub(super) fn drag_history(&mut self) {
        let (x, y) = self.pointer;
        self.move_history(|history| history.scrollbar.drag(x, y));
    }

    pub(super) fn release_history(&mut self) {
        self.move_history(|history| {
            history.scrollbar.release();
            None
        });
    }

    /// One notch of the wheel over the list, or several.
    pub(super) fn wheel_history(&mut self, notches: i32) {
        self.move_history(|history| Some((history.offset + notches * WHEEL).max(0) as usize));
    }

    /// Has something done with the scroll bar, and moves the list to where that
    /// says.
    fn move_history(&mut self, act: impl FnOnce(&mut History) -> Option<usize>) {
        if let Some(history) = self.history.as_mut() {
            if let Some(offset) = act(history) {
                history.scroll_to(offset as i32);
            }
            self.damage_history();
            self.refresh_hover();
        }
    }

    /// Does what a click on something of the list means.
    fn use_spot(&mut self, spot: Spot) {
        match spot {
            Spot::Entry(number) => self.answer_notice(number),
            Spot::Close(number) => self.drop_notice(number),
            Spot::Clear => self.clear_notices(),
            Spot::DoNotDisturb => {
                self.turn_do_not_disturb();
                self.damage_history();
            }
            Spot::Scrollbar => {}
        }
    }

    /// A key while the list is open: it goes to the list.
    pub(super) fn history_key(&mut self, event: KeyEvent) {
        let forward = match event.key {
            Key::Down | Key::Right => true,
            Key::Up | Key::Left => false,
            Key::Tab => !event.modifiers.shift,
            Key::Escape => {
                self.close_history();
                return;
            }
            Key::Enter | Key::Character(' ') => {
                if let Some(spot) = self.history.as_ref().and_then(|history| history.cursor) {
                    self.use_spot(spot);
                }
                return;
            }
            Key::Delete => {
                let Some(history) = self.history.as_mut() else {
                    return;
                };
                if let Some(Spot::Entry(number)) = history.cursor {
                    // The keyboard goes on to the notice below, or to the last.
                    let entries = &history.entries;
                    let at = entries.iter().position(|entry| entry.number == number).unwrap_or(0);
                    let next = entries.get(at + 1).or(at.checked_sub(1).and_then(|before| entries.get(before)));
                    history.cursor = next.map(|entry| Spot::Entry(entry.number));
                    self.drop_notice(number);
                }
                return;
            }
            _ => return,
        };
        if let Some(history) = self.history.as_mut() {
            history.step(forward);
        }
        self.damage_history();
        self.refresh_hover();
    }

    pub(super) fn paint_history(&self, painter: &mut Painter<'_, '_>, history: &History) {
        let rect = history.rect;
        painter.shadow(rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        let hover = match self.hover {
            Hit::History(spot) => spot,
            _ => None,
        };

        let list = history.list();
        if history.entries.is_empty() {
            let words = tr("Nothing new.");
            let x = list.x + (list.w - font::text_width(words)) / 2;
            painter.text(x, text_y(list), words, theme::TEXT_MUTED);
        }
        // What of the notices lies in the list is painted, and no pixel beside
        // it: one can begin above the list and end below.
        let (ox, oy) = painter.origin();
        let canvas: &mut Canvas<'_> = painter.canvas();
        let shown = canvas.bounds().translate(ox, oy).intersect(&list);
        if !shown.is_empty() {
            let mut part = canvas.region(shown.translate(-ox, -oy));
            let mut inner = Painter::with_origin(&mut part, shown.x, shown.y);
            for (place, entry) in history.entries.iter().enumerate() {
                let area = history.entry_rect(entry);
                if area.intersect(&shown).is_empty() {
                    continue;
                }
                if place > 0 {
                    inner.fill(Rect::new(rect.x + WORDS, area.y - 1, area.right() - rect.x - WORDS, 1), theme::DIVIDER);
                }
                history.paint_entry(&mut inner, entry, hover);
            }
            history.scrollbar.paint(&mut inner, hover == Some(Spot::Scrollbar));
        }

        // The head and the foot.
        painter.bold(rect.x + PADDING, rect.y + (HEAD - font::CELL_H as i32) / 2, &history.date, theme::TEXT);
        painter.fill(Rect::new(list.x, list.y - 1, list.w, 1), theme::DIVIDER);
        painter.fill(Rect::new(list.x, list.bottom(), list.w, 1), theme::DIVIDER);
        let touch = |spot| Touch::new(hover == Some(spot), false).focused(history.cursor == Some(spot));
        controls::button(
            painter,
            history.clear_button(),
            tr("Clear"),
            Look::Plain,
            touch(Spot::Clear).disabled(history.entries.is_empty()),
        );
        let (words, switch) = history.do_not_disturb();
        painter.text(words.x, text_y(words), tr("Do not disturb"), theme::TEXT);
        controls::switch(painter, switch, !self.settings.show_notices, touch(Spot::DoNotDisturb));
    }
}
