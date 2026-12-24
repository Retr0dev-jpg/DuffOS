//! The panel that lets the user choose a file.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, Metadata, path, sort_entries};
use duffos_gfx::controls::button_rects;
use duffos_lang::{t, tr};

use super::dialog::DIALOG_LINE;
use super::{
    CELL, Edited, Handled, Look, MENU_ANSWER, PANEL_INSET, PANEL_MARGIN, Panel, Scrollbar, TextField, Touch, button, explain,
    icon_button, run_panel, wrap,
};
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_H, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::keyboard::{Key, KeyEvent};
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::{files as fs, test_line};

/// Height of a line of the list of a file picker.
const PICK_ROW: i32 = 24;
const PICKER_WIDTH: i32 = 500;
const PICKER_HEIGHT: i32 = 400;

/// The buttons of a file picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickButton {
    Up,
    Accept,
    Cancel,
}

/// The panel that lets the user choose a file to open, or a folder and a
/// name to save under.
struct FilePicker {
    save: bool,
    folder: String,
    entries: Vec<Metadata>,
    /// Why the folder cannot be shown.
    problem: Option<&'static str>,
    selected: Option<usize>,
    /// The first entry that is shown.
    top: usize,
    name: TextField,
    /// What is wrong with the name that was typed.
    remark: &'static str,
    scrollbar: Scrollbar,
    hovered: Option<PickButton>,
    pressed: Option<PickButton>,
    hovered_row: Option<usize>,
    result: Option<String>,
    rect: Rect,
    list: Rect,
}

impl FilePicker {
    fn new(save: bool, folder: &str, name: &str) -> Self {
        let mut field = TextField::new(if save { tr("Name of the file") } else { "" });
        field.set_text(name);
        // The part in front of the ending is what one most likely changes.
        match name.rfind('.') {
            Some(dot) if dot > 0 => field.select_first(name[..dot].chars().count()),
            _ => field.select_all(),
        }
        field.set_focused(save);
        let mut picker = Self {
            save,
            folder: String::new(),
            entries: Vec::new(),
            problem: None,
            selected: None,
            top: 0,
            name: field,
            remark: "",
            scrollbar: Scrollbar::new(true),
            hovered: None,
            pressed: None,
            hovered_row: None,
            result: None,
            rect: Rect::new(0, 0, 0, 0),
            list: Rect::new(0, 0, 0, 0),
        };
        picker.enter(folder);
        picker
    }

