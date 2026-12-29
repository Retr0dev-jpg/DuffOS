//! The panel that tells or asks the user something.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_gfx::controls::button_rects;
use duffos_lang::tr;

use super::{
    CELL, Edited, Handled, Look, MENU_ANSWER, PANEL_INSET, PANEL_MARGIN, Panel, Scrollbar, TICK_BOX, TICK_LINE, TextField, Touch,
    button, run_panel, tick_box, wrap,
};
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_H, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::keyboard::{Key, KeyEvent};
use crate::gui::menu::MenuItem;
use crate::gui::painter::Painter;
use crate::gui::theme;
use crate::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::test_line;

/// Width of a dialog, where the window is wide enough for it.
pub(super) const DIALOG_WIDTH: i32 = 420;
/// Height of a line of the text of a dialog.
pub(super) const DIALOG_LINE: i32 = 20;
/// Height of the bar that says how far something is.
const BAR: i32 = 12;
/// How often it is asked how far that is.
const BAR_MS: u64 = 200;
/// Lines the text moves by for one notch of the mouse wheel.
const WHEEL_LINES: isize = 3;

/// How the line for the tests shows a box.
fn mark(ticked: bool) -> char {
    if ticked { 'x' } else { ' ' }
}

/// A panel that tells or asks the user something, with one to four
/// buttons to answer with, a text field if the answer is a text, and
/// boxes to tick if there is something to say yes or no to besides. A text
/// that is longer than the window is high is scrolled.
pub struct Dialog {
    title: String,
    text: String,
    icon: Icon,
    buttons: Vec<&'static str>,
    field: Option<TextField>,
    /// The boxes to tick: what each says, and whether it is ticked.
    ticks: Vec<(String, bool)>,
    /// The box that the pointer is over.
    tick_hovered: Option<usize>,
    /// What the dialog lists instead of a text: names and what they stand
    /// for.
    facts: Vec<(String, String)>,
    stays: bool,
    /// The number of the button that stands out.
    main: usize,
    rect: Rect,
    lines: Vec<String>,
    /// How many of the lines there is room for, and which is the first of
    /// them.
    shown: usize,
    top: usize,
    scrollbar: Scrollbar,
    /// How far something is, in thousandths: see [`Self::run_while`].
    bar: Option<u32>,
    /// Where the keyboard is: the number of a button, or the number behind
    /// the last button for the text field, and those behind that for the
    /// boxes.
    focus: usize,
    hovered: Option<usize>,
    pressed: Option<usize>,
    chosen: usize,
}

