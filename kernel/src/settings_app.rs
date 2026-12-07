//! Settings: the program behind the "Settings" window.
//!
//! A list of pages at the left, and the page that is chosen beside it. What
//! is set here goes to the settings service ([`crate::settings`]), which
//! puts it to use at once and writes it to the disk. The one exception is
//! the size of the screen: only the firmware can change it, so it is used
//! from the next start, and the page offers to restart.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use duffos_kcore::display::{self, Size};
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_kcore::settings::Backdrop;

use crate::arch::cpuinfo;
use crate::display as screen;
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_H};
use crate::gui::icons::{self, Icon};
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::widgets::{self, Dialog, Look, Scrollbar, Touch};
use crate::gui::window::{MouseButton, Window, WindowEvent};
use crate::klog::test_line;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::power::{self, Action};
use crate::settings::{self, Settings};
use crate::util::Mib;
use crate::{VERSION, fs, time};

/// Title of the window.
pub const TITLE: &str = "Settings";
/// What the log calls the program.
pub const NAME: &str = "settings";
/// Size of the client area of a new window.
pub const SIZE: (usize, usize) = (640, 440);
/// The smallest client area the program can work with.
pub const MIN_SIZE: (usize, usize) = (540, 340);

/// Width of the list of pages.
const SIDEBAR: i32 = 168;
/// Height of a row in the list of pages.
const PAGE_ROW: i32 = 34;
/// Blank space around the contents of a page.
const MARGIN: i32 = 24;
/// Where the controls of a page begin, below its heading.
const CONTROLS_TOP: i32 = 84;
/// Height of a row in the list of screen sizes.
const SIZE_ROW: i32 = theme::ROW_HEIGHT;
/// Width of the list of screen sizes.
const SIZES_WIDTH: i32 = 300;
/// Height of a setting that is switched on or off, with its explanation.
const SWITCH_ROW: i32 = 62;
/// Size of a sample of a colour of the desktop.
const SWATCH: (i32, i32) = (56, 36);
const SWATCH_GAP: i32 = 12;
/// Rows the list of sizes moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;
/// How often the page "About" looks at the system again.
const ABOUT_REFRESH_MS: u64 = 2000;

/// The pages of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Display,
    Desktop,
    Taskbar,
    About,
}

const PAGES: [Page; 4] = [Page::Display, Page::Desktop, Page::Taskbar, Page::About];

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Display => "Display",
            Page::Desktop => "Desktop",
            Page::Taskbar => "Taskbar",
            Page::About => "About",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Display => Icon::Computer,
            Page::Desktop => Icon::Pictures,
            Page::Taskbar => Icon::Taskbar,
            Page::About => Icon::Info,
        }
    }

    fn about(self) -> &'static str {
        match self {
            Page::Display => "The size of the screen, in pixels.",
            Page::Desktop => "What is behind the windows.",
            Page::Taskbar => "The bar at the bottom of the screen.",
            Page::About => "This system and the computer it runs on.",
        }
    }
}

/// A setting that is either on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Switch {
    DesktopIcons,
    GroupWindows,
    ShowDate,
}

impl Switch {
    fn label(self) -> &'static str {
        match self {
            Switch::DesktopIcons => "Icons on the desktop",
            Switch::GroupWindows => "One button for all windows of a program",
            Switch::ShowDate => "Date beside the clock",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Switch::DesktopIcons => "Shortcuts to folders and programs.",
            Switch::GroupWindows => "A click on the button shows its windows.",
            Switch::ShowDate => "Without it the taskbar shows the time alone.",
        }
    }

    fn is_on(self, settings: &Settings) -> bool {
        match self {
            Switch::DesktopIcons => settings.desktop_icons,
            Switch::GroupWindows => settings.group_windows,
            Switch::ShowDate => settings.show_date,
        }
    }

    fn set(self, settings: &mut Settings, on: bool) {
        match self {
            Switch::DesktopIcons => settings.desktop_icons = on,
            Switch::GroupWindows => settings.group_windows = on,
            Switch::ShowDate => settings.show_date = on,
        }
    }
}

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Pages,
    Sizes,
    Restart,
    Switch(Switch),
    Colours,
}

