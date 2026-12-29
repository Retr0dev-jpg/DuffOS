//! The panel that lets the user choose a file or a folder, on any disk of the computer.
//!
//! A program of the system shows it in its own window. For any other one the system shows it
//! ([`ChooserPanel`]), in a window in front of that of the program: what the user chooses there the program
//! may use, and whatever else there is to be seen in the panel the program does not see.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_fs::{FsError, Listing, Metadata, path, sort_entries};
use duffos_gfx::controls::{button_rects, dim};
use duffos_lang::{shown, t, tf, tr, tr_name};

use super::dialog::{DIALOG_LINE, Dialog};
use super::{
    CELL, Edited, Handled, Look, MENU_ANSWER, PANEL_INSET, PANEL_MARGIN, Panel, Scrollbar, TextField, Touch, button, explain,
    hand_back, icon_button, run_panel, wrap,
};
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_H, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::keyboard::{Key, KeyEvent};
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::pick::{self, Wanted};
use crate::volumes::{self, Asked, Volume};
use crate::{Error, env, files as fs, process, test_line, time};

/// Height of a line of the list of a file picker.
const PICK_ROW: i32 = 24;
const PICKER_WIDTH: i32 = 500;
const PICKER_HEIGHT: i32 = 400;
/// How long the panel waits for an answer about the disks before it says that
/// it does.
const AT_ONCE_MS: u64 = 100;
/// How often it looks from then on whether there is one, and how long a program waits for
/// something to happen to its window before it looks again whether the user has chosen in the
/// panel of the system.
const LOOK_MS: u64 = 50;
/// How long the panel of the system is there before something can be chosen in it, in milliseconds. A program opens it
/// when it likes, with a name in it that it likes: whoever was typing then has given it nothing. The time
/// begins again with each key that comes too early.
const TOO_EARLY_MS: u64 = 500;
/// So many characters of what a program calls itself stand in the panel: it chooses its name itself, and a long one would
/// take the room of everything else.
const MOST_NAME: usize = 48;

/// The buttons of a file picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickButton {
    Up,
    Accept,
    Cancel,
}

/// What the panel waits for that a disk has to do first.
enum Waiting {
    /// Which disks there are; with the one that is the selected one then.
    Disks(Asked<Result<Vec<Volume>, FsError>>, Option<String>),
    /// This one is opened.
    Open(Asked<Result<(), FsError>>, Volume),
}

/// The panel that lets the user choose a file to open, or a folder and a
/// name to save under.
struct FilePicker {
    save: bool,
    /// What the disk of the system is called.
    system: String,
    /// It is a folder that is chosen, and there are only folders to be seen.
    folders: bool,
    /// The keyboard is on the button that takes the folder.
    on_accept: bool,
    /// What the user is told in a window of the system that shows nothing else but this, in place
    /// of the title.
    words: Option<String>,
    /// Since when it is shown, or since when the last key came that was too early.
    since_ms: u64,
    lines: Vec<String>,
    folder: String,
    entries: Vec<Metadata>,
    /// The disks of the computer, while those are what the list shows, in the
    /// place of a folder.
    disks: Option<Vec<Volume>>,
    waiting: Option<Waiting>,
    /// Why the folder cannot be shown.
    problem: Option<&'static str>,
    selected: Option<usize>,
    /// The first entry that is shown.
    top: usize,
    name: TextField,
    /// What is wrong with the name that was typed, or with the disk that was
    /// chosen.
    remark: String,
    /// The ending that a name gets which has none.
    ending: Option<String>,
    scrollbar: Scrollbar,
    hovered: Option<PickButton>,
    pressed: Option<PickButton>,
    hovered_row: Option<usize>,
    result: Option<String>,
    rect: Rect,
    list: Rect,
}