impl Dialog {
    fn new(title: &str, text: &str, buttons: &[&'static str]) -> Self {
        Self {
            title: String::from(title),
            text: String::from(text),
            icon: Icon::Info,
            buttons: buttons.to_vec(),
            field: None,
            ticks: Vec::new(),
            tick_hovered: None,
            facts: Vec::new(),
            stays: false,
            main: 0,
            rect: Rect::new(0, 0, 0, 0),
            lines: Vec::new(),
            shown: 0,
            top: 0,
            scrollbar: Scrollbar::new(true),
            bar: None,
            focus: 0,
            hovered: None,
            pressed: None,
            chosen: buttons.len().saturating_sub(1),
        }
    }

    /// Something the user has to know, with an "OK" button. What a dialog is
    /// given to show is in the language in use already, here and below.
    pub fn message(title: &str, text: &str) -> Self {
        Self::new(title, text, &[tr("OK")])
    }

    /// A question. The first button is the one that Enter chooses, the last
    /// one is the one that changes nothing; it is also what Escape chooses.
    pub fn confirm(title: &str, text: &str, buttons: &[&'static str]) -> Self {
        Self::new(title, text, buttons)
    }

    /// A question that is answered with a line of text. `action` is the
    /// word on the button that takes the text; the other one is "Cancel".
    pub fn prompt(title: &str, text: &str, value: &str, action: &'static str) -> Self {
        let mut dialog = Self::new(title, text, &[action, tr("Cancel")]);
        let mut field = TextField::new("");
        field.set_text(value);
        field.select_all();
        field.set_focused(true);
        dialog.field = Some(field);
        dialog.focus = dialog.buttons.len();
        dialog
    }

    /// A list of facts about something, each with its name in front, and
    /// an "OK" button.
    pub fn facts(title: &str, facts: &[(&str, String)]) -> Self {
        let text: Vec<String> = facts.iter().map(|(name, fact)| alloc::format!("{name}: {fact}")).collect();
        let mut dialog = Self::new(title, &text.join("
"), &[tr("OK")]);
        dialog.facts = facts.iter().map(|(name, fact)| (String::from(*name), fact.clone())).collect();
        dialog
    }

    /// Shows the sign for something that went wrong or cannot be undone.
    pub fn warning(mut self) -> Self {
        self.icon = Icon::Warning;
        self
    }

    /// For what cannot be undone: the last button, the one that changes nothing,
    /// stands out and has the keyboard, so that Enter alone does no harm.
    pub fn careful(self) -> Self {
        let last = self.buttons.len().saturating_sub(1);
        self.beginning_with(last)
    }

    /// The button with this number stands out and has the keyboard, and not the first one.
    pub fn beginning_with(mut self, button: usize) -> Self {
        self.main = button.min(self.buttons.len().saturating_sub(1));
        self.focus = self.main;
        self
    }

    /// For the dialog that asks what to do with unsaved work before the
    /// window closes: it stays when the window is asked to close again.
    pub fn for_closing(mut self) -> Self {
        self.stays = true;
        self
    }

    /// In a prompt: selects the first `count` characters of the text
    /// instead of all of it.
    pub fn select_first(mut self, count: usize) -> Self {
        if let Some(field) = &mut self.field {
            field.select_first(count);
        }
        self
    }

    /// In a prompt: what is typed is a password. It shows as dots, and [`Self::secret`]
    /// hands it out; [`Self::value`] does not.
    pub fn masked(mut self) -> Self {
        let mut field = TextField::new("").masked(true);
        field.set_focused(true);
        self.field = Some(field);
        self
    }

    /// In a prompt that is [masked](Self::masked): what is typed shows, for a secret that
    /// somebody reads off a piece of paper.
    pub fn readable(mut self) -> Self {
        self.field = self.field.map(TextField::readable);
        self
    }

    /// Adds another button, which goes on from here: it is the first one, and what was
    /// the only one before stays what Enter and Escape choose.
    pub fn leading_to(mut self, button: &'static str) -> Self {
        self.buttons.insert(0, button);
        self.careful()
    }

    /// Adds a box to tick below the text, or below the last box, with these
    /// words next to it, ticked or not to begin with. [`Self::ticked`] says
    /// how the user left it, and [`Self::ticks`] where there are several.
    pub fn tick(mut self, words: &str, ticked: bool) -> Self {
        self.ticks.push((String::from(words), ticked));
        self
    }

    /// Whether the first box is ticked.
    pub fn ticked(&self) -> bool {
        self.ticks.first().is_some_and(|(_, ticked)| *ticked)
    }

    /// Which of the boxes are ticked.
    pub fn ticks(&self) -> impl Iterator<Item = bool> {
        self.ticks.iter().map(|(_, ticked)| *ticked)
    }

    /// Shows the dialog in the window until the user has answered. Returns
    /// the number of the button that was chosen, counted from 0.
    pub fn run(&mut self, window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>)) -> usize {
        self.announce();
        let stays = self.stays;
        run_panel(window, behind, self, stays);
        self.tell_the_answer();
        self.chosen
    }

    /// Shows the dialog with a bar below the text for as long as something
    /// goes on that the user may wait for or not. `ask` is asked every now
    /// and then how far that is, in thousandths, and says `None` once it is
    /// over. Returns the number of the button that was chosen, or `None` if
    /// it was over before one was.
    pub fn run_while(
        &mut self,
        window: &Window,
        behind: &mut dyn FnMut(&mut Canvas<'_>),
        ask: &mut dyn FnMut() -> Option<u32>,
    ) -> Option<usize> {
        self.bar = Some(ask()?);
        self.announce();
        let mut waiting = Waiting { dialog: self, ask, is_over: false };
        run_panel(window, behind, &mut waiting, false);
        if waiting.is_over {
            test_line!("dialog", "it is over");
            return None;
        }
        self.tell_the_answer();
        Some(self.chosen)
    }

    /// Tells the test scenarios what is asked.
    fn announce(&self) {
        let boxes: String = self.ticks.iter().map(|(words, ticked)| alloc::format!(" ({}) {words}", mark(*ticked))).collect();
        test_line!(
            "dialog",
            "{}: {} [{}]{boxes}",
            self.title,
            self.text.replace('\n', " "),
            self.buttons.join(" | ")
        );
    }

    /// Tells them what was answered.
    fn tell_the_answer(&self) {
        let boxes: String = self.ticks().map(|ticked| alloc::format!(", box ({})", mark(ticked))).collect();
        test_line!("dialog", "answer: {}{boxes}", self.buttons[self.chosen]);
    }

    /// What the text field of a prompt holds.
    pub fn value(&self) -> String {
        self.field.as_ref().map(TextField::text).unwrap_or_default()
    }

    /// The password that was typed into a prompt for one, in the one place where it is
    /// kept: it is wiped when the dialog is let go of. A copy is for whoever makes it to wipe.
    pub fn secret(&self) -> Option<&str> {
        self.field.as_ref().and_then(TextField::secret)
    }

    fn labels(&self) -> Vec<&str> {
        self.buttons.to_vec()
    }

    fn button_rect(&self, index: usize) -> Rect {
        let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
        button_rects(&self.labels(), self.rect.right() - PANEL_INSET, y)[index]
    }

    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.buttons.len()).find(|&index| self.button_rect(index).contains(x, y))
    }

    fn text_left(&self) -> i32 {
        self.rect.x + PANEL_INSET + icons::LARGE as i32 + 12
    }

    fn text_top(&self) -> i32 {
        self.rect.y + PANEL_INSET + CELL_H as i32 + 10
    }

    fn set_focus(&mut self, focus: usize) {
        self.focus = focus;
        if let Some(field) = &mut self.field {
            field.set_focused(focus == self.buttons.len());
        }
    }

    /// Moves the keyboard to the next thing, or to the one before.
    fn step_focus(&mut self, forward: bool) {
        let count = self.first_tick() + self.ticks.len();
        let focus = if forward { (self.focus + 1) % count } else { (self.focus + count - 1) % count };
        self.set_focus(focus);
    }

    fn on_field(&self) -> bool {
        self.field.is_some() && self.focus == self.buttons.len()
    }

    /// The number the first box has for the keyboard.
    fn first_tick(&self) -> usize {
        self.buttons.len() + usize::from(self.field.is_some())
    }

    /// The box that the keyboard is on.
    fn focused_tick(&self) -> Option<usize> {
        self.focus.checked_sub(self.first_tick()).filter(|&index| index < self.ticks.len())
    }

    /// Where a box and its words are: below the text, and below the text
    /// field if there is one.
    fn tick_rect(&self, index: usize) -> Rect {
        let width = (TICK_BOX + 8 + font::text_width(&self.ticks[index].0)).min(self.rect.w - 2 * PANEL_INSET);
        let mut top = self.text_top() + self.shown as i32 * DIALOG_LINE + 8;
        if self.field.is_some() {
            top += theme::CONTROL_HEIGHT + 8;
        }
        Rect::new(self.rect.x + PANEL_INSET, top + index as i32 * TICK_LINE, width, TICK_LINE)
    }

    fn tick_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.ticks.len()).find(|&index| self.tick_rect(index).contains(x, y))
    }

