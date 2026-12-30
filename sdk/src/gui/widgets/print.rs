//! The panels of printing: what is to be printed, and how far it is.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_gfx::controls::button_rects;
use duffos_lang::{shown, tf, tr};

use super::chooser::CHOICE_ROW;
use super::dialog::DIALOG_LINE;
use super::{
    CELL, Dialog, Edited, Handled, Look, MENU_ANSWER, PANEL_INSET, PANEL_MARGIN, Panel, Scrollbar, TICK_BOX, TICK_LINE, TextField,
    Touch, button, explain, option_ring, pick_file, run_panel, tick_box,
};
use crate::files::{self as fs, path};
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_H, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::keyboard::{Key, KeyEvent};
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::print::{AS_PDF, Lookout, Order, PROGRESS, Paper, Printer, Printers, Progress, Unfinished, printers};
use crate::{env, test_line};

/// Width of the panel that asks, where the window is wide enough for it.
const PRINT_WIDTH: i32 = 460;
/// Blank space beside it, at least. It is less than other panels leave, because the
/// smallest window of a program has hardly room for what is asked here.
const PRINT_MARGIN: i32 = 4;
/// Height of what is asked, between the title and the line that says what comes of it.
const PRINT_BODY: i32 = 114;
/// The printers that the list has room for.
const PRINTERS_IN_VIEW: usize = ((PRINT_BODY - 2) / CHOICE_ROW) as usize;
/// Height of the line about copies, sides and colours, with the blank space above it.
const WISHES: i32 = 10 + theme::CONTROL_HEIGHT;
/// The most copies there are to choose.
const MOST_COPIES: u8 = 99;
/// Width of the fields for the numbers of pages: four digits and the caret.
const NUMBER_WIDTH: i32 = 5 * CELL + 8;
/// Blank space between two things on a line.
const GAP: i32 = 6;
/// The first of the items that stand for the kinds of paper.
const MENU_PAPER: u16 = MENU_ANSWER + 0x10;

/// The parts of the panel the keyboard can be on, in the order of the Tab key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Printers,
    All,
    Some,
    From,
    To,
    Paper,
    Copies,
    BothSides,
    Colour,
    Print,
    Cancel,
}

impl Part {
    const ALL: [Part; 11] = [
        Part::Printers,
        Part::All,
        Part::Some,
        Part::From,
        Part::To,
        Part::Paper,
        Part::Copies,
        Part::BothSides,
        Part::Colour,
        Part::Print,
        Part::Cancel,
    ];
}

/// The panel that asks where a document is to be printed, on which paper, and which of
/// its pages; and what is to be asked of a printer, as far as it can do it.
pub struct PrintPanel<'a> {
    name: String,
    /// How many pages the document has on a kind of paper.
    pages_on: &'a dyn Fn(Paper) -> u32,
    /// Where a file is saved first.
    folder: String,
    printers: Vec<Printer>,
    lookout: Lookout,
    selected: usize,
    /// The user has chosen the printer, and not the settings.
    is_chosen: bool,
    /// The first printer that is in view.
    top: usize,
    scrollbar: Scrollbar,
    paper: Paper,
    /// How many pages there are on it.
    pages: u32,
    /// Only some of them are wanted: those from the number in one field to that in the
    /// other.
    some: bool,
    from: TextField,
    to: TextField,
    copies: TextField,
    both_sides: bool,
    colour: bool,
    focus: Part,
    hovered: Option<Part>,
    hovered_row: Option<usize>,
    /// The pointer is over the scroll bar.
    over_bar: bool,
    pressed: Option<Part>,
    rect: Rect,
    accepted: bool,
}

impl<'a> PrintPanel<'a> {
    /// For a document that is called `name`. `pages_on` says how many pages it has on a
    /// kind of paper, and `folder` is where the panel for a file begins.
    pub fn new(name: &str, pages_on: &'a dyn Fn(Paper) -> u32, folder: &str) -> Self {
        let Printers { printers, default, paper } = printers();
        let pages = pages_on(paper);
        let field = |page: u32| {
            let mut field = TextField::new("");
            field.set_text(&alloc::format!("{page}"));
            field
        };
        let selected = printers.iter().position(|printer| printer.number == default).unwrap_or(0);
        Self {
            name: String::from(name),
            pages_on,
            folder: String::from(folder),
            selected,
            // Whoever prints without a look at the list sees at least where it goes.
            top: (selected + 1).saturating_sub(PRINTERS_IN_VIEW),
            is_chosen: false,
            scrollbar: Scrollbar::new(true),
            printers,
            lookout: Lookout::new(),
            paper,
            pages,
            some: false,
            from: field(1),
            to: field(pages),
            copies: field(1),
            both_sides: false,
            colour: true,
            focus: Part::Print,
            hovered: None,
            hovered_row: None,
            over_bar: false,
            pressed: None,
            rect: Rect::new(0, 0, 0, 0),
            accepted: false,
        }
    }