impl FilePicker {
    fn new(wanted: Wanted, folder: &str, name: &str) -> Self {
        let save = wanted == Wanted::Name;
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
            system: volumes::title_of_root(),
            folders: wanted == Wanted::Folder,
            on_accept: false,
            words: None,
            since_ms: 0,
            lines: Vec::new(),
            folder: String::new(),
            entries: Vec::new(),
            disks: None,
            waiting: None,
            problem: None,
            selected: None,
            top: 0,
            name: field,
            remark: String::new(),
            ending: None,
            scrollbar: Scrollbar::new(true),
            hovered: None,
            pressed: None,
            hovered_row: None,
            result: None,
            rect: Rect::new(0, 0, 0, 0),
            list: Rect::new(0, 0, 0, 0),
        };
        picker.enter(folder);
        // The program was at work on a disk that is not there any more. If it is the
        // folder that cannot be shown, the panel says why, and there is a way up.
        if picker.problem.is_some()
            && let Some(disk) = path::volume_of(&picker.folder).map(String::from)
            && volumes::of(&picker.folder).is_err()
        {
            picker.show_disks(None);
            picker.remark = tf!("The disk {disk} is not there any more.", disk = disk);
        }
        picker
    }

    /// What it is for, in English: [`tr`] has it for the user.
    fn title(&self) -> &'static str {
        title_of(match (self.save, self.folders) {
            (true, _) => Wanted::Name,
            (_, true) => Wanted::Folder,
            _ => Wanted::File,
        })
    }

    fn accept_label(&self) -> &'static str {
        match (self.save, self.folders) {
            (true, _) => tr("Save"),
            (_, true) => tr("Choose"),
            _ => tr("Open"),
        }
    }

    /// Shows another folder.
    fn enter(&mut self, folder: &str) {
        self.folder = path::normalize(path::ROOT, folder);
        if volumes::is_their_folder(&self.folder) {
            self.show_disks(None);
            return;
        }
        self.disks = None;
        self.waiting = None;
        let mut is_cut = false;
        match fs::list_readable(&self.folder) {
            Ok(Listing { mut entries, missing }) => {
                sort_entries(&mut entries);
                volumes::hide_their_folder(&self.folder, &mut entries);
                entries.retain(|entry| entry.is_dir || !self.folders);
                self.entries = entries;
                self.problem = None;
                is_cut = missing.is_some();
            }
            Err(error) => {
                self.entries = Vec::new();
                self.problem = Some(explain(error));
            }
        }
        self.selected = None;
        self.on_accept = false;
        self.top = 0;
        self.remark.clear();
        if is_cut {
            // There is no room to say why as well.
            self.remark = tr("Something in this folder cannot be read and is missing here.").into();
        }
        test_line!("picker", "{} in {}: {} items", self.title(), self.folder, self.entries.len());
    }

    /// Shows the disks of the computer, with the one that is called `select`
    /// selected.
    fn show_disks(&mut self, select: Option<&str>) {
        self.folder = String::from(path::ROOT);
        self.entries = Vec::new();
        self.disks = Some(Vec::new());
        self.problem = Some(tr("Looking at the disks..."));
        self.selected = None;
        self.on_accept = false;
        self.top = 0;
        self.remark.clear();
        let mut asked = Asked::send(|| volumes::list().map_err(fs::error), || {});
        let select = select.map(String::from);
        match asked.answer(AT_ONCE_MS) {
            Some(found) => self.found_disks(found, select.as_deref()),
            None => self.waiting = Some(Waiting::Disks(asked, select)),
        }
    }

    fn found_disks(&mut self, found: Result<Vec<Volume>, FsError>, select: Option<&str>) {
        self.waiting = None;
        self.problem = found.as_ref().err().map(|&error| explain(error));
        let disks = volumes::for_people(found.unwrap_or_default());
        let entry = |disk: &Volume| Metadata { name: disk.title().into(), is_dir: true, size: 0, modified: None };
        self.entries = disks.iter().map(entry).collect();
        // The one the system runs from has no name in a path.
        self.selected = match select {
            Some(name) => disks.iter().position(|disk| !disk.is_root && disk.name.eq_ignore_ascii_case(name)),
            None => disks.iter().position(|disk| disk.is_root),
        };
        let names: Vec<&str> = self.entries.iter().map(|entry| entry.name.as_str()).collect();
        test_line!("picker", "{} in Computer: {}", self.title(), names.join(", "));
        self.disks = Some(disks);
        self.show_selected();
    }

    /// Shows what is on a disk, and opens it first if it is closed.
    fn enter_disk(&mut self, disk: Volume) {
        // On one that is damaged there may still be what is looked for.
        if let Some(path) = disk.path.as_deref().filter(|_| disk.progress.is_none()) {
            self.enter(path);
        } else if disk.can_be_opened() {
            let id = disk.id;
            // An encrypted one stays locked if nobody types the password the system asks for.
            let why = |error| if error == Error::Cancelled { FsError::Locked } else { fs::error(error) };
            let mut asked = Asked::send(move || volumes::open(id).map_err(why), || {});
            match asked.answer(AT_ONCE_MS) {
                Some(opened) => self.opened(&disk, opened),
                None => {
                    self.remark = tf!("Opening {disk}...", disk = disk.title());
                    self.waiting = Some(Waiting::Open(asked, disk));
                }
            }
        } else {
            let why = disk.remark().map(|remark| shown(&remark).to_string()).unwrap_or_default();
            self.remark = tf!("{disk}: {why}.", disk = disk.title(), why = why);
        }
    }

    fn opened(&mut self, disk: &Volume, opened: Result<(), FsError>) {
        self.waiting = None;
        match opened {
            // It is called by its name there, which nobody else can have.
            Ok(()) => self.enter(&path::join(&path::join(path::ROOT, path::VOLUMES), &disk.name)),
            Err(FsError::Locked) => {}
            Err(error) => {
                self.remark = tf!("{disk} could not be opened. {why}", disk = disk.title(), why = explain(error));
            }
        }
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
                self.rect.y + PANEL_INSET + self.head_height() + 8,
                theme::CONTROL_HEIGHT,
                theme::CONTROL_HEIGHT,
            ),
            PickButton::Accept => rects[0],
            PickButton::Cancel => rects[1],
        }
    }

    /// Whether a point is on the field for the name, where there is one.
    fn is_on_name(&self, x: i32, y: i32) -> bool {
        !self.folders && self.name.contains(x, y)
    }

    fn button_at(&self, x: i32, y: i32) -> Option<PickButton> {
        [PickButton::Up, PickButton::Accept, PickButton::Cancel]
            .into_iter()
            .find(|&button| self.button_rect(button).contains(x, y))
    }

    /// The height of what stands above the way to the folder.
    fn head_height(&self) -> i32 {
        if self.words.is_some() { self.lines.len() as i32 * DIALOG_LINE } else { CELL_H as i32 }
    }

    /// The folder that is taken when it is a folder that is chosen: the one the list shows as
    /// selected, or the one that is open.
    fn folder_meant(&self) -> String {
        match self.selected.and_then(|index| self.entries.get(index)) {
            Some(entry) => path::join(&self.folder, &entry.name),
            None => self.folder.clone(),
        }
    }

    fn at_the_top(&self) -> bool {
        self.disks.is_some()
    }

    /// The way to a folder. Here as in the File Explorer the disk of the system is on it
    /// by its name, since there are others next to it.
    fn way(&self, folder: &str) -> String {
        let mut way = way_to(folder);
        if path::volume_of(folder).is_none() {
            way.insert(1, &self.system);
        }
        way.join(" > ")
    }

    /// The way to what the button takes when it is a folder that is chosen. Among the disks
    /// it takes none yet, but shows what is on the one that is selected.
    fn way_meant(&self) -> String {
        if !self.at_the_top() {
            return self.way(&self.folder_meant());
        }
        let disk = self.selected.and_then(|index| self.entries.get(index));
        [tr("Computer")].into_iter().chain(disk.map(|disk| disk.name.as_str())).collect::<Vec<_>>().join(" > ")
    }

    fn go_up(&mut self) {
        if self.at_the_top() {
            return;
        }
        if path::is_a_volume(&self.folder) {
            let disk = path::volume_of(&self.folder).map(String::from);
            self.show_disks(disk.as_deref());
        } else {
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
        self.on_accept = false;
        if !self.entries[index].is_dir {
            let name = self.entries[index].name.clone();
            self.name.set_text(&name);
        }
        // What it waits for it goes on waiting for.
        if self.waiting.is_none() {
            self.remark.clear();
        }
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

    /// Takes this path as the one that was chosen, unless the panel has only just come in front of what
    /// the user was doing.
    fn choose(&mut self, path: String) -> Handled {
        let now_ms = time::uptime_ms();
        if self.words.is_some() && now_ms < self.since_ms + TOO_EARLY_MS {
            self.since_ms = now_ms;
            test_line!("picker", "too early for {path}");
            return Handled::Changed;
        }
        self.result = Some(path);
        Handled::Done
    }

    /// The user is done choosing: opens the folder that is meant, or takes
    /// the file.
    fn accept(&mut self) -> Handled {
        // The disk is not ready yet.
        if self.waiting.is_some() {
            return Handled::Ignored;
        }
        let selected_folder = self.selected.filter(|&index| self.entries[index].is_dir);
        let typed = self.name.text();
        let typed = typed.trim();
        if let Some(disks) = &self.disks {
            // A path says itself where it leads.
            if self.name.is_focused() && typed.starts_with(path::SEPARATOR) {
                return self.take(typed);
            }
            match self.selected.and_then(|index| disks.get(index)) {
                Some(disk) => self.enter_disk(disk.clone()),
                None => self.remark = tr("Choose a disk first.").into(),
            }
            return Handled::Changed;
        }
        // Nothing is given away by a key that comes too late: where it is a folder that is
        // chosen, only the button takes one.
        if self.folders && selected_folder.is_none() {
            self.on_accept = true;
            return Handled::Changed;
        }
        // With the keyboard in the list, a folder there is the one meant.
        if let Some(index) = selected_folder.filter(|_| !self.name.is_focused() || typed.is_empty()) {
            let folder = path::join(&self.folder, &self.entries[index].name);
            self.enter(&folder);
            return Handled::Changed;
        }
        if typed.is_empty() {
            self.remark = if self.save { tr("Type a name for the file first.") } else { tr("Choose a file first.") }.into();
            return Handled::Changed;
        }
        self.take(typed)
    }

    /// Takes the file with this name, or shows the folder that has it.
    fn take(&mut self, typed: &str) -> Handled {
        let mut target = path::normalize(&self.folder, typed);
        if let Some(ending) = self.ending.as_deref()
            && !path::file_name(&target).unwrap_or_default().contains('.')
            && !matches!(fs::metadata(&target), Ok(found) if found.is_dir)
        {
            target.push_str(ending);
        }
        match fs::metadata(&target) {
            Ok(found) if found.is_dir => {
                self.enter(&target);
                self.name.set_text("");
                Handled::Changed
            }
            Ok(_) => self.choose(target),
            Err(FsError::NotFound) if self.save => {
                if matches!(fs::metadata(path::parent(&target)), Ok(folder) if folder.is_dir) {
                    self.choose(target)
                } else {
                    self.remark = tr("There is no such folder.").into();
                    Handled::Changed
                }
            }
            Err(FsError::NotFound) => {
                self.remark = tr("There is no file with this name here.").into();
                Handled::Changed
            }
            Err(error) => {
                self.remark = explain(error).into();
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
            // A folder that cannot be shown is none to choose.
            PickButton::Accept if self.folders && !self.at_the_top() && self.problem.is_some() => Handled::Ignored,
            PickButton::Accept if self.folders && !self.at_the_top() => self.choose(self.folder_meant()),
            PickButton::Accept => self.accept(),
            PickButton::Cancel => {
                self.cancel();
                Handled::Done
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Handled {
        let in_list = self.folders || !self.name.is_focused();
        let rows = self.rows() as isize;
        match key.key {
            Key::Escape => {
                self.cancel();
                return Handled::Done;
            }
            Key::Enter if self.on_accept => return self.press_button(PickButton::Accept),
            Key::Enter => return self.accept(),
            Key::Tab if self.folders => self.on_accept = !self.on_accept,
            Key::Tab => self.name.set_focused(in_list),
            Key::Up if key.modifiers.alt => self.go_up(),
            Key::Up => self.move_selection(-1),
            Key::Down => self.move_selection(1),
            Key::PageUp => self.move_selection(-rows),
            Key::PageDown => self.move_selection(rows),
            Key::Home if in_list => self.select(0),
            Key::End if in_list => self.select(usize::MAX),
            Key::Backspace if in_list => self.go_up(),
            // There is no name to be typed.
            _ if self.folders => return Handled::Ignored,
            _ => {
                // Typing goes to the name, wherever the keyboard was.
                if in_list && key.character.is_some_and(|ch| !ch.is_control()) && !key.modifiers.ctrl {
                    self.name.set_focused(true);
                }
                if !self.name.is_focused() || self.name.key(&key) == Edited::No {
                    return Handled::Ignored;
                }
                if self.waiting.is_none() {
                    self.remark.clear();
                }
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
        if let Some(words) = &self.words {
            self.rect = client;
            self.lines = wrap(words, ((client.w - 2 * PANEL_INSET) / CELL).max(1) as usize);
        }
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

    fn fills(&self) -> bool {
        self.words.is_some()
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        let left = self.rect.x + PANEL_INSET;
        for (index, line) in self.lines.iter().enumerate() {
            painter.text(left, self.rect.y + PANEL_INSET + index as i32 * DIALOG_LINE, line, theme::TEXT);
        }
        if self.words.is_none() {
            painter.bold(left, self.rect.y + PANEL_INSET, tr(self.title()), theme::TEXT);
        }

        // The folder and the way out of it.
        let up = self.button_rect(PickButton::Up);
        let touch = Touch::new(self.hovered == Some(PickButton::Up), self.pressed == Some(PickButton::Up))
            .disabled(self.at_the_top());
        icon_button(painter, up, Icon::Up, touch);
        let picture = if self.at_the_top() { Icon::Computer } else { Icon::Folder };
        painter.icon(picture, icons::SMALL, up.right() + 8, up.y + (up.h - icons::SMALL as i32) / 2, theme::TEXT);
        let way = if self.at_the_top() { tr("Computer").into() } else { self.way(&self.folder) };
        let x = up.right() + 8 + icons::SMALL as i32 + 6;
        painter.text_fitted(x, text_y(up), &way, self.rect.right() - PANEL_INSET - x, theme::TEXT, Weight::Regular);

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
                let is_elsewhere = if self.folders { self.on_accept } else { self.name.is_focused() };
                let color = if is_elsewhere { theme::HOVER } else { theme::SELECTION };
                painter.round(area.inset(1), 4, color);
            } else if self.hovered_row == Some(index) {
                painter.round(area.inset(1), 4, theme::HOVER);
            }
            let disk = self.disks.as_ref().and_then(|disks| disks.get(index));
            let icon = if let Some(disk) = disk {
                if disk.can_be_taken_out() { Icon::Stick } else { Icon::Disk }
            } else if entry.is_dir {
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
            // Why a disk may not be the one to choose.
            if let Some(remark) = disk.and_then(Volume::remark) {
                let x = x + font::text_width(&entry.name) + 2 * CELL;
                let words = shown(&remark).to_string();
                painter.text_fitted(x, text_y(area), &words, area.right() - 8 - x, theme::TEXT_MUTED, Weight::Regular);
            }
        }
        if self.entries.is_empty() {
            let nothing = if self.folders { tr("There is no other folder in this one.") } else { tr("This folder is empty.") };
            let words = self.problem.unwrap_or(nothing);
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
        if self.folders {
            // What the button takes.
            let label = tr("Folder");
            painter.text(left, text_y(name), label, theme::TEXT_MUTED);
            let x = left + font::text_width(label) + 10;
            painter.text_fitted(x, text_y(name), &self.way_meant(), name.right() - x, theme::TEXT, Weight::Regular);
        } else {
            painter.text(left, text_y(name), tr("Name"), theme::TEXT_MUTED);
            self.name.paint(painter);
        }
        let accept = self.button_rect(PickButton::Accept);
        if !self.remark.is_empty() {
            // Beside the buttons there is room for two lines.
            let room = accept.x - 10 - left;
            let mut lines = wrap(&self.remark, (room / CELL).max(1) as usize);
            if lines.len() > 2 {
                let rest = lines.split_off(1).join(" ");
                lines.push(rest);
            }
            let first = text_y(accept) - (lines.len() as i32 - 1) * CELL_H as i32 / 2;
            // That something takes a while is no mistake.
            let color = if self.waiting.is_some() { theme::TEXT_MUTED } else { theme::DANGER };
            for (index, line) in lines.iter().enumerate() {
                let y = first + index as i32 * CELL_H as i32;
                painter.text_fitted(left, y, line, room, color, Weight::Regular);
            }
        }
        for (which, label, look) in [
            (PickButton::Accept, self.accept_label(), Look::Primary),
            (PickButton::Cancel, tr("Cancel"), Look::Plain),
        ] {
            let touch = Touch::new(self.hovered == Some(which), self.pressed == Some(which))
                .focused(self.on_accept && which == PickButton::Accept);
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
                window.set_cursor(if self.is_on_name(x, y) { Cursor::Text } else { Cursor::Arrow });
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
                if self.is_on_name(x, y) {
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
                if self.is_on_name(x, y) {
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

    fn looks_every(&self) -> Option<u64> {
        self.waiting.is_some().then_some(LOOK_MS)
    }

    fn look(&mut self) -> Handled {
        match self.waiting.take() {
            Some(Waiting::Disks(mut asked, select)) => match asked.answer(0) {
                Some(found) => self.found_disks(found, select.as_deref()),
                None => {
                    self.waiting = Some(Waiting::Disks(asked, select));
                    return Handled::Ignored;
                }
            },
            Some(Waiting::Open(mut asked, disk)) => match asked.answer(0) {
                Some(opened) => self.opened(&disk, opened),
                None => {
                    self.waiting = Some(Waiting::Open(asked, disk));
                    return Handled::Ignored;
                }
            },
            None => return Handled::Ignored,
        }
        Handled::Changed
    }
}

/// What a panel is for in which this is chosen, in English.
fn title_of(wanted: Wanted) -> &'static str {
    match wanted {
        Wanted::File => t!("Open"),
        Wanted::Name => t!("Save as"),
        Wanted::Folder => t!("Choose a folder"),
    }
}

/// The names on the way to a folder as people read it, from the top: the
/// computer, the volume if it is not the one of the system, and the folders.
/// The folder the volumes are in is none of them.
pub fn way_to(folder: &str) -> Vec<&str> {
    let above = usize::from(path::volume_of(folder).is_some());
    let mut way = alloc::vec![tr("Computer")];
    way.extend(path::components(folder).skip(above));
    way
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
///
/// A program that is not of the system may use this file from then on, and none that
/// has another name: it writes to the path that it gets, as it is. A name without an ending has the
/// one of the `name` that was offered.
pub fn pick_file(
    window: &Window,
    behind: &mut dyn FnMut(&mut Canvas<'_>),
    save: bool,
    folder: &str,
    name: &str,
) -> Option<String> {
    choose(window, behind, if save { Wanted::Name } else { Wanted::File }, folder, name)
}

/// Lets the user choose a folder. The panel starts in `folder`. Returns the full path of the one that
/// was chosen, or `None`. A program that is not of the system may use it with all that is in it from then
/// on.
pub fn pick_folder(window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>), folder: &str) -> Option<String> {
    choose(window, behind, Wanted::Folder, folder, "")
}

fn choose(
    window: &Window,
    behind: &mut dyn FnMut(&mut Canvas<'_>),
    wanted: Wanted,
    folder: &str,
    name: &str,
) -> Option<String> {
    if !env::is_system() {
        return choose_in_front(window, behind, wanted, folder, name);
    }
    let mut picker = FilePicker::new(wanted, folder, name);
    run_panel(window, behind, &mut picker, false);
    test_line!("picker", "chose {}", picker.result.as_deref().unwrap_or("nothing"));
    picker.result
}

/// Has the system show the panel in front of the window, and waits for what the user chooses there. The window
/// goes on showing what is `behind`.
fn choose_in_front(
    window: &Window,
    behind: &mut dyn FnMut(&mut Canvas<'_>),
    wanted: Wanted,
    folder: &str,
    name: &str,
) -> Option<String> {
    let panel = match pick::begin(wanted, window.id(), folder, name) {
        Ok(panel) => panel,
        Err(error) => {
            // The user has asked for it, and would wonder why nothing happens.
            let text = tf!("The panel for choosing a file cannot be shown: {why}.", why = process::describe(error));
            Dialog::message(tr(title_of(wanted)), &text).warning().run(window, behind);
            return None;
        }
    };
    window.set_cursor(Cursor::Arrow);
    // It writes the path, and then it ends.
    let mut path = Vec::new();
    let mut piece = [0; 256];
    let mut for_later = Vec::new();
    let mut redraw = true;
    loop {
        if redraw {
            window.draw(|canvas| {
                behind(canvas);
                let bounds = canvas.bounds();
                dim(&mut Painter::new(canvas), bounds);
                bounds
            });
        }
        // First this, each time: there are programs with whose window something happens all the time.
        match panel.read_output(&mut piece, 0) {
            Ok(Some(count)) => path.extend_from_slice(&piece[..count]),
            Ok(None) | Err(_) => break,
        }
        redraw = match window.next_event_timeout(LOOK_MS) {
            None => false,
            // The program deals with that, and the panel is in its way.
            Some(event @ (WindowEvent::Close | WindowEvent::CloseRequest)) => {
                for_later.push(event);
                path.clear();
                let _ = panel.kill();
                break;
            }
            Some(event @ (WindowEvent::Posted(_) | WindowEvent::Again)) => {
                for_later.push(event);
                false
            }
            Some(event) => event == WindowEvent::Resized,
        };
    }
    let _ = panel.wait();
    hand_back(window, for_later);
    String::from_utf8(path).ok().filter(|path| !path.is_empty())
}

/// The panel in a window that has nothing else in it, for the program of the system that shows it for
/// other programs.
pub struct ChooserPanel {
    picker: FilePicker,
}

impl ChooserPanel {
    /// One for the program that is called `program`, as its file says it.
    pub fn new(program: &str, wanted: Wanted, folder: &str, name: &str) -> Self {
        let mut picker = FilePicker::new(wanted, folder, name);
        let program = tr_name(program);
        let program = match program.char_indices().nth(MOST_NAME) {
            Some((cut, _)) => format!("{}...", &program[..cut]),
            None => String::from(program),
        };
        picker.words = Some(match wanted {
            Wanted::File | Wanted::Name => {
                tf!("{program} may use the file that you choose here, until it ends.", program = program)
            }
            Wanted::Folder => tf!(
                "{program} may use the folder that you choose here, with all that is in it, until it ends.",
                program = program
            ),
        });
        picker.ending = match name.rfind('.') {
            Some(dot) if dot > 0 && wanted == Wanted::Name => Some(String::from(&name[dot..])),
            _ => None,
        };
        Self { picker }
    }

    /// What the panel is for, in the language in use.
    pub fn title(&self) -> &'static str {
        tr(self.picker.title())
    }

    /// Lets the user choose. Returns the full path of what was chosen, or `None` if he thought better of it.
    pub fn run(&mut self, window: &Window) -> Option<String> {
        self.picker.result = None;
        self.picker.since_ms = time::uptime_ms();
        run_panel(window, &mut |_| {}, &mut self.picker, false);
        test_line!("picker", "chose {}", self.picker.result.as_deref().unwrap_or("nothing"));
        self.picker.result.clone()
    }

    /// Says why what was chosen cannot be the one, for the next time the panel is shown.
    pub fn refuse(&mut self, why: FsError) {
        self.picker.remark = explain(why).into();
    }
}