    fn flip_tick(&mut self, index: usize) {
        let ticked = &mut self.ticks[index].1;
        *ticked = !*ticked;
        test_line!("dialog", "box ({})", mark(*ticked));
    }

    /// Where the bar is: right below the text.
    fn bar_rect(&self) -> Rect {
        let left = self.text_left();
        let top = self.text_top() + self.shown as i32 * DIALOG_LINE + 8;
        Rect::new(left, top, (self.rect.right() - PANEL_INSET - left).max(0), BAR)
    }

    fn scroll_to(&mut self, top: usize) -> Handled {
        let top = top.min(self.lines.len().saturating_sub(self.shown));
        if top == self.top {
            return Handled::Ignored;
        }
        self.top = top;
        Handled::Changed
    }

    /// The keys that scroll a text with more lines than there is room for.
    fn scroll_key(&mut self, key: &KeyEvent) -> Option<Handled> {
        if self.shown >= self.lines.len() || self.on_field() {
            return None;
        }
        let page = self.shown.saturating_sub(1).max(1);
        let top = match key.key {
            Key::Up => self.top.saturating_sub(1),
            Key::Down => self.top + 1,
            Key::PageUp => self.top.saturating_sub(page),
            Key::PageDown => self.top + page,
            Key::Home => 0,
            Key::End => self.lines.len(),
            _ => return None,
        };
        Some(self.scroll_to(top))
    }

