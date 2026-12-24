//! The panel that offers a few things to choose from.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_gfx::controls::button_rects;
use duffos_lang::tr;

use super::dialog::{DIALOG_LINE, DIALOG_WIDTH};
use super::{
    CELL, Handled, Look, MENU_ANSWER, PANEL_INSET, PANEL_MARGIN, Panel, Scrollbar, TICK_BOX, TICK_LINE, Touch, button,
    run_panel, tick_box, wrap,
};
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_H, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::keyboard::{Key, KeyEvent};
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::window::{MouseButton, Window, WindowEvent};
use crate::test_line;

/// Height of a line of the list of a chooser.
pub(super) const CHOICE_ROW: i32 = 30;
/// The most lines the list of a chooser shows at once.
const CHOICE_ROWS: usize = 6;

/// One of the things a [`Chooser`] offers: a picture and a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub icon: Icon,
    pub label: String,
}

/// The parts of a chooser the keyboard can be on, in the order of the Tab
/// key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChooserPart {
    List,
    Tick,
    Accept,
    Cancel,
}

/// A panel that offers a short list of things, each with its picture, and
/// lets the user take one: the program to open a file with, say. Below the
/// list there may be a box to tick, for a choice that is to hold from now
/// on.
pub struct Chooser {
    title: String,
    text: String,
    choices: Vec<Choice>,
    selected: usize,
    /// The first choice that is in view.
    top: usize,
    /// What the box says; no box without words.
    tick: Option<String>,
    ticked: bool,
    accept: &'static str,
    rect: Rect,
    lines: Vec<String>,
    list: Rect,
    scrollbar: Scrollbar,
    focus: ChooserPart,
    hovered: Option<ChooserPart>,
    hovered_row: Option<usize>,
    pressed: Option<ChooserPart>,
    taken: bool,
}

impl Chooser {
    /// A chooser with a title, a line or two that say what is asked, and
    /// the things to choose from. The first one is selected.
    pub fn new(title: &str, text: &str, choices: Vec<Choice>) -> Self {
        Self {
            title: String::from(title),
            text: String::from(text),
            choices,
            selected: 0,
            top: 0,
            tick: None,
            ticked: false,
            accept: tr("OK"),
            rect: Rect::new(0, 0, 0, 0),
            lines: Vec::new(),
            list: Rect::new(0, 0, 0, 0),
            scrollbar: Scrollbar::new(true),
            focus: ChooserPart::List,
            hovered: None,
            hovered_row: None,
            pressed: None,
            taken: false,
        }
    }