    /// Names the page the user is looking at, for when only some are wanted.
    pub fn at_page(mut self, page: u32) -> Self {
        let page = alloc::format!("{page}");
        self.from.set_text(&page);
        self.to.set_text(&page);
        self
    }

    /// Asks the user, and for the name of the file as well if one is written. `None` if
    /// the user thought better of it.
    pub fn run(&mut self, window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>)) -> Option<Order> {
        // A new printer is asked at once who it is, and the panel shows meanwhile what is known.
        self.lookout.look();
        loop {
            self.accepted = false;
            let names: Vec<&str> = self.printers.iter().map(|printer| printer.name.as_str()).collect();
            test_line!("print", "asked for \"{}\" [{}]", self.name, names.join(" | "));
            self.tell();
            run_panel(window, behind, self, false);
            let pages = self.wanted().filter(|_| self.accepted);
            let Some(pages) = pages else {
                test_line!("print", "not wanted");
                return None;
            };
            let printer = self.printer().clone();
            let mut order = Order {
                document: self.name.clone(),
                file: String::new(),
                paper: self.paper,
                pages,
                copies: self.copies().filter(|_| self.is_there(Part::Copies)).unwrap_or(1),
                both_sides: self.both_sides && self.is_there(Part::BothSides),
                colour: self.colour || !self.is_there(Part::Colour),
                printer,
            };
            // Whoever does not choose a file is back here, where everything is as it was
            // left.
            if !order.is_file() {
                return Some(order);
            }
            if let Some(file) = self.ask_for_file(window, behind) {
                order.file = file;
                return Some(order);
            }
        }
    }

    /// Asks what the file is to be called.
    fn ask_for_file(&mut self, window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>)) -> Option<String> {
        // "notes.txt" becomes "notes.pdf".
        let stem = match self.name.rfind('.') {
            Some(dot) if dot > 0 => &self.name[..dot],
            _ => &self.name,
        };
        let mut name = alloc::format!("{stem}.pdf");
        loop {
            let mut file = pick_file(window, behind, true, &self.folder, &name)?;
            if !file.to_ascii_lowercase().ends_with(".pdf") {
                file.push_str(".pdf");
                // The user has not chosen that one, so a program that is not of the system may not have it. He is
                // asked again, with this name.
                if !env::is_system() {
                    name = String::from(path::file_name(&file).unwrap_or_default());
                    self.folder = String::from(path::parent(&file));
                    continue;
                }
            }
            self.folder = String::from(path::parent(&file));
            name = String::from(path::file_name(&file).unwrap_or_default());
            if fs::metadata(&file).is_err() {
                return Some(file);
            }
            let text = tf!("There is already a file called {name} here. Do you want to replace it?", name = name);
            let mut dialog = Dialog::confirm(tr("Replace the file?"), &text, &[tr("Replace"), tr("Cancel")]).warning();
            if dialog.run(window, behind) == 0 {
                return Some(file);
            }
        }
    }

    /// The pages that are wanted, if there are such.
    fn wanted(&self) -> Option<core::ops::RangeInclusive<u32>> {
        if !self.some {
            return Some(1..=self.pages);
        }
        let number = |field: &TextField| field.text().trim().parse::<u32>().ok();
        let (from, to) = (number(&self.from)?, number(&self.to)?);
        (1 <= from && from <= to && to <= self.pages).then_some(from..=to)
    }

    fn printer(&self) -> &Printer {
        &self.printers[self.selected]
    }

    /// Whether a part has a meaning for the printer that is chosen.
    fn is_there(&self, part: Part) -> bool {
        match part {
            Part::Copies => self.printer().number != AS_PDF,
            Part::BothSides => self.printer().both_sides,
            Part::Colour => self.printer().number != AS_PDF && self.printer().colour,
            _ => true,
        }
    }

    fn parts(&self) -> impl Iterator<Item = Part> {
        Part::ALL.into_iter().filter(|&part| self.is_there(part))
    }

    /// How many copies are wanted, if that is a number of copies.
    fn copies(&self) -> Option<u8> {
        self.copies.text().trim().parse().ok().filter(|copies| (1..=MOST_COPIES).contains(copies))
    }

    /// Whether it can be printed as it is wanted.
    fn is_possible(&self) -> bool {
        self.wanted().is_some() && (self.copies().is_some() || !self.is_there(Part::Copies))
    }

    /// Says what would be printed now.
    fn tell(&self) {
        let Some(pages) = self.wanted() else {
            test_line!("print", "no such pages");
            return;
        };
        let mut how = String::new();
        if self.is_there(Part::Copies) {
            how = match self.copies() {
                Some(copies) => alloc::format!(", {copies} copies"),
                None => String::from(", no such copies"),
            };
            how.push_str(if self.both_sides && self.is_there(Part::BothSides) { ", both sides" } else { "" });
            how.push_str(if self.colour && self.is_there(Part::Colour) { ", in colour" } else { "" });
            how.push_str(&alloc::format!(", with {}", self.printer().name));
        }
        test_line!("print", "pages {} to {} on {}{how}", pages.start(), pages.end(), self.paper.name());
    }

    /// The line that says it to the user.
    fn summary(&self) -> String {
        let pages = match self.wanted() {
            Some(pages) if pages.start() == pages.end() => tf!("1 page on {paper}", paper = self.paper.name()),
            Some(pages) => {
                tf!("{count} pages on {paper}", count = pages.end() + 1 - pages.start(), paper = self.paper.name())
            }
            None => return tf!("The document has pages 1 to {count}.", count = self.pages),
        };
        match self.copies() {
            _ if !self.is_there(Part::Copies) => pages,
            Some(1) => pages,
            Some(copies) => tf!("{pages}, {copies} copies", pages = pages, copies = copies),
            None => tf!("There can be 1 to {most} copies.", most = MOST_COPIES),
        }
    }

    /// There may be other printers than before. Whether there are.
    fn renew(&mut self) -> bool {
        let Printers { printers, default, .. } = printers();
        if printers == self.printers {
            return false;
        }
        // The one that was chosen stays so if it is there still, and the standard one is chosen as
        // soon as it is there if the user has not said anything else.
        let number = if self.is_chosen { self.printer().number } else { default };
        self.printers = printers;
        let row = |wanted| self.printers.iter().position(|printer| printer.number == wanted);
        let is_there = row(number).is_some();
        self.selected = row(number).or_else(|| row(default)).unwrap_or(0);
        self.is_chosen &= is_there;
        self.hovered_row = None;
        self.top = (self.selected + 1).saturating_sub(PRINTERS_IN_VIEW);
        if !self.is_there(self.focus) {
            self.set_focus(Part::Print);
        }
        let names: Vec<&str> = self.printers.iter().map(|printer| printer.name.as_str()).collect();
        test_line!("print", "now there are [{}]", names.join(" | "));
        self.tell();
        true
    }

    /// Chooses another printer, and brings it into view.
    fn select(&mut self, row: usize) {
        self.is_chosen = true;
        if row != self.selected {
            self.selected = row;
            self.tell();
        }
        self.top = self.top.clamp((row + 1).saturating_sub(PRINTERS_IN_VIEW), row);
    }

    fn choose_paper(&mut self, paper: Paper) {
        if paper == self.paper {
            return;
        }
        // Whoever wanted the document to its end still does.
        let to_the_end = self.to.text() == alloc::format!("{}", self.pages);
        self.paper = paper;
        self.pages = (self.pages_on)(paper);
        if to_the_end {
            self.to.set_text(&alloc::format!("{}", self.pages));
        }
        self.tell();
    }

    // --- Where things are --------------------------------------------------

    fn body_top(&self) -> i32 {
        self.rect.y + PANEL_INSET + CELL_H as i32 + 12
    }

    /// The words between the two fields, and how wide everything on their line is.
    fn some_words() -> (&'static str, &'static str, i32) {
        let (from, to) = (tr("From|page"), tr("to|page"));
        let words = font::text_width(from) + font::text_width(to);
        (from, to, TICK_BOX + 8 + words + 3 * GAP + 2 * NUMBER_WIDTH)
    }

    /// Where the right half begins: what is asked about the pages.
    fn right_half(&self) -> i32 {
        self.rect.right() - PANEL_INSET - Self::some_words().2
    }

    fn list(&self) -> Rect {
        let left = self.rect.x + PANEL_INSET;
        Rect::new(left, self.body_top(), self.right_half() - 16 - left, PRINT_BODY)
    }

    /// The printers that are in view.
    fn rows(&self) -> core::ops::Range<usize> {
        self.top..(self.top + PRINTERS_IN_VIEW).min(self.printers.len())
    }

    /// Where a printer is that is in view.
    fn row_rect(&self, row: usize) -> Rect {
        let list = self.list();
        let bar = if self.scrollbar.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(list.x + 1, list.y + 1 + (row - self.top) as i32 * CHOICE_ROW, list.w - 2 - bar, CHOICE_ROW)
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        self.rows().find(|&row| self.row_rect(row).contains(x, y))
    }

    /// Whether there is a line about what only a printer can do: as soon as there is a printer, so
    /// that nothing moves when another one is chosen.
    fn has_wishes(&self) -> bool {
        self.printers.len() > 1
    }

    /// Copies, sides and colours, one beside the other.
    fn wish_rect(&self, part: Part) -> Rect {
        let y = self.body_top() + PRINT_BODY + WISHES - theme::CONTROL_HEIGHT;
        let field = Rect::new(
            self.rect.x + PANEL_INSET + font::text_width(tr("Copies")) + 2 * GAP,
            y,
            NUMBER_WIDTH,
            theme::CONTROL_HEIGHT,
        );
        let tick = |x: i32, words: &str| {
            Rect::new(x, y + (theme::CONTROL_HEIGHT - TICK_LINE) / 2, TICK_BOX + 8 + font::text_width(words), TICK_LINE)
        };
        let both_sides = tick(field.right() + 3 * GAP, tr("Both sides"));
        match part {
            Part::BothSides => both_sides,
            Part::Colour if self.is_there(Part::BothSides) => tick(both_sides.right() + 3 * GAP, tr("In colour")),
            Part::Colour => tick(both_sides.x, tr("In colour")),
            _ => field,
        }
    }

    /// The line with the choice of all pages, and the one with the choice of some.
    fn option_rect(&self, some: bool) -> Rect {
        let x = self.right_half();
        let y = self.body_top() + 22;
        if some {
            Rect::new(x, y + 24, TICK_BOX + 8 + font::text_width(Self::some_words().0), theme::CONTROL_HEIGHT)
        } else {
            Rect::new(x, y, TICK_BOX + 8 + font::text_width(tr("All|pages")), TICK_LINE)
        }
    }

    fn field_rects(&self) -> (Rect, Rect) {
        let line = self.option_rect(true);
        let from = Rect::new(line.right() + GAP, line.y, NUMBER_WIDTH, theme::CONTROL_HEIGHT);
        let to = from.right() + GAP + font::text_width(Self::some_words().1) + GAP;
        (from, Rect::new(to, line.y, NUMBER_WIDTH, theme::CONTROL_HEIGHT))
    }

    fn paper_rect(&self) -> Rect {
        let y = self.body_top() + PRINT_BODY - theme::CONTROL_HEIGHT;
        let x = self.right_half() + font::text_width(tr("Paper")) + 2 * GAP;
        Rect::new(x, y, self.rect.right() - PANEL_INSET - x, theme::CONTROL_HEIGHT)
    }

    fn part_rect(&self, part: Part) -> Rect {
        match part {
            Part::Printers => self.list(),
            Part::All => self.option_rect(false),
            Part::Some => self.option_rect(true),
            Part::From => self.field_rects().0,
            Part::To => self.field_rects().1,
            Part::Paper => self.paper_rect(),
            Part::Copies | Part::BothSides | Part::Colour => self.wish_rect(part),
            Part::Print | Part::Cancel => {
                let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
                let rects = button_rects(&[tr("Print"), tr("Cancel")], self.rect.right() - PANEL_INSET, y);
                rects[usize::from(part == Part::Cancel)]
            }
        }
    }

    fn part_at(&self, x: i32, y: i32) -> Option<Part> {
        self.parts().find(|&part| self.part_rect(part).contains(x, y))
    }

    // --- What the user does ------------------------------------------------

    fn field(&mut self, part: Part) -> Option<&mut TextField> {
        match part {
            Part::From => Some(&mut self.from),
            Part::To => Some(&mut self.to),
            Part::Copies => Some(&mut self.copies),
            _ => None,
        }
    }

    fn set_focus(&mut self, focus: Part) {
        self.focus = focus;
        self.from.set_focused(focus == Part::From);
        self.to.set_focused(focus == Part::To);
        self.copies.set_focused(focus == Part::Copies);
    }

    fn step_focus(&mut self, forward: bool) {
        let parts: Vec<Part> = self.parts().collect();
        let at = parts.iter().position(|&part| part == self.focus).unwrap_or(0);
        let next = if forward { at + 1 } else { at + parts.len() - 1 } % parts.len();
        self.set_focus(parts[next]);
        if let Some(field) = self.field(parts[next]) {
            field.select_all();
        }
    }

    fn choose_some(&mut self, some: bool) {
        if self.some != some {
            self.some = some;
            self.tell();
        }
    }

    /// Goes to the next kind of paper, or to the one before.
    fn step_paper(&mut self, forward: bool) {
        let at = Paper::ALL.iter().position(|&paper| paper == self.paper).unwrap_or(0);
        let next = if forward { (at + 1).min(Paper::ALL.len() - 1) } else { at.saturating_sub(1) };
        self.choose_paper(Paper::ALL[next]);
    }

    fn open_papers(&self, window: &Window) {
        let area = self.paper_rect();
        let item = |(place, paper): (usize, Paper)| {
            let item = MenuItem::new(MENU_PAPER + place as u16, paper.name());
            if paper == self.paper { item.icon(Icon::Check) } else { item }
        };
        window.popup_menu(area.x, area.bottom(), Paper::ALL.into_iter().enumerate().map(item).collect());
    }

    /// Does what a part does when it is pressed.
    fn act(&mut self, part: Part, window: &Window) -> Handled {
        match part {
            Part::All => self.choose_some(false),
            Part::Some => {
                self.choose_some(true);
                self.set_focus(Part::From);
                self.from.select_all();
            }
            Part::Paper => self.open_papers(window),
            Part::BothSides => {
                self.both_sides = !self.both_sides;
                self.tell();
            }
            Part::Colour => {
                self.colour = !self.colour;
                self.tell();
            }
            Part::Print if !self.is_possible() => return Handled::Ignored,
            Part::Print => {
                self.accepted = true;
                return Handled::Done;
            }
            Part::Cancel => {
                self.cancel();
                return Handled::Done;
            }
            Part::Printers | Part::From | Part::To | Part::Copies => return Handled::Ignored,
        }
        Handled::Changed
    }

    /// Something was done to the field with the keyboard.
    fn edited(&mut self, edited: Edited) -> Handled {
        match edited {
            Edited::No => return Handled::Ignored,
            Edited::Text => {
                // Whoever names pages wants those.
                self.some |= matches!(self.focus, Part::From | Part::To);
                self.tell();
            }
            _ => {}
        }
        Handled::Changed
    }

    fn key(&mut self, key: KeyEvent, window: &Window) -> Handled {
        let focus = self.focus;
        match key.key {
            Key::Escape => return self.act(Part::Cancel, window),
            Key::Enter if matches!(focus, Part::Cancel | Part::Paper) => return self.act(focus, window),
            Key::Enter => return self.act(Part::Print, window),
            Key::Tab => self.step_focus(!key.modifiers.shift),
            _ if matches!(focus, Part::From | Part::To | Part::Copies) => {
                // Only digits make a number.
                if matches!(key.key, Key::Character(ch) if !ch.is_ascii_digit() && !key.modifiers.ctrl) {
                    return Handled::Ignored;
                }
                let edited = self.field(focus).map_or(Edited::No, |field| field.key(&key));
                return self.edited(edited);
            }
            Key::Character(' ') => return self.act(focus, window),
            Key::Up | Key::Down => {
                let down = key.key == Key::Down;
                match focus {
                    Part::All | Part::Some => {
                        self.choose_some(down);
                        self.set_focus(if down { Part::Some } else { Part::All });
                    }
                    Part::Paper => self.step_paper(down),
                    Part::Printers if down => self.select((self.selected + 1).min(self.printers.len() - 1)),
                    Part::Printers => self.select(self.selected.saturating_sub(1)),
                    _ => return Handled::Ignored,
                }
            }
            Key::Home if focus == Part::Printers => self.select(0),
            Key::End if focus == Part::Printers => self.select(self.printers.len() - 1),
            Key::PageUp if focus == Part::Printers => self.select(self.selected.saturating_sub(PRINTERS_IN_VIEW)),
            Key::PageDown if focus == Part::Printers => {
                self.select((self.selected + PRINTERS_IN_VIEW).min(self.printers.len() - 1));
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn mouse_down(&mut self, window: &Window, (x, y): (i32, i32), clicks: u8, extend: bool) -> Handled {
        if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
            if let Some(top) = self.scrollbar.press(x, y) {
                self.top = top;
            }
            return Handled::Changed;
        }
        if let Some(row) = self.row_at(x, y) {
            self.select(row);
            self.set_focus(Part::Printers);
            return if clicks == 2 { self.act(Part::Print, window) } else { Handled::Changed };
        }
        let Some(part) = self.part_at(x, y) else {
            return Handled::Ignored;
        };
        self.set_focus(part);
        if let Some(field) = self.field(part) {
            field.press(x, clicks, extend);
        } else {
            self.pressed = Some(part);
            self.hovered = Some(part);
        }
        Handled::Changed
    }
}

impl Panel for PrintPanel<'_> {
    fn place(&mut self, client: Rect) {
        let width = (client.w - 2 * PRINT_MARGIN).min(PRINT_WIDTH);
        let above = PANEL_INSET + CELL_H as i32 + 12;
        let below = 12 + CELL_H as i32 + 16 + theme::CONTROL_HEIGHT + PANEL_INSET - 2;
        let height = above + PRINT_BODY + if self.has_wishes() { WISHES } else { 0 } + below;
        self.rect = Rect::new(
            client.x + (client.w - width) / 2,
            (client.y + (client.h - height) / 2).max(client.y + PRINT_MARGIN),
            width,
            height,
        );
        let (from, to) = self.field_rects();
        self.from.place(from);
        self.to.place(to);
        self.copies.place(self.wish_rect(Part::Copies));
        let list = self.list();
        self.top = self.top.min(self.printers.len().saturating_sub(PRINTERS_IN_VIEW));
        let track = Rect::new(list.right() - 1 - theme::SCROLLBAR, list.y + 1, theme::SCROLLBAR, list.h - 2);
        self.scrollbar.set(track, self.printers.len(), PRINTERS_IN_VIEW, self.top);
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        let (left, right) = (self.rect.x + PANEL_INSET, self.rect.right() - PANEL_INSET);
        let title = tf!("Print {name}", name = self.name);
        painter.text_fitted(left, self.rect.y + PANEL_INSET, &title, right - left, theme::TEXT, Weight::Bold);

        // The printers.
        let line = if self.focus == Part::Printers { theme::ACCENT_MARK } else { theme::BORDER };
        painter.panel(self.list(), theme::RADIUS_CONTROL, theme::SURFACE, line);
        for row in self.rows() {
            let (printer, area) = (&self.printers[row], self.row_rect(row));
            if self.selected == row {
                painter.round(area.inset(1), 4, theme::SELECTION);
            } else if self.hovered_row == Some(row) {
                painter.round(area.inset(1), 4, theme::HOVER);
            }
            let icon = if printer.number == AS_PDF { Icon::PdfFile } else { Icon::Printer };
            painter.icon(icon, icons::LARGE, area.x + 6, area.y + (area.h - icons::LARGE as i32) / 2, theme::TEXT);
            let x = area.x + 6 + icons::LARGE as i32 + 7;
            painter.text_fitted(x, text_y(area), &printer.name, area.right() - 6 - x, theme::TEXT, Weight::Regular);
        }

        if self.scrollbar.needed() {
            self.scrollbar.paint(painter, self.over_bar);
        }

        // The pages.
        let half = self.right_half();
        painter.text(half, self.body_top(), tr("Pages|heading"), theme::TEXT_MUTED);
        let (from, to, _) = Self::some_words();
        for (part, words, chosen) in [(Part::All, tr("All|pages"), !self.some), (Part::Some, from, self.some)] {
            let touch = Touch::new(self.hovered == Some(part), false).focused(self.focus == part);
            option_ring(painter, self.part_rect(part), right, words, chosen, touch);
        }
        let (from, _) = self.field_rects();
        painter.text(from.right() + GAP, text_y(from), to, theme::TEXT);
        self.from.paint(painter);
        self.to.paint(painter);

        // The paper: a button that opens a menu.
        let area = self.paper_rect();
        painter.text(half, text_y(area), tr("Paper"), theme::TEXT_MUTED);
        let touch = Touch::new(self.hovered == Some(Part::Paper), self.pressed == Some(Part::Paper));
        button(painter, area, self.paper.name(), Look::Plain, touch.focused(self.focus == Part::Paper));
        let side = icons::SMALL as i32;
        painter.icon(Icon::ChevronDown, icons::SMALL, area.right() - side - 6, area.y + (area.h - side) / 2, theme::TEXT);

        // What a printer can do.
        if self.is_there(Part::Copies) {
            painter.text(left, text_y(self.wish_rect(Part::Copies)), tr("Copies"), theme::TEXT_MUTED);
            self.copies.paint(painter);
        }
        for (part, words, ticked) in [(Part::BothSides, tr("Both sides"), self.both_sides), (Part::Colour, tr("In colour"), self.colour)] {
            if self.is_there(part) {
                tick_box(painter, self.wish_rect(part), right, words, ticked, self.hovered == Some(part), self.focus == part);
            }
        }

        // What comes of it, and the buttons.
        let y = self.body_top() + PRINT_BODY + if self.has_wishes() { WISHES } else { 0 } + 12;
        let color = if self.is_possible() { theme::TEXT } else { theme::DANGER };
        painter.text_fitted(left, y, &self.summary(), right - left, color, Weight::Regular);
        for (part, label, look) in
            [(Part::Print, tr("Print"), Look::Primary), (Part::Cancel, tr("Cancel"), Look::Plain)]
        {
            let touch = Touch::new(self.hovered == Some(part), self.pressed == Some(part))
                .disabled(part == Part::Print && !self.is_possible())
                .focused(self.focus == part);
            button(painter, self.part_rect(part), label, look, touch);
        }
    }

    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled {
        match event {
            WindowEvent::Key(key) if key.pressed => return self.key(key, window),
            WindowEvent::MouseMove { x, y } => {
                if self.scrollbar.dragging() {
                    self.top = self.scrollbar.drag(x, y).unwrap_or(self.top);
                    return Handled::Changed;
                }
                let part = self.part_at(x, y);
                let in_field = matches!(part, Some(Part::From | Part::To | Part::Copies));
                window.set_cursor(if in_field { Cursor::Text } else { Cursor::Arrow });
                let focus = self.focus;
                if let Some(field) = self.field(focus).filter(|field| field.is_selecting()) {
                    field.drag(x);
                    return Handled::Changed;
                }
                let row = self.row_at(x, y);
                let over_bar = self.scrollbar.needed() && self.scrollbar.contains(x, y);
                if (part, row, over_bar) == (self.hovered, self.hovered_row, self.over_bar) {
                    return Handled::Ignored;
                }
                self.hovered = part;
                self.hovered_row = row;
                self.over_bar = over_bar;
            }
            WindowEvent::MouseLeave => {
                self.hovered = None;
                self.hovered_row = None;
                self.over_bar = false;
            }
            WindowEvent::Wheel { x, y, delta } if self.list().contains(x, y) => {
                let last = self.printers.len().saturating_sub(PRINTERS_IN_VIEW);
                self.top = self.top.saturating_add_signed(delta as isize).min(last);
            }
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, clicks, modifiers } => {
                return self.mouse_down(window, (x, y), clicks, modifiers.shift);
            }
            WindowEvent::MouseDown { x, y, button: MouseButton::Right, .. } => {
                // On a field the menu is about its text, and everywhere else it offers
                // what the buttons do.
                let part = self.part_at(x, y);
                if let Some(field) = part.and_then(|part| self.field(part)) {
                    let items = field.menu_items();
                    window.popup_menu(x, y, items);
                    self.set_focus(part.unwrap_or(self.focus));
                    return Handled::Changed;
                }
                let items = alloc::vec![
                    MenuItem::new(MENU_ANSWER, tr("Print")).enabled(self.is_possible()),
                    MenuItem::separator(),
                    MenuItem::new(MENU_ANSWER + 1, tr("Cancel")),
                ];
                window.popup_menu(x, y, items);
                return Handled::Ignored;
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                self.from.release();
                self.to.release();
                self.copies.release();
                self.scrollbar.release();
                match self.pressed.take() {
                    Some(part) if self.part_at(x, y) == Some(part) => return self.act(part, window),
                    Some(_) => {}
                    None => return Handled::Ignored,
                }
            }
            WindowEvent::Menu(Some(id)) => {
                if id == MENU_ANSWER {
                    return self.act(Part::Print, window);
                }
                if id == MENU_ANSWER + 1 {
                    return self.act(Part::Cancel, window);
                }
                let paper = id.checked_sub(MENU_PAPER).and_then(|place| Paper::ALL.get(usize::from(place)));
                if let Some(&paper) = paper {
                    self.choose_paper(paper);
                    return Handled::Changed;
                }
                let focus = self.focus;
                let edited = self.field(focus).map_or(Edited::No, |field| field.menu(id));
                return self.edited(edited);
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn looks_every(&self) -> Option<u64> {
        Some(Lookout::EVERY_MS)
    }

    fn look(&mut self) -> Handled {
        if self.lookout.look() && self.renew() { Handled::Changed } else { Handled::Ignored }
    }

    fn cancel(&mut self) {
        self.accepted = false;
    }
}

// --- How far it is -------------------------------------------------------------

/// Width of the panel that shows how far it is.
const PROGRESS_WIDTH: i32 = 360;

/// The panel that shows how far it is, with a button to give it up.
struct ProgressPanel<'a> {
    progress: &'a Progress,
    rect: Rect,
    hovered: bool,
    pressed: bool,
}

/// Shows in the window how far the printing is that another thread does with
/// [`crate::print::run`], until that is over or the user has given it up. If something goes
/// wrong the user is told what, and if something is missing on some of the pages he is asked
/// before they leave the program. Returns whether everything was printed.
pub fn show_progress(window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>), progress: &Progress) -> bool {
    let mut panel = ProgressPanel { progress, rect: Rect::new(0, 0, 0, 0), hovered: false, pressed: false };
    // What is over by now does not need a panel.
    while !progress.is_over() {
        match progress.doubt() {
            Some(pages) if prints_all_the_same(window, behind, pages) => progress.go_on(),
            Some(_) => progress.cancel(),
            None => run_panel(window, behind, &mut panel, false),
        }
    }
    match progress.result() {
        Some(Ok(())) => true,
        Some(Err(Unfinished::Failed(error))) => {
            let text = tf!("{name} could not be written. {why}", name = progress.name(), why = explain(error));
            Dialog::message(tr("The document was not printed"), &text).warning().run(window, behind);
            false
        }
        Some(Err(Unfinished::NotSent(error))) => {
            let text = tf!("The program that speaks to the printers could not be started: {why}.", why = shown(&error));
            Dialog::message(tr("The document was not printed"), &text).warning().run(window, behind);
            false
        }
        _ => false,
    }
}