    /// What it is for, in English: [`tr`] has it for the user.
    fn title(&self) -> &'static str {
        if self.save { t!("Save as") } else { t!("Open") }
    }

    fn accept_label(&self) -> &'static str {
        if self.save { tr("Save") } else { tr("Open") }
    }

    /// Shows another folder.
    fn enter(&mut self, folder: &str) {
        self.folder = path::normalize(path::ROOT, folder);
        match fs::list(&self.folder) {
            Ok(mut entries) => {
                sort_entries(&mut entries);
                self.entries = entries;
                self.problem = None;
            }
            Err(error) => {
                self.entries = Vec::new();
                self.problem = Some(explain(error));
            }
        }
        self.selected = None;
        self.top = 0;
        self.remark = "";
        test_line!("picker", "{} in {}: {} items", self.title(), self.folder, self.entries.len());
    }

    fn rows(&self) -> usize {
        (self.list.h / PICK_ROW).max(1) as usize
    }

    fn row_rect(&self, row: usize) -> Rect {
        Rect::new(self.list.x + 1, self.list.y + 1 + row as i32 * PICK_ROW, self.list.w - 2, PICK_ROW)
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.list.contains(x, y) || self.scrollbar.contains(x, y) {
            return None;
        }
        let index = self.top + ((y - self.list.y - 1) / PICK_ROW).max(0) as usize;
        (index < self.entries.len()).then_some(index)
    }

    fn button_rect(&self, button: PickButton) -> Rect {
        let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
        let rects = button_rects(&[self.accept_label(), tr("Cancel")], self.rect.right() - PANEL_INSET, y);
        match button {
            PickButton::Up => Rect::new(
                self.rect.x + PANEL_INSET,
                self.rect.y + PANEL_INSET + CELL_H as i32 + 8,
                theme::CONTROL_HEIGHT,
                theme::CONTROL_HEIGHT,
            ),
            PickButton::Accept => rects[0],
            PickButton::Cancel => rects[1],
        }
    }

    fn button_at(&self, x: i32, y: i32) -> Option<PickButton> {
        [PickButton::Up, PickButton::Accept, PickButton::Cancel]
            .into_iter()
            .find(|&button| self.button_rect(button).contains(x, y))
    }

    fn at_the_top(&self) -> bool {
        self.folder == path::ROOT
    }

    fn go_up(&mut self) {
        if !self.at_the_top() {
            let from = self.folder.clone();
            self.enter(path::parent(&from));
            // The folder one came from is the one to go back into.
            self.selected = self
                .entries
                .iter()
                .position(|entry| Some(entry.name.as_str()) == path::file_name(&from));
            self.show_selected();
        }
    }

    fn set_scroll(&mut self, top: usize) {
        self.top = top.min(self.entries.len().saturating_sub(self.rows()));
    }

    fn show_selected(&mut self) {
        if let Some(selected) = self.selected {
            let rows = self.rows();
            if selected < self.top {
                self.top = selected;
            } else if selected >= self.top + rows {
                self.top = selected + 1 - rows;
            }
        }
    }

    /// Makes an entry the selected one. The name of a file goes into the
    /// text field.
    fn select(&mut self, index: usize) {
        if self.entries.is_empty() {
            return;
        }
        let index = index.min(self.entries.len() - 1);
        self.selected = Some(index);
        if !self.entries[index].is_dir {
            let name = self.entries[index].name.clone();
            self.name.set_text(&name);
        }
        self.remark = "";
        self.show_selected();
    }

    fn move_selection(&mut self, by: isize) {
        let index = match self.selected {
            Some(selected) => selected.saturating_add_signed(by),
            None if by < 0 => self.entries.len().saturating_sub(1),
            None => 0,
        };
        self.select(index);
    }

    /// The user is done choosing: opens the folder that is meant, or takes
    /// the file.
    fn accept(&mut self) -> Handled {
        let selected_folder = self.selected.filter(|&index| self.entries[index].is_dir);
        let typed = self.name.text();
        let typed = typed.trim();
        // With the keyboard in the list, a folder there is the one meant.
        if let Some(index) = selected_folder.filter(|_| !self.name.is_focused() || typed.is_empty()) {
            let folder = path::join(&self.folder, &self.entries[index].name);
            self.enter(&folder);
            return Handled::Changed;
        }
        if typed.is_empty() {
            self.remark = if self.save { tr("Type a name for the file first.") } else { tr("Choose a file first.") };
            return Handled::Changed;
        }
        let target = path::normalize(&self.folder, typed);
        match fs::metadata(&target) {
            Ok(found) if found.is_dir => {
                self.enter(&target);
                self.name.set_text("");
                Handled::Changed
            }
            Ok(_) => {
                self.result = Some(target);
                Handled::Done
            }
            Err(FsError::NotFound) if self.save => {
                if matches!(fs::metadata(path::parent(&target)), Ok(folder) if folder.is_dir) {
                    self.result = Some(target);
                    Handled::Done
                } else {
                    self.remark = tr("There is no such folder.");
                    Handled::Changed
                }
            }
            Err(FsError::NotFound) => {
                self.remark = tr("There is no file with this name here.");
                Handled::Changed
            }
            Err(error) => {
                self.remark = explain(error);
                Handled::Changed
            }
        }
    }

    fn press_button(&mut self, button: PickButton) -> Handled {
        match button {
            PickButton::Up => {
                self.go_up();
                Handled::Changed
            }
            PickButton::Accept => self.accept(),
            PickButton::Cancel => {
                self.cancel();
                Handled::Done
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Handled {
        let in_list = !self.name.is_focused();
        let rows = self.rows() as isize;
        match key.key {
            Key::Escape => {
                self.cancel();
                return Handled::Done;
            }
            Key::Enter => return self.accept(),
            Key::Tab => self.name.set_focused(in_list),
            Key::Up if key.modifiers.alt => self.go_up(),
            Key::Up => self.move_selection(-1),
            Key::Down => self.move_selection(1),
            Key::PageUp => self.move_selection(-rows),
            Key::PageDown => self.move_selection(rows),
            Key::Home if in_list => self.select(0),
            Key::End if in_list => self.select(usize::MAX),
            Key::Backspace if in_list => self.go_up(),
            _ => {
                // Typing goes to the name, wherever the keyboard was.
                if in_list && key.character.is_some_and(|ch| !ch.is_control()) && !key.modifiers.ctrl {
                    self.name.set_focused(true);
                }
                if !self.name.is_focused() || self.name.key(&key) == Edited::No {
                    return Handled::Ignored;
                }
                self.remark = "";
            }
        }
        Handled::Changed
    }
}

impl Panel for FilePicker {
    fn place(&mut self, client: Rect) {
        let width = (client.w - 2 * PANEL_MARGIN).clamp(240, PICKER_WIDTH);
        let height = (client.h - 2 * PANEL_MARGIN).clamp(200, PICKER_HEIGHT);
        self.rect = Rect::new(
            client.x + (client.w - width) / 2,
            (client.y + (client.h - height) / 2).max(client.y + 4),
            width,
            height,
        );
        let (left, right) = (self.rect.x + PANEL_INSET, self.rect.right() - PANEL_INSET);
        let buttons = self.button_rect(PickButton::Accept).y;
        let name = buttons - 12 - theme::CONTROL_HEIGHT;
        let top = self.button_rect(PickButton::Up).bottom() + 8;
        self.list = Rect::new(left, top, right - left, (name - 8 - top).max(PICK_ROW + 2));
        let label = font::text_width(tr("Name")) + 10;
        self.name
            .place(Rect::new(left + label, name, right - left - label, theme::CONTROL_HEIGHT));
        self.set_scroll(self.top);
        self.scrollbar.set(
            Rect::new(self.list.right() - theme::SCROLLBAR - 1, self.list.y + 1, theme::SCROLLBAR, self.list.h - 2),
            self.entries.len(),
            self.rows(),
            self.top,
        );
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        let left = self.rect.x + PANEL_INSET;
        painter.bold(left, self.rect.y + PANEL_INSET, tr(self.title()), theme::TEXT);

        // The folder and the way out of it.
        let up = self.button_rect(PickButton::Up);
        let touch = Touch::new(self.hovered == Some(PickButton::Up), self.pressed == Some(PickButton::Up))
            .disabled(self.at_the_top());
        icon_button(painter, up, Icon::Up, touch);
        painter.icon(Icon::Folder, icons::SMALL, up.right() + 8, up.y + (up.h - icons::SMALL as i32) / 2, theme::TEXT);
        // The way to the folder, in the words the File Explorer uses.
        let mut shown = String::from(tr("Computer"));
        for part in self.folder.split('/').filter(|part| !part.is_empty()) {
            shown.push_str(" > ");
            shown.push_str(part);
        }
        let x = up.right() + 8 + icons::SMALL as i32 + 6;
        painter.text_fitted(x, text_y(up), &shown, self.rect.right() - PANEL_INSET - x, theme::TEXT, Weight::Regular);

        // The list.
        painter.panel(self.list, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        let scrolling = self.scrollbar.needed();
        let room = self.list.w - 2 - if scrolling { theme::SCROLLBAR } else { 0 };
        for row in 0..self.rows() {
            let index = self.top + row;
            let Some(entry) = self.entries.get(index) else {
                break;
            };
            let area = self.row_rect(row);
            if area.bottom() > self.list.bottom() - 1 {
                break;
            }
            let area = Rect::new(area.x, area.y, room, area.h);
            if self.selected == Some(index) {
                let color = if self.name.is_focused() { theme::HOVER } else { theme::SELECTION };
                painter.round(area.inset(1), 4, color);
            } else if self.hovered_row == Some(index) {
                painter.round(area.inset(1), 4, theme::HOVER);
            }
            let icon = if entry.is_dir {
                Icon::Folder
            } else if looks_like_text(&entry.name) {
                Icon::TextFile
            } else if entry.name.to_ascii_lowercase().ends_with(".pdf") {
                Icon::PdfFile
            } else {
                Icon::File
            };
            painter.icon(icon, icons::SMALL, area.x + 8, area.y + (area.h - icons::SMALL as i32) / 2, theme::TEXT);
            let x = area.x + 8 + icons::SMALL as i32 + 8;
            painter.text_fitted(x, text_y(area), &entry.name, area.right() - 8 - x, theme::TEXT, Weight::Regular);
        }
        if self.entries.is_empty() {
            let words = self.problem.unwrap_or(tr("This folder is empty."));
            for (index, line) in wrap(words, ((self.list.w - 24) / CELL).max(1) as usize).iter().enumerate() {
                painter.text(
                    self.list.x + 12,
                    self.list.y + 10 + index as i32 * DIALOG_LINE,
                    line,
                    theme::TEXT_MUTED,
                );
            }
        }
        self.scrollbar.paint(painter, false);

        // The name and the buttons.
        let name = self.name.rect();
        painter.text(left, text_y(name), tr("Name"), theme::TEXT_MUTED);
        self.name.paint(painter);
        let accept = self.button_rect(PickButton::Accept);
        if !self.remark.is_empty() {
            // Beside the buttons there is room for two lines.
            let room = accept.x - 10 - left;
            let mut lines = wrap(self.remark, (room / CELL).max(1) as usize);
            if lines.len() > 2 {
                let rest = lines.split_off(1).join(" ");
                lines.push(rest);
            }
            let first = text_y(accept) - (lines.len() as i32 - 1) * CELL_H as i32 / 2;
            for (index, line) in lines.iter().enumerate() {
                let y = first + index as i32 * CELL_H as i32;
                painter.text_fitted(left, y, line, room, theme::DANGER, Weight::Regular);
            }
        }
        for (which, label, look) in [
            (PickButton::Accept, self.accept_label(), Look::Primary),
            (PickButton::Cancel, tr("Cancel"), Look::Plain),
        ] {
            let touch = Touch::new(self.hovered == Some(which), self.pressed == Some(which));
            button(painter, self.button_rect(which), label, look, touch);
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
                window.set_cursor(if self.name.contains(x, y) { Cursor::Text } else { Cursor::Arrow });
                if self.name.is_selecting() {
                    self.name.drag(x);
                } else if let Some(top) = self.scrollbar.drag(x, y) {
                    self.set_scroll(top);
                } else {
                    let (button, row) = (self.button_at(x, y), self.row_at(x, y));
                    if (button, row) == (self.hovered, self.hovered_row) {
                        return Handled::Ignored;
                    }
                    self.hovered = button;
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
                if self.name.contains(x, y) {
                    self.name.set_focused(true);
                    window.popup_menu(x, y, self.name.menu_items());
                } else {
                    // On a line of the list the menu is about that line,
                    // and everywhere it offers what the buttons do.
                    if let Some(index) = self.row_at(x, y) {
                        self.name.set_focused(false);
                        self.select(index);
                    }
                    let item = |button: PickButton, label: &str| MenuItem::new(MENU_ANSWER + button as u16, label);
                    let items = alloc::vec![
                        item(PickButton::Accept, self.accept_label()),
                        item(PickButton::Up, tr("Go up one folder")).enabled(!self.at_the_top()),
                        MenuItem::separator(),
                        item(PickButton::Cancel, tr("Cancel")),
                    ];
                    window.popup_menu(x, y, items);
                }
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => {
                if self.name.contains(x, y) {
                    self.name.set_focused(true);
                    self.name.press(x, clicks, modifiers.shift);
                } else if self.scrollbar.contains(x, y) {
                    if let Some(top) = self.scrollbar.press(x, y) {
                        self.set_scroll(top);
                    }
                } else if let Some(index) = self.row_at(x, y) {
                    self.name.set_focused(false);
                    self.select(index);
                    if clicks == 2 {
                        return self.accept();
                    }
                } else if let Some(button) = self.button_at(x, y) {
                    self.pressed = Some(button);
                    self.hovered = Some(button);
                } else {
                    return Handled::Ignored;
                }
            }
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => {
                self.name.release();
                self.scrollbar.release();
                if let Some(button) = self.pressed.take()
                    && self.button_at(x, y) == Some(button)
                    && !(button == PickButton::Up && self.at_the_top())
                {
                    return self.press_button(button);
                }
            }
            WindowEvent::Menu(Some(id)) => {
                let buttons = [PickButton::Up, PickButton::Accept, PickButton::Cancel];
                match buttons.into_iter().find(|&button| MENU_ANSWER + button as u16 == id) {
                    Some(button) => return self.press_button(button),
                    None => {
                        self.name.menu(id);
                    }
                }
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn cancel(&mut self) {
        self.result = None;
    }
}

/// Whether the name of a file ends like that of a text file. Only for the
/// picture next to the name: what a file really holds shows when it is
/// opened.
pub fn looks_like_text(name: &str) -> bool {
    const ENDINGS: [&str; 12] = [
        "txt", "md", "log", "cfg", "ini", "csv", "rs", "toml", "json", "xml", "htm", "html",
    ];
    match name.rsplit_once('.') {
        Some((_, ending)) => ENDINGS.iter().any(|known| ending.eq_ignore_ascii_case(known)),
        None => false,
    }
}

/// Lets the user choose a file. With `save`, a file that does not exist yet
/// can be named, and `name` is the name that is offered; without, the file
/// has to exist. The panel starts in `folder`. Returns the full path of the
/// file, or `None` if the user thought better of it.
pub fn pick_file(
    window: &Window,
    behind: &mut dyn FnMut(&mut Canvas<'_>),
    save: bool,
    folder: &str,
    name: &str,
) -> Option<String> {
    let mut picker = FilePicker::new(save, folder, name);
    run_panel(window, behind, &mut picker, false);
    test_line!("picker", "chose {}", picker.result.as_deref().unwrap_or("nothing"));
    picker.result
}