    /// Selects another choice than the first to begin with.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index.min(self.choices.len().saturating_sub(1));
        self
    }

    /// The word on the button that takes the choice.
    pub fn accept(mut self, label: &'static str) -> Self {
        self.accept = label;
        self
    }

    /// Adds a box to tick, with these words next to it.
    pub fn tick(mut self, words: &str) -> Self {
        self.tick = Some(String::from(words));
        self
    }

    /// Shows the chooser in the window until the user has answered.
    /// Returns the number of the choice that was taken, counted from 0,
    /// and whether the box was ticked; `None` if the user thought better
    /// of it.
    pub fn run(&mut self, window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>)) -> Option<(usize, bool)> {
        let labels: Vec<&str> = self.choices.iter().map(|choice| choice.label.as_str()).collect();
        test_line!(
            "chooser",
            "{}: {} [{}]{}",
            self.title,
            self.text.replace('\n', " "),
            labels.join(" | "),
            self.tick.as_deref().map(|words| alloc::format!(" ( ) {words}")).unwrap_or_default()
        );
        run_panel(window, behind, self, false);
        let result = (self.taken && self.selected < self.choices.len()).then_some((self.selected, self.ticked));
        match result {
            Some((index, ticked)) => {
                test_line!("chooser", "chose {}{}", self.choices[index].label, if ticked { ", box ticked" } else { "" })
            }
            None => test_line!("chooser", "chose nothing"),
        }
        result
    }

    fn rows(&self) -> usize {
        ((self.list.h - 2) / CHOICE_ROW).max(1) as usize
    }

    fn row_rect(&self, row: usize) -> Rect {
        let width = self.list.w - 2 - if self.scrollbar.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(self.list.x + 1, self.list.y + 1 + row as i32 * CHOICE_ROW, width, CHOICE_ROW)
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.list.contains(x, y) || (self.scrollbar.needed() && self.scrollbar.contains(x, y)) {
            return None;
        }
        let row = ((y - self.list.y - 1).max(0) / CHOICE_ROW) as usize;
        let index = self.top + row;
        (row < self.rows() && index < self.choices.len()).then_some(index)
    }

    /// Where the box and its words are.
    fn tick_rect(&self) -> Rect {
        let words = self.tick.as_deref().map_or(0, font::text_width);
        let width = (TICK_BOX + 8 + words).min(self.rect.w - 2 * PANEL_INSET);
        Rect::new(self.rect.x + PANEL_INSET, self.list.bottom() + 10, width, TICK_LINE)
    }

    fn button_rect(&self, part: ChooserPart) -> Rect {
        let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
        let rects = button_rects(&[self.accept, tr("Cancel")], self.rect.right() - PANEL_INSET, y);
        rects[usize::from(part == ChooserPart::Cancel)]
    }

    /// The part at a place, the list aside.
    fn part_at(&self, x: i32, y: i32) -> Option<ChooserPart> {
        if self.tick.is_some() && self.tick_rect().contains(x, y) {
            return Some(ChooserPart::Tick);
        }
        [ChooserPart::Accept, ChooserPart::Cancel]
            .into_iter()
            .find(|&part| self.button_rect(part).contains(x, y))
    }

    fn set_scroll(&mut self, top: usize) {
        self.top = top.min(self.choices.len().saturating_sub(self.rows()));
    }

    fn select(&mut self, index: usize) {
        if self.choices.is_empty() {
            return;
        }
        self.selected = index.min(self.choices.len() - 1);
        self.focus = ChooserPart::List;
        // Into view.
        let rows = self.rows();
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + rows {
            self.top = self.selected + 1 - rows;
        }
    }

    fn step_focus(&mut self, forward: bool) {
        let mut parts = alloc::vec![ChooserPart::List];
        if self.tick.is_some() {
            parts.push(ChooserPart::Tick);
        }
        parts.extend([ChooserPart::Accept, ChooserPart::Cancel]);
        let at = parts.iter().position(|&part| part == self.focus).unwrap_or(0);
        let next = if forward { at + 1 } else { at + parts.len() - 1 } % parts.len();
        self.focus = parts[next];
    }

    /// Does what a part does when it is pressed.
    fn act(&mut self, part: ChooserPart) -> Handled {
        match part {
            ChooserPart::Tick => {
                self.ticked = !self.ticked;
                Handled::Changed
            }
            ChooserPart::List | ChooserPart::Accept if !self.choices.is_empty() => {
                self.taken = true;
                Handled::Done
            }
            ChooserPart::List | ChooserPart::Accept => Handled::Ignored,
            ChooserPart::Cancel => {
                self.cancel();
                Handled::Done
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Handled {
        let page = self.rows().saturating_sub(1).max(1);
        match key.key {
            Key::Escape => return self.act(ChooserPart::Cancel),
            // Enter takes what is selected, wherever the keyboard is,
            // except on the button that takes nothing.
            Key::Enter if self.focus == ChooserPart::Cancel => return self.act(ChooserPart::Cancel),
            Key::Enter => return self.act(ChooserPart::Accept),
            Key::Character(' ') if self.focus != ChooserPart::List => return self.act(self.focus),
            Key::Tab => self.step_focus(!key.modifiers.shift),
            Key::Up => self.select(self.selected.saturating_sub(1)),
            Key::Down => self.select(self.selected + 1),
            Key::PageUp => self.select(self.selected.saturating_sub(page)),
            Key::PageDown => self.select(self.selected + page),
            Key::Home => self.select(0),
            Key::End => self.select(usize::MAX),
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }
}

impl Panel for Chooser {
    fn place(&mut self, client: Rect) {
        let width = (client.w - 2 * PANEL_MARGIN).clamp(240, DIALOG_WIDTH);
        let columns = (width - 2 * PANEL_INSET) / CELL;
        self.lines = wrap(&self.text, columns.max(1) as usize);
        let above = PANEL_INSET + CELL_H as i32 + 10 + self.lines.len() as i32 * DIALOG_LINE + 8;
        let below = if self.tick.is_some() { 10 + TICK_LINE } else { 0 } + 18 + theme::CONTROL_HEIGHT + PANEL_INSET - 2;
        // As many lines as there are choices, up to a few; fewer in a
        // window that has no room for them.
        let mut rows = self.choices.len().clamp(1, CHOICE_ROWS) as i32;
        while rows > 2 && above + rows * CHOICE_ROW + 2 + below > client.h - 8 {
            rows -= 1;
        }
        let height = above + rows * CHOICE_ROW + 2 + below;
        self.rect = Rect::new(
            client.x + (client.w - width) / 2,
            (client.y + (client.h - height) / 2).max(client.y + 4),
            width,
            height,
        );
        self.list = Rect::new(
            self.rect.x + PANEL_INSET,
            self.rect.y + above,
            width - 2 * PANEL_INSET,
            rows * CHOICE_ROW + 2,
        );
        self.set_scroll(self.top);
        let selected = self.selected;
        let focus = self.focus;
        self.select(selected);
        self.focus = focus;
        self.scrollbar.set(
            Rect::new(self.list.right() - theme::SCROLLBAR - 1, self.list.y + 1, theme::SCROLLBAR, self.list.h - 2),
            self.choices.len(),
            self.rows(),
            self.top,
        );
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        let left = self.rect.x + PANEL_INSET;
        let room = self.rect.w - 2 * PANEL_INSET;
        painter.text_fitted(left, self.rect.y + PANEL_INSET, &self.title, room, theme::TEXT, Weight::Bold);
        let text_top = self.rect.y + PANEL_INSET + CELL_H as i32 + 10;
        for (index, line) in self.lines.iter().enumerate() {
            let y = text_top + index as i32 * DIALOG_LINE + (DIALOG_LINE - CELL_H as i32) / 2;
            painter.text_fitted(left, y, line, room, theme::TEXT, Weight::Regular);
        }

        // The list.
        let line = if self.focus == ChooserPart::List { theme::ACCENT_MARK } else { theme::BORDER };
        painter.panel(self.list, theme::RADIUS_CONTROL, theme::SURFACE, line);
        for row in 0..self.rows() {
            let index = self.top + row;
            let Some(choice) = self.choices.get(index) else {
                break;
            };
            let area = self.row_rect(row);
            if self.selected == index {
                painter.round(area.inset(1), 4, theme::SELECTION);
            } else if self.hovered_row == Some(index) {
                painter.round(area.inset(1), 4, theme::HOVER);
            }
            let side = icons::SMALL as i32;
            painter.icon(choice.icon, icons::SMALL, area.x + 10, area.y + (area.h - side) / 2, theme::TEXT);
            let x = area.x + 10 + side + 10;
            painter.text_fitted(x, text_y(area), &choice.label, area.right() - 8 - x, theme::TEXT, Weight::Regular);
        }
        if self.choices.is_empty() {
            painter.text(self.list.x + 12, self.list.y + 10, tr("There is nothing to choose from."), theme::TEXT_MUTED);
        }
        self.scrollbar.paint(painter, false);

        // The box.
        if let Some(words) = &self.tick {
            let hovered = self.hovered == Some(ChooserPart::Tick);
            let focused = self.focus == ChooserPart::Tick;
            let right = self.rect.right() - PANEL_INSET;
            tick_box(painter, self.tick_rect(), right, words, self.ticked, hovered, focused);
        }

        for (part, label, look) in [
            (ChooserPart::Accept, self.accept, Look::Primary),
            (ChooserPart::Cancel, tr("Cancel"), Look::Plain),
        ] {
            let touch = Touch::new(self.hovered == Some(part), self.pressed == Some(part))
                .disabled(part == ChooserPart::Accept && self.choices.is_empty())
                .focused(self.focus == part);
            button(painter, self.button_rect(part), label, look, touch);
        }
    }

    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled {
        match event {
            WindowEvent::Key(key) if key.pressed => return self.key(key),
            WindowEvent::Wheel { delta, .. } => {
                let top = self.top.saturating_add_signed(delta as isize * 3);
                self.set_scroll(top);
            }
            WindowEvent::MouseMove { x, y } => {
                if let Some(top) = self.scrollbar.drag(x, y) {
                    self.set_scroll(top);
                } else {
                    let (part, row) = (self.part_at(x, y), self.row_at(x, y));
                    if (part, row) == (self.hovered, self.hovered_row) {
                        return Handled::Ignored;
                    }
                    self.hovered = part;
                    self.hovered_row = row;
                }
            }
            WindowEvent::MouseLeave => {
                self.hovered = None;
                self.hovered_row = None;
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Right,
                ..
            } => {
                // On a line of the list the menu is about that line, and
                // everywhere it offers what the buttons do.
                if let Some(index) = self.row_at(x, y) {
                    self.select(index);
                }
                let items = alloc::vec![
                    MenuItem::new(MENU_ANSWER, self.accept).enabled(!self.choices.is_empty()),
                    MenuItem::separator(),
                    MenuItem::new(MENU_ANSWER + 1, tr("Cancel")),
                ];
                window.popup_menu(x, y, items);
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                ..
            } => {
                if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
                    if let Some(top) = self.scrollbar.press(x, y) {
                        self.set_scroll(top);
                    }
                } else if let Some(index) = self.row_at(x, y) {
                    self.select(index);
                    if clicks == 2 {
                        return self.act(ChooserPart::Accept);
                    }
                } else if let Some(part) = self.part_at(x, y) {
                    self.pressed = Some(part);
                    self.hovered = Some(part);
                    self.focus = part;
                } else {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => {
                self.scrollbar.release();
                match self.pressed.take() {
                    Some(part) if self.part_at(x, y) == Some(part) => return self.act(part),
                    Some(_) => {}
                    None => return Handled::Ignored,
                }
            }
            WindowEvent::Menu(Some(id)) => {
                return match id.checked_sub(MENU_ANSWER) {
                    Some(0) => self.act(ChooserPart::Accept),
                    Some(1) => self.act(ChooserPart::Cancel),
                    _ => Handled::Ignored,
                };
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn cancel(&mut self) {
        self.taken = false;
    }
}