/// Asks whether pages are printed although something is missing on so many of them.
fn prints_all_the_same(window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>), pages: u32) -> bool {
    test_line!("print", "something is missing on {pages} pages");
    let text = match pages {
        1 => String::from(tr("Something on 1 page could not be shown. It will be missing in print as well.")),
        count => tf!("Something on {count} pages could not be shown. It will be missing in print as well.", count = count),
    };
    let mut dialog = Dialog::confirm(tr("Print all the same?"), &text, &[tr("Print"), tr("Cancel")]).warning();
    dialog.run(window, behind) == 0
}

impl ProgressPanel<'_> {
    fn button_rect(&self) -> Rect {
        let y = self.rect.bottom() - PANEL_INSET + 2 - theme::CONTROL_HEIGHT;
        button_rects(&[tr("Cancel")], self.rect.right() - PANEL_INSET, y)[0]
    }

    fn give_up(&mut self) -> Handled {
        self.cancel();
        Handled::Done
    }
}

impl Panel for ProgressPanel<'_> {
    fn place(&mut self, client: Rect) {
        let width = (client.w - 2 * PANEL_MARGIN).min(PROGRESS_WIDTH);
        let height = PANEL_INSET + CELL_H as i32 + 14 + 8 + 10 + DIALOG_LINE + 12 + theme::CONTROL_HEIGHT + PANEL_INSET - 2;
        self.rect = Rect::new(client.x + (client.w - width) / 2, client.y + (client.h - height) / 2, width, height);
    }

    fn rect(&self) -> Rect {
        self.rect
    }

    fn paint(&self, painter: &mut Painter<'_, '_>) {
        let (left, top) = (self.rect.x + PANEL_INSET, self.rect.y + PANEL_INSET);
        let room = self.rect.w - 2 * PANEL_INSET;
        let title = tf!("Printing {name}", name = self.progress.name());
        painter.text_fitted(left, top, &title, room, theme::TEXT, Weight::Bold);
        let (finished, pages) = self.progress.pages();
        let bar = Rect::new(left, top + CELL_H as i32 + 14, room, 8);
        painter.round(bar, 4, theme::DIVIDER);
        let filled = (i64::from(bar.w) * i64::from(finished) / i64::from(pages.max(1))) as i32;
        painter.round(Rect::new(bar.x, bar.y, filled.max(8), bar.h), 4, theme::ACCENT_MARK);
        let page = (finished + 1).min(pages);
        painter.text(left, bar.bottom() + 10, &tf!("Page {page} of {pages}", page = page, pages = pages), theme::TEXT_MUTED);
        button(painter, self.button_rect(), tr("Cancel"), Look::Plain, Touch::new(self.hovered, self.pressed));
    }

    fn handle(&mut self, _: &Window, event: WindowEvent) -> Handled {
        match event {
            WindowEvent::Posted(PROGRESS) if self.progress.is_over() || self.progress.doubt().is_some() => return Handled::Done,
            WindowEvent::Posted(PROGRESS) => {
                let (finished, pages) = self.progress.pages();
                test_line!("print", "{finished} of {pages} pages of {}", self.progress.name());
            }
            WindowEvent::Key(KeyEvent { pressed: true, key: Key::Escape | Key::Enter | Key::Character(' '), .. }) => {
                return self.give_up();
            }
            WindowEvent::MouseMove { x, y } => {
                let hovered = self.button_rect().contains(x, y);
                if hovered == self.hovered {
                    return Handled::Ignored;
                }
                self.hovered = hovered;
            }
            WindowEvent::MouseLeave => self.hovered = false,
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, .. } if self.button_rect().contains(x, y) => {
                self.hovered = true;
                self.pressed = true;
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } if self.pressed => {
                self.pressed = false;
                if self.button_rect().contains(x, y) {
                    return self.give_up();
                }
            }
            _ => return Handled::Ignored,
        }
        Handled::Changed
    }

    fn waits_for(&self, value: u64) -> bool {
        value == PROGRESS
    }

    fn cancel(&mut self) {
        self.progress.cancel();
    }
}