    fn key(&mut self, key: KeyEvent) -> Handled {
        if let Some(handled) = self.scroll_key(&key) {
            return handled;
        }
        match key.key {
            Key::Escape => {
                self.cancel();
                return Handled::Done;
            }
            Key::Enter => {
                // On the text field and on a box, Enter is the button that
                // stands out.
                self.chosen = if self.focus >= self.buttons.len() { self.main } else { self.focus };
                return Handled::Done;
            }
            Key::Tab => self.step_focus(!key.modifiers.shift),
            Key::Up | Key::Down if self.focused_tick().is_some() && self.ticks.len() > 1 => {
                self.step_focus(key.key == Key::Down);
            }
            Key::Character(' ') if self.focused_tick().is_some() => {
                if let Some(index) = self.focused_tick() {
                    self.flip_tick(index);
                }
            }
            _ if self.focused_tick().is_some() => return Handled::Ignored,
            Key::Left | Key::Up if !self.on_field() => self.set_focus(self.focus.saturating_sub(1)),
            Key::Right | Key::Down if !self.on_field() => self.set_focus((self.focus + 1).min(self.buttons.len() - 1)),
            Key::Character(' ') if !self.on_field() => {
                self.chosen = self.focus;
                return Handled::Done;
            }
            _ => match &mut self.field {
                Some(field) if field.is_focused() => {
                    if field.key(&key) == Edited::No {
                        return Handled::Ignored;
                    }
                }
                _ => return Handled::Ignored,
            },
        }
        Handled::Changed
    }
}