/// What the pointer can be over, and pressed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Nothing,
    Page(Page),
    /// A row of the list of sizes; row 0 is "Automatic".
    Size(usize),
    Scroll,
    Restart,
    Switch(Switch),
    Colour(Backdrop),
}

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

struct SettingsWindow {
    window: Arc<Window>,
    size: (i32, i32),
    focused: bool,
    page: Page,
    focus: Focus,
    hover: Part,
    /// What the left button went down on and is still held on.
    pressed: Part,
    /// The settings as they were last read from the service.
    settings: Settings,
    /// The row of the list of sizes the keyboard is on.
    cursor: usize,
    /// The first row of the list of sizes that shows.
    top: usize,
    scroll: Scrollbar,
    /// The name of the processor, which does not change.
    processor: String,
    stale: bool,
    /// What the tests were last told.
    told: String,
}

/// A span of time in words: "42 s", "5 min", "2 h 13 min".
fn duration_text(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    match (seconds / 3600, seconds % 3600 / 60) {
        (0, 0) => format!("{seconds} s"),
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

impl SettingsWindow {
    fn new(window: Arc<Window>) -> Self {
        let (width, height) = window.size();
        let settings = settings::get();
        let mut this = Self {
            window,
            size: (width as i32, height as i32),
            focused: true,
            page: Page::Display,
            focus: Focus::Pages,
            hover: Part::Nothing,
            pressed: Part::Nothing,
            settings,
            cursor: 0,
            top: 0,
            scroll: Scrollbar::new(true),
            processor: String::from(cpuinfo::detect().brand.as_str()),
            stale: true,
            told: String::new(),
        };
        this.cursor = this.chosen_row();
        this
    }

    // --- What the screen can be ---------------------------------------------

    /// The sizes the firmware offers.
    fn sizes(&self) -> &'static [Size] {
        screen::get().map_or(&[], |display| display.sizes.as_slice())
    }

    /// Number of rows in the list of sizes: "Automatic" and the sizes.
    fn size_rows(&self) -> usize {
        self.sizes().len() + 1
    }

    /// The size a row of the list stands for; `None` for "Automatic".
    fn size_of_row(&self, row: usize) -> Option<Size> {
        row.checked_sub(1).and_then(|index| self.sizes().get(index).copied())
    }

    /// The row of the size that is set. A size that the firmware does not
    /// offer has no row.
    fn chosen_row(&self) -> usize {
        match self.settings.screen {
            None => 0,
            Some(size) => self.sizes().iter().position(|other| *other == size).map_or(usize::MAX, |index| index + 1),
        }
    }

    /// The size the screen has now.
    fn current_size(&self) -> Option<Size> {
        screen::get().map(|display| display.current)
    }

    /// The size the screen will have after the next start, by the rule the
    /// boot follows.
    fn next_size(&self) -> Option<Size> {
        let found = screen::get()?;
        display::choose(found.sizes.as_slice(), self.settings.screen, found.native, display::DEFAULT_LIMIT)
            .map(|choice| choice.size)
    }

    /// Whether a restart would change the size of the screen.
    fn restart_pending(&self) -> bool {
        !cfg!(feature = "small-screen") && self.next_size().is_some() && self.next_size() != self.current_size()
    }

    // --- Layout -------------------------------------------------------------

    fn page_rect(&self, page: Page) -> Rect {
        let index = PAGES.iter().position(|other| *other == page).unwrap_or(0) as i32;
        Rect::new(8, 10 + index * PAGE_ROW, SIDEBAR - 16, PAGE_ROW - 4)
    }

    /// The part of the window the chosen page has for its controls.
    fn content(&self) -> Rect {
        let left = SIDEBAR + 1 + MARGIN;
        Rect::new(left, CONTROLS_TOP, (self.size.0 - left - MARGIN).max(0), (self.size.1 - CONTROLS_TOP - MARGIN).max(0))
    }

    /// The list of sizes, with its line around it.
    fn sizes_rect(&self) -> Rect {
        let content = self.content();
        // Below it: two lines of explanation and the button to restart.
        let below = 2 * 20 + 12 + theme::CONTROL_HEIGHT + 12;
        Rect::new(content.x, content.y, content.w.min(SIZES_WIDTH), (content.h - below).max(SIZE_ROW + 2))
    }

    /// Rows of the list of sizes that fit.
    fn visible_rows(&self) -> usize {
        ((self.sizes_rect().h - 2) / SIZE_ROW).max(1) as usize
    }

    fn size_row_rect(&self, row: usize) -> Rect {
        let list = self.sizes_rect();
        let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(list.x + 1, list.y + 1 + (row as i32 - self.top as i32) * SIZE_ROW, list.w - 2 - bar, SIZE_ROW)
    }

    fn restart_rect(&self) -> Rect {
        let content = self.content();
        Rect::new(
            content.x,
            content.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width("Restart now"),
            theme::CONTROL_HEIGHT,
        )
    }

    /// The switches of the chosen page, from the top.
    fn switches(&self) -> &'static [Switch] {
        match self.page {
            Page::Desktop => &[Switch::DesktopIcons],
            Page::Taskbar => &[Switch::GroupWindows, Switch::ShowDate],
            Page::Display | Page::About => &[],
        }
    }

    fn switch_rect(&self, switch: Switch) -> Rect {
        let content = self.content();
        let index = self.switches().iter().position(|other| *other == switch).unwrap_or(0) as i32;
        Rect::new(content.x - 8, content.y + index * SWITCH_ROW, content.w + 16, SWITCH_ROW - 10)
    }

    fn swatch_rect(&self, backdrop: Backdrop) -> Rect {
        let content = self.content();
        let index = Backdrop::ALL.iter().position(|other| *other == backdrop).unwrap_or(0) as i32;
        Rect::new(
            content.x + index * (SWATCH.0 + SWATCH_GAP),
            content.y + SWITCH_ROW + 30,
            SWATCH.0,
            SWATCH.1,
        )
    }

    /// Where the keyboard can go on the chosen page, in the order of Tab.
    fn stops(&self) -> Vec<Focus> {
        let mut stops = vec![Focus::Pages];
        match self.page {
            Page::Display => {
                stops.push(Focus::Sizes);
                if self.restart_pending() {
                    stops.push(Focus::Restart);
                }
            }
            Page::Desktop => {
                stops.push(Focus::Switch(Switch::DesktopIcons));
                stops.push(Focus::Colours);
            }
            Page::Taskbar => {
                stops.push(Focus::Switch(Switch::GroupWindows));
                stops.push(Focus::Switch(Switch::ShowDate));
            }
            Page::About => {}
        }
        stops
    }

    fn part_at(&self, x: i32, y: i32) -> Part {
        for page in PAGES {
            if self.page_rect(page).contains(x, y) {
                return Part::Page(page);
            }
        }
        match self.page {
            Page::Display => {
                if self.scroll.needed() && self.scroll.contains(x, y) {
                    return Part::Scroll;
                }
                let list = self.sizes_rect().inset(1);
                if list.contains(x, y) {
                    let row = self.top + ((y - list.y) / SIZE_ROW) as usize;
                    if row < self.size_rows() && self.size_row_rect(row).contains(x, y) {
                        return Part::Size(row);
                    }
                }
                if self.restart_rect().contains(x, y) {
                    return Part::Restart;
                }
            }
            Page::Desktop | Page::Taskbar => {
                for &switch in self.switches() {
                    if self.switch_rect(switch).contains(x, y) {
                        return Part::Switch(switch);
                    }
                }
                if self.page == Page::Desktop {
                    for backdrop in Backdrop::ALL {
                        if self.swatch_rect(backdrop).contains(x, y) {
                            return Part::Colour(backdrop);
                        }
                    }
                }
            }
            Page::About => {}
        }
        Part::Nothing
    }

    /// Brings the scroll bar of the list of sizes up to date.
    fn arrange(&mut self) {
        let rows = self.size_rows();
        let visible = self.visible_rows();
        self.top = self.top.min(rows.saturating_sub(visible));
        let list = self.sizes_rect();
        self.scroll.set(
            Rect::new(list.right() - 1 - theme::SCROLLBAR, list.y + 1, theme::SCROLLBAR, list.h - 2),
            rows,
            visible,
            self.top,
        );
    }

    /// Moves the list of sizes so that the row of the keyboard shows.
    fn show_cursor(&mut self) {
        let visible = self.visible_rows();
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + visible {
            self.top = self.cursor + 1 - visible;
        }
    }

    // --- Painting -----------------------------------------------------------

    fn paint_switch(&self, painter: &mut Painter<'_, '_>, switch: Switch) {
        let row = self.switch_rect(switch);
        let hovered = self.hover == Part::Switch(switch);
        if hovered {
            painter.round(row, theme::RADIUS_CONTROL, theme::HOVER);
        }
        let on = switch.is_on(&self.settings);
        let (width, height) = widgets::SWITCH_SIZE;
        let knob = Rect::new(row.right() - 8 - width, row.y + (row.h - height) / 2, width, height);
        let word = if on { "On" } else { "Off" };
        let word_x = knob.x - 10 - font::text_width(word);
        painter.text(word_x, text_y(knob), word, theme::TEXT_MUTED);
        // The words at the left end where the ones at the right begin.
        let room = word_x - 12 - (row.x + 8);
        painter.text_fitted(row.x + 8, row.y + 8, switch.label(), room, theme::TEXT, font::Weight::Regular);
        painter.text_fitted(row.x + 8, row.y + 8 + 20, switch.hint(), room, theme::TEXT_MUTED, font::Weight::Regular);
        let touch = Touch::new(hovered, self.pressed == Part::Switch(switch))
            .focused(self.focused && self.focus == Focus::Switch(switch));
        widgets::switch(painter, knob, on, touch);
    }

    fn paint_display(&self, painter: &mut Painter<'_, '_>) {
        let list = self.sizes_rect();
        let focused = self.focused && self.focus == Focus::Sizes;
        painter.panel(list, theme::RADIUS_CONTROL, theme::SURFACE, if focused { theme::ACCENT } else { theme::BORDER });
        let chosen = self.chosen_row();
        let current = self.current_size();
        for row in self.top..(self.top + self.visible_rows()).min(self.size_rows()) {
            let area = self.size_row_rect(row);
            let highlight = area.inset(2);
            if row == self.cursor && focused {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Part::Size(row) {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::HOVER);
            }
            if row == chosen {
                painter.icon(Icon::Check, icons::SMALL, area.x + 8, area.y + (area.h - icons::SMALL as i32) / 2, theme::ACCENT);
            }
            let size = self.size_of_row(row);
            let name = size.map_or(String::from("Automatic"), |size| format!("{size}"));
            let x = area.x + 8 + icons::SMALL as i32 + 8;
            if row == chosen {
                painter.bold(x, text_y(area), &name, theme::TEXT);
            } else {
                painter.text(x, text_y(area), &name, theme::TEXT);
            }
            let note = match size {
                None => "the system chooses",
                Some(size) if Some(size) == current => "in use",
                Some(_) => "",
            };
            painter.text(area.right() - 10 - font::text_width(note), text_y(area), note, theme::TEXT_MUTED);
        }
        if self.scroll.needed() {
            self.scroll.paint(painter, self.hover == Part::Scroll);
        }

        let mut y = list.bottom() + 12;
        let now = match current {
            Some(size) => format!("The screen is {size} now."),
            None => String::from("There is no screen."),
        };
        painter.text(list.x, y, &now, theme::TEXT);
        y += 20;
        let pending = self.restart_pending();
        let next = match (pending, self.next_size(), self.settings.screen) {
            (true, Some(size), _) => format!("It will be {size} after a restart."),
            (_, _, Some(set)) if self.chosen_row() == usize::MAX => {
                format!("{set} is set, but it is not offered here.")
            }
            _ => String::from("Another size is used from the next start."),
        };
        painter.text(list.x, y, &next, if pending { theme::TEXT } else { theme::TEXT_MUTED });

        let button = self.restart_rect();
        let touch = Touch::new(self.hover == Part::Restart, self.pressed == Part::Restart)
            .disabled(!pending)
            .focused(self.focused && self.focus == Focus::Restart);
        let look = if pending { Look::Primary } else { Look::Plain };
        widgets::button(painter, button, "Restart now", look, touch);
    }

    fn paint_desktop(&self, painter: &mut Painter<'_, '_>) {
        self.paint_switch(painter, Switch::DesktopIcons);
        let content = self.content();
        let first = self.swatch_rect(Backdrop::ALL[0]);
        painter.text(content.x, first.y - 26, "Colour of the desktop", theme::TEXT);
        let focused = self.focused && self.focus == Focus::Colours;
        for backdrop in Backdrop::ALL {
            let area = self.swatch_rect(backdrop);
            let chosen = backdrop == self.settings.backdrop;
            painter.panel(area, theme::RADIUS_CONTROL, theme::backdrop(backdrop), theme::BORDER);
            if chosen {
                painter.stroke(area.inset(-2), theme::RADIUS_CONTROL + 2, theme::ACCENT);
                painter.stroke(area.inset(-3), theme::RADIUS_CONTROL + 3, theme::ACCENT);
                painter.icon_centred(Icon::Check, icons::SMALL, area, theme::ACCENT);
            } else if self.hover == Part::Colour(backdrop) {
                painter.stroke(area.inset(-2), theme::RADIUS_CONTROL + 2, theme::BORDER);
            }
            let name = backdrop.name();
            let color = if chosen { theme::TEXT } else { theme::TEXT_MUTED };
            painter.text(area.x + (area.w - font::text_width(name)) / 2, area.bottom() + 8, name, color);
        }
        if focused {
            let row = Rect::new(
                first.x - 8,
                first.y - 8,
                Backdrop::ALL.len() as i32 * (SWATCH.0 + SWATCH_GAP) - SWATCH_GAP + 16,
                SWATCH.1 + 16 + 8 + CELL_H as i32,
            );
            painter.stroke(row, theme::RADIUS_CONTROL + 2, theme::ACCENT);
        }
    }

    /// The facts of the page "About": what they are called and what they
    /// are.
    fn facts(&self) -> Vec<(&'static str, String)> {
        let (free, tracked) = phys::frame_counts();
        let memory = format!(
            "{}, {} free",
            Mib(tracked as u64 * PAGE_SIZE),
            Mib(free as u64 * PAGE_SIZE)
        );
        let disk = match fs::info() {
            Ok(info) => format!("\"{}\": {}, {} free", info.label, Mib(info.total_bytes), Mib(info.free_bytes)),
            Err(error) => format!("not available ({error})"),
        };
        let screen = match (self.current_size(), screen::get().and_then(|display| display.native)) {
            (Some(size), Some(native)) if native != size => format!("{size} (the screen's own size is {native})"),
            (Some(size), _) => format!("{size}"),
            (None, _) => String::from("none"),
        };
        vec![
            ("System", format!("DuffOS {VERSION}")),
            ("Processor", self.processor.clone()),
            ("Memory", memory),
            ("Disk", disk),
            ("Screen", screen),
            ("Running for", duration_text(time::uptime_ms())),
        ]
    }

    fn paint_about(&self, painter: &mut Painter<'_, '_>) {
        let content = self.content();
        painter.icon(Icon::Logo, icons::HUGE, content.x, content.y, theme::ACCENT);
        painter.bold(content.x + icons::HUGE as i32 + 12, content.y + 8, "DuffOS", theme::TEXT);
        let mut y = content.y + icons::HUGE as i32 + 20;
        for (name, value) in self.facts() {
            painter.text(content.x, y, name, theme::TEXT_MUTED);
            painter.text_fitted(content.x + 120, y, &value, content.w - 120, theme::TEXT, font::Weight::Regular);
            y += 26;
        }
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        let (width, height) = self.size;

        painter.fill(Rect::new(0, 0, SIDEBAR, height), theme::CHROME);
        painter.fill(Rect::new(SIDEBAR, 0, 1, height), theme::DIVIDER);
        let pages_focused = self.focused && self.focus == Focus::Pages;
        for page in PAGES {
            let row = self.page_rect(page);
            if page == self.page {
                painter.round(row, theme::RADIUS_CONTROL, theme::SELECTION);
                if pages_focused {
                    painter.stroke(row, theme::RADIUS_CONTROL, theme::ACCENT);
                }
            } else if self.hover == Part::Page(page) {
                painter.round(row, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            painter.icon(page.icon(), icons::SMALL, row.x + 10, row.y + (row.h - icons::SMALL as i32) / 2, theme::TEXT);
            painter.text(row.x + 10 + icons::SMALL as i32 + 10, text_y(row), page.title(), theme::TEXT);
        }

        let left = SIDEBAR + 1 + MARGIN;
        painter.bold(left, 22, self.page.title(), theme::TEXT);
        painter.text_fitted(left, 46, self.page.about(), width - left - MARGIN, theme::TEXT_MUTED, font::Weight::Regular);
        match self.page {
            Page::Display => self.paint_display(&mut painter),
            Page::Desktop => self.paint_desktop(&mut painter),
            Page::Taskbar => {
                for &switch in self.switches() {
                    self.paint_switch(&mut painter, switch);
                }
            }
            Page::About => self.paint_about(&mut painter),
        }
    }

    /// Draws the window again if something changed.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.arrange();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if cfg!(feature = "test-mirror") {
            let yes_no = |flag: bool| if flag { "yes" } else { "no" };
            let name = |size: Option<Size>| size.map_or(String::from("automatic"), |size| format!("{size}"));
            let told = match self.page {
                Page::Display => format!(
                    "Display: screen size {}, now {}, after a restart {}, on row {} of {}, keyboard on {:?}",
                    name(self.settings.screen),
                    name(self.current_size()),
                    name(self.next_size()),
                    name(self.size_of_row(self.cursor)),
                    self.size_rows(),
                    self.focus
                ),
                Page::Desktop => format!(
                    "Desktop: icons {}, colour {}, keyboard on {:?}",
                    yes_no(self.settings.desktop_icons),
                    self.settings.backdrop.name(),
                    self.focus
                ),
                Page::Taskbar => format!(
                    "Taskbar: group windows {}, date {}, keyboard on {:?}",
                    yes_no(self.settings.group_windows),
                    yes_no(self.settings.show_date),
                    self.focus
                ),
                Page::About => {
                    let facts = self.facts();
                    // The facts that stay the same from one look to the next.
                    format!("About: {}; screen {}", facts[0].1, facts[4].1)
                }
            };
            if told != self.told {
                test_line!("settings", "{told}");
                self.told = told;
            }
        }
    }

    // --- Changing things ------------------------------------------------------

    /// Changes the settings and says so if they cannot be kept.
    fn change(&mut self, apply: impl FnOnce(&mut Settings)) {
        let result = settings::change(apply);
        self.settings = settings::get();
        self.stale = true;
        if let Err(error) = result {
            let text = format!(
                "The setting is in use, but it could not be written to the disk ({error}). It will be gone after a restart."
            );
            let mut dialog = Dialog::message("Settings", &text).warning();
            self.arrange();
            let window = self.window.clone();
            dialog.run(&window, &mut |canvas| self.paint(canvas));
            self.hover = Part::Nothing;
            self.pressed = Part::Nothing;
            self.scroll.release();
            self.stale = true;
        }
    }

    fn show_page(&mut self, page: Page) {
        if page != self.page {
            self.page = page;
            self.focus = Focus::Pages;
            self.stale = true;
        }
    }

    fn choose_size(&mut self, row: usize) {
        if row >= self.size_rows() {
            return;
        }
        self.cursor = row;
        self.show_cursor();
        let size = self.size_of_row(row);
        self.change(|settings| settings.screen = size);
    }

    fn flip(&mut self, switch: Switch) {
        let on = !switch.is_on(&self.settings);
        self.change(|settings| switch.set(settings, on));
    }

    fn restart(&mut self) {
        if self.restart_pending() {
            power::request(Action::Reboot);
        }
    }

    // --- Keyboard and mouse ---------------------------------------------------

    fn step_focus(&mut self, forward: bool) {
        let stops = self.stops();
        let at = stops.iter().position(|stop| *stop == self.focus).unwrap_or(0);
        let next = if forward { (at + 1) % stops.len() } else { (at + stops.len() - 1) % stops.len() };
        self.focus = stops[next];
        self.stale = true;
    }

    fn key(&mut self, key: KeyEvent) {
        let activate = matches!(key.key, Key::Enter | Key::Character(' '));
        match (self.focus, key.key) {
            (_, Key::Tab) => self.step_focus(!key.modifiers.shift),
            (Focus::Pages, Key::Up | Key::Down) => {
                let at = PAGES.iter().position(|page| *page == self.page).unwrap_or(0);
                let next = if key.key == Key::Down { (at + 1).min(PAGES.len() - 1) } else { at.saturating_sub(1) };
                self.show_page(PAGES[next]);
            }
            (Focus::Sizes, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End) => {
                let last = self.size_rows() - 1;
                let page = self.visible_rows();
                // A size that is set but not offered has no row to start from.
                let cursor = self.cursor.min(last);
                self.cursor = match key.key {
                    Key::Up => cursor.saturating_sub(1),
                    Key::Down => (cursor + 1).min(last),
                    Key::PageUp => cursor.saturating_sub(page),
                    Key::PageDown => (cursor + page).min(last),
                    Key::Home => 0,
                    _ => last,
                };
                self.show_cursor();
                self.stale = true;
            }
            (Focus::Sizes, _) if activate => self.choose_size(self.cursor),
            (Focus::Restart, _) if activate => self.restart(),
            (Focus::Switch(switch), _) if activate => self.flip(switch),
            (Focus::Colours, Key::Left | Key::Right) => {
                let all = Backdrop::ALL;
                let at = all.iter().position(|other| *other == self.settings.backdrop).unwrap_or(0);
                let next = if key.key == Key::Right { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) };
                self.change(|settings| settings.backdrop = all[next]);
            }
            _ => {}
        }
    }

    fn scroll_to(&mut self, top: usize) {
        let last = self.size_rows().saturating_sub(self.visible_rows());
        let top = top.min(last);
        if top != self.top {
            self.top = top;
            self.stale = true;
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32) {
        let part = self.part_at(x, y);
        self.pressed = part;
        self.stale = true;
        match part {
            Part::Page(page) => {
                self.show_page(page);
                self.focus = Focus::Pages;
            }
            Part::Size(row) => {
                self.focus = Focus::Sizes;
                self.choose_size(row);
            }
            Part::Scroll => {
                if let Some(top) = self.scroll.press(x, y) {
                    self.scroll_to(top);
                }
            }
            Part::Restart => {
                if self.restart_pending() {
                    self.focus = Focus::Restart;
                }
            }
            Part::Switch(switch) => {
                self.focus = Focus::Switch(switch);
                self.flip(switch);
            }
            Part::Colour(backdrop) => {
                self.focus = Focus::Colours;
                self.change(|settings| settings.backdrop = backdrop);
            }
            Part::Nothing => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        if self.scroll.dragging() {
            if let Some(top) = self.scroll.drag(x, y) {
                self.scroll_to(top);
            }
            return;
        }
        let part = self.part_at(x, y);
        if part != self.hover {
            self.hover = part;
            self.stale = true;
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        let pressed = core::mem::replace(&mut self.pressed, Part::Nothing);
        self.scroll.release();
        self.stale = true;
        if pressed == Part::Restart && self.part_at(x, y) == Part::Restart {
            self.restart();
        }
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return Flow::End,
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                // What was set elsewhere in the meantime, if anything.
                self.settings = settings::get();
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                ..
            } => self.mouse_down(x, y),
            WindowEvent::MouseDown { .. } => {}
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => self.mouse_up(x, y),
            WindowEvent::MouseUp { .. } => {}
            WindowEvent::MouseLeave => {
                if self.hover != Part::Nothing {
                    self.hover = Part::Nothing;
                    self.stale = true;
                }
            }
            WindowEvent::Wheel { x, y, delta } => {
                if self.page == Page::Display && self.sizes_rect().contains(x, y) {
                    self.scroll_to(self.top.saturating_add_signed(delta as isize * WHEEL_ROWS));
                }
            }
            WindowEvent::Menu(_) => {}
        }
        Flow::Go
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed.
pub fn run(window: Arc<Window>) {
    let mut settings = SettingsWindow::new(window);
    loop {
        settings.refresh();
        // The page "About" shows things that change by themselves.
        let event = if settings.page == Page::About {
            settings.window.next_event_timeout(ABOUT_REFRESH_MS)
        } else {
            Some(settings.window.next_event())
        };
        let Some(mut event) = event else {
            settings.stale = true;
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if settings.handle(event) == Flow::End {
                return;
            }
            match settings.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}