impl Panel for Dialog {
    fn place(&mut self, client: Rect) {
        // The buttons end at the right, so the first one says how much room they take.
        let buttons = button_rects(&self.labels(), 0, 0).first().map_or(0, |first| 2 * PANEL_INSET - first.x);
        let width = (client.w - 2 * PANEL_MARGIN).clamp(200, DIALOG_WIDTH.max(buttons));
        let mut height = PANEL_INSET + CELL_H as i32 + 10;
        if self.bar.is_some() {
            height += 8 + BAR;
        }
        if self.field.is_some() {
            height += 8 + theme::CONTROL_HEIGHT;
        }
        if !self.ticks.is_empty() {
            height += 8 + self.ticks.len() as i32 * TICK_LINE;
        }
        height += 18 + theme::CONTROL_HEIGHT + PANEL_INSET - 2;
        // The text has the room that is left, with a scroll bar beside it if
        // that is not enough.
        let room = ((client.h - 8 - height) / DIALOG_LINE).max(1) as usize;
        let columns = |right: i32| ((width - 2 * PANEL_INSET - icons::LARGE as i32 - 12 - right) / CELL).max(1) as usize;
        self.lines = if self.facts.is_empty() {
            let lines = wrap(&self.text, columns(0));
            if lines.len() > room { wrap(&self.text, columns(theme::SCROLLBAR)) } else { lines }
        } else {
            // One line each; what does not fit is cut.
            self.facts.iter().map(|(_, fact)| fact.clone()).collect()
        };
        self.shown = self.lines.len().min(room);
        self.top = self.top.min(self.lines.len() - self.shown);
        height += self.shown as i32 * DIALOG_LINE;
        self.rect = Rect::new(
            client.x + (client.w - width) / 2,
            (client.y + (client.h - height) / 2).max(client.y + 4),
            width,
            height,
        );
        let top = self.text_top() + self.shown as i32 * DIALOG_LINE + 8;
        let (left, right) = (self.rect.x + PANEL_INSET, self.rect.right() - PANEL_INSET);
        self.scrollbar.set(
            Rect::new(right - theme::SCROLLBAR, self.text_top(), theme::SCROLLBAR, self.shown as i32 * DIALOG_LINE),
            self.lines.len(),
            self.shown,
            self.top,
        );
        if let Some(field) = &mut self.field {
            field.place(Rect::new(left, top, right - left, theme::CONTROL_HEIGHT));
        }
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        let left = self.rect.x + PANEL_INSET;
        painter.text_fitted(
            left,
            self.rect.y + PANEL_INSET,
            &self.title,
            self.rect.w - 2 * PANEL_INSET,
            theme::TEXT,
            Weight::Bold,
        );
        painter.icon(self.icon, icons::LARGE, left, self.text_top(), theme::ACCENT);
        // The names of facts are as wide as the longest of them.
        let names = self.facts.iter().map(|(name, _)| font::text_width(name) + 2 * CELL).max().unwrap_or(0);
        let scrolling = if self.scrollbar.needed() { theme::SCROLLBAR } else { 0 };
        for (index, line) in self.lines.iter().enumerate().skip(self.top).take(self.shown) {
            let y = self.text_top() + (index - self.top) as i32 * DIALOG_LINE + (DIALOG_LINE - CELL_H as i32) / 2;
            if let Some((name, _)) = self.facts.get(index) {
                painter.text(self.text_left(), y, name, theme::TEXT_MUTED);
            }
            let x = self.text_left() + names;
            painter.text_fitted(x, y, line, self.rect.right() - PANEL_INSET - scrolling - x, theme::TEXT, Weight::Regular);
        }
        self.scrollbar.paint(painter, false);
        if let Some(done) = self.bar {
            let area = self.bar_rect();
            painter.panel(area, 0, theme::CHROME_INACTIVE, theme::BORDER);
            let inside = area.inset(1);
            let filled = (i64::from(inside.w) * i64::from(done.min(1000)) / 1000) as i32;
            painter.fill(Rect::new(inside.x, inside.y, filled, inside.h), theme::ACCENT_MARK);
        }
        if let Some(field) = &self.field {
            field.paint(painter);
        }
        for (index, (words, ticked)) in self.ticks.iter().enumerate() {
            let right = self.rect.right() - PANEL_INSET;
            let (hovered, focused) = (self.tick_hovered == Some(index), self.focused_tick() == Some(index));
            tick_box(painter, self.tick_rect(index), right, words, *ticked, hovered, focused);
        }
        for (index, label) in self.buttons.iter().enumerate() {
            let look = if index == self.main { Look::Primary } else { Look::Plain };
            let touch = Touch::new(self.hovered == Some(index), self.pressed == Some(index))
                .focused(self.focus == index && self.buttons.len() > 1);
            button(painter, self.button_rect(index), label, look, touch);
        }
    }

    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled {
        match event {
            WindowEvent::Key(key) if key.pressed => return self.key(key),
            WindowEvent::Wheel { delta, .. } => {
                return self.scroll_to(self.top.saturating_add_signed(delta as isize * WHEEL_LINES));
            }
            WindowEvent::MouseMove { x, y } => {
                if self.scrollbar.dragging() {
                    return self.scrollbar.drag(x, y).map_or(Handled::Ignored, |top| self.scroll_to(top));
                }
                let over_field = self.field.as_ref().is_some_and(|field| field.contains(x, y));
                window.set_cursor(if over_field { Cursor::Text } else { Cursor::Arrow });
                if let Some(field) = self.field.as_mut().filter(|field| field.is_selecting()) {
                    field.drag(x);
                    return Handled::Changed;
                }
                let hovered = self.button_at(x, y);
                let over_tick = self.tick_at(x, y);
                if hovered == self.hovered && over_tick == self.tick_hovered {
                    return Handled::Ignored;
                }
                self.hovered = hovered;
                self.tick_hovered = over_tick;
            }
            WindowEvent::MouseLeave => {
                let over_button = self.hovered.take().is_some();
                let over_tick = self.tick_hovered.take().is_some();
                if !over_button && !over_tick {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseDown {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => {
                let in_field = self.field.as_ref().is_some_and(|field| field.contains(x, y));
                if in_field {
                    self.set_focus(self.buttons.len());
                    if let Some(field) = &mut self.field {
                        match button {
                            MouseButton::Left => field.press(x, clicks, modifiers.shift),
                            MouseButton::Right => window.popup_menu(x, y, field.menu_items()),
                            MouseButton::Middle => {}
                        }
                    }
                } else if button == MouseButton::Left && self.scrollbar.contains(x, y) {
                    return self.scrollbar.press(x, y).map_or(Handled::Ignored, |top| self.scroll_to(top));
                } else if let Some(index) = self.tick_at(x, y).filter(|_| button == MouseButton::Left) {
                    self.set_focus(self.first_tick() + index);
                    self.flip_tick(index);
                } else if button == MouseButton::Left {
                    match self.button_at(x, y) {
                        Some(index) => {
                            self.pressed = Some(index);
                            self.hovered = Some(index);
                            self.set_focus(index);
                        }
                        None => return Handled::Ignored,
                    }
                } else if button == MouseButton::Right {
                    // Beside the text field, the menu holds the answers.
                    let answers = self.buttons.iter().enumerate();
                    let items = answers.map(|(index, label)| MenuItem::new(MENU_ANSWER + index as u16, label)).collect();
                    window.popup_menu(x, y, items);
                    return Handled::Ignored;
                } else {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => {
                if let Some(field) = &mut self.field {
                    field.release();
                }
                self.scrollbar.release();
                match self.pressed.take() {
                    Some(index) if self.button_at(x, y) == Some(index) => {
                        self.chosen = index;
                        return Handled::Done;
                    }
                    Some(_) => {}
                    None => return Handled::Ignored,
                }
            }
            WindowEvent::Menu(Some(id)) => {
                let answer = id.checked_sub(MENU_ANSWER).map(usize::from);
                if let Some(index) = answer.filter(|&index| index < self.buttons.len()) {
                    self.chosen = index;
                    return Handled::Done;
                }
                if let Some(field) = &mut self.field {
                    field.menu(id);
                }
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn cancel(&mut self) {
        self.chosen = self.buttons.len() - 1;
    }
}

/// A dialog while something goes on that it tells of.
struct Waiting<'a> {
    dialog: &'a mut Dialog,
    ask: &'a mut dyn FnMut() -> Option<u32>,
    /// It was over before the user had said anything.
    is_over: bool,
}

impl Panel for Waiting<'_> {
    fn place(&mut self, client: Rect) {
        self.dialog.place(client);
    }

    fn rect(&self) -> Rect {
        self.dialog.rect()
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        self.dialog.paint(painter);
    }

    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled {
        self.dialog.handle(window, event)
    }

    fn cancel(&mut self) {
        self.dialog.cancel();
    }

    fn looks_every(&self) -> Option<u64> {
        Some(BAR_MS)
    }

    fn look(&mut self) -> Handled {
        match (self.ask)() {
            None => {
                self.is_over = true;
                Handled::Done
            }
            now if now == self.dialog.bar => Handled::Ignored,
            now => {
                self.dialog.bar = now;
                Handled::Changed
            }
        }
    }
}
