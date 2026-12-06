//! The File Explorer: the program behind the "File Explorer" windows.
//!
//! What a window shows of a folder, and what copying, moving and deleting
//! mean, is in the `duffos-explorer` crate, which is tested on the host.
//! This file is what the user sees and touches: the places at the left, the
//! bar with the way back and up and the search box, the list with its
//! columns, the menus of the right mouse button, and the questions that are
//! asked before something happens to a file.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_explorer::ops::{self, Halt, Measure};
use duffos_explorer::words::{self, Kind as FileKind};
use duffos_explorer::{Column, Explorer, Files, Place, names};
use duffos_fs::{FsError, Metadata, Timestamp, WriteMode, path};
use duffos_kcore::keyboard::{Key, KeyEvent};

use crate::apps::{self, Kind};
use crate::clipboard;
use crate::fs;
use crate::gui::canvas::{Canvas, Rect};
use crate::gui::font::{self, CELL_W, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::widgets::{self, Dialog, Edited, Look, Scrollbar, TextField, Touch};
use crate::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use crate::klog::test_line;
use crate::time;

/// What the user sees the program called; also the end of the title of its
/// windows, behind the name of the folder.
pub const TITLE: &str = "File Explorer";
/// What the log calls the program.
pub const NAME: &str = "file explorer";
/// Size of the client area of a new window.
pub const SIZE: (usize, usize) = (720, 470);
/// The smallest client area the program can work with.
pub const MIN_SIZE: (usize, usize) = (480, 280);

/// The folder a window shows if it is not told which.
const FIRST_FOLDER: &str = "/Home";

const CELL: i32 = CELL_W as i32;
const SMALL: i32 = icons::SMALL as i32;
/// Height of the bar along the top.
const TOOLBAR: i32 = theme::TOOLBAR_HEIGHT;
/// Height of the headings of the columns.
const HEADER: i32 = 28;
/// Height of an entry of the list.
const ROW: i32 = theme::ROW_HEIGHT;
/// Height of a place at the left.
const PLACE_ROW: i32 = 32;
/// Width of the columns for the size and for the date.
const SIZE_COLUMN: i32 = 84;
const DATE_COLUMN: i32 = 150;
/// The date is left out of a list that is narrower than this.
const DATE_FROM_WIDTH: i32 = 400;
/// Room that an arrow between two folders of the way takes.
const ARROW: i32 = SMALL + 8;
/// Entries the list moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;
/// How long the window waits for something to happen before it looks
/// whether the disk has changed.
const WATCH_MS: u64 = 500;
/// The folder is not read again sooner than this after it was read, however
/// much is going on on the disk.
const SETTLE_MS: u64 = 250;
/// How often the window asks what time it is, for "Today" and "Yesterday".
const CLOCK_MS: u64 = 20_000;
/// How much of a file is looked at to tell whether it holds text.
const SAMPLE_BYTES: usize = 4096;

const OPEN: u16 = 1;
const OPEN_WINDOW: u16 = 2;
const CUT: u16 = 3;
const COPY: u16 = 4;
const PASTE: u16 = 5;
const RENAME: u16 = 6;
const DELETE: u16 = 7;
const PROPERTIES: u16 = 8;
const NEW_FOLDER: u16 = 9;
const NEW_TEXT_FILE: u16 = 10;
const REFRESH: u16 = 11;
const SORT_NAME: u16 = 12;
const SORT_SIZE: u16 = 13;
const SORT_MODIFIED: u16 = 14;
/// The items for the places follow from these numbers on.
const PLACE_OPEN: u16 = 20;
const PLACE_WINDOW: u16 = 30;

/// The disk, the way every program reaches it: through the file system
/// service.
struct Disk;

impl Files for Disk {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        fs::list(path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        fs::metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        fs::read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        fs::write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        fs::create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        fs::remove(path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        fs::rename(from, to)
    }
}

/// The parts of the window that do something when they are clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Nothing,
    Back,
    Up,
    New,
    Search,
    /// A place at the left, by its number.
    Place(usize),
    /// The heading of a column.
    Header(Column),
    /// An entry of the list, by its number in the list.
    Row(usize),
    /// The part of the list where no entry is.
    List,
    Scrollbar,
}

/// What the mouse is doing while its left button is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Nothing,
    /// Holding something that acts when the button is let go on it.
    Button(Target),
    /// Moving the handle of the scroll bar.
    Scroll,
    /// Selecting text in the search box.
    Search,
}

/// Where the parts of the window are.
struct Layout {
    back: Rect,
    up: Rect,
    new: Rect,
    search: Rect,
    /// Where the way to the folder is written.
    way: Rect,
    sidebar: Rect,
    header: Rect,
    /// The entries of the list.
    list: Rect,
    scrollbar: Rect,
    status: Rect,
    /// Where the columns for the size and the date begin; the name has what
    /// is in front. The date has no room in a narrow window: then it begins
    /// where the columns end.
    size_x: i32,
    date_x: i32,
    /// Where the columns end.
    right: i32,
    rows: usize,
}

struct View {
    window: Arc<Window>,
    model: Explorer,
    /// Size of the client area.
    size: (i32, i32),
    search: TextField,
    scrollbar: Scrollbar,
    /// Shown in the status bar until the next thing happens.
    message: String,
    /// The window is the one in front.
    focused: bool,
    hover: Target,
    drag: Drag,
    /// The menu of the "New" button is open.
    new_open: bool,
    /// It was put away by the event before this one.
    new_closed: bool,
    /// The menu that is open is the one of the search box.
    menu_for_search: bool,
    /// What [`fs::generation`] said when the folder was last read, and when
    /// that was.
    generation: u64,
    read_at: u64,
    /// What time it is, more or less, and when the clock was last asked.
    now: Timestamp,
    clock_at: u64,
    /// Something changed that shows.
    stale: bool,
    title: String,
    /// What the test scenarios were last told.
    told: String,
    told_list: String,
}

/// What became of an event.
#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

/// The folders on the way to a folder, from the top: the names the user
/// reads, not the path.
fn way_to(folder: &str) -> Vec<&str> {
    let mut way = alloc::vec![Place::Computer.label()];
    way.extend(path::components(folder));
    way
}

/// What a folder holds, in words: "3 files, 1 folder".
fn contents(measure: Measure) -> String {
    let count = |number: u32, one: &str, many: &str| match number {
        1 => format!("1 {one}"),
        number => format!("{number} {many}"),
    };
    match (measure.files, measure.folders) {
        (0, 0) => String::from("Nothing"),
        (files, 0) => count(files, "file", "files"),
        (0, folders) => count(folders, "folder", "folders"),
        (files, folders) => format!("{}, {}", count(files, "file", "files"), count(folders, "folder", "folders")),
    }
}

/// A size in round numbers and to the byte.
fn both_sizes(bytes: u64) -> String {
    format!("{} ({})", words::size(bytes), words::exact_size(bytes))
}

/// The picture for an entry of the list.
fn icon_of(entry: &Metadata) -> Icon {
    match FileKind::of(&entry.name, entry.is_dir) {
        FileKind::Folder => Icon::Folder,
        FileKind::Text => Icon::TextFile,
        FileKind::Picture => Icon::Pictures,
        FileKind::Other => Icon::File,
    }
}

fn icon_of_place(place: Place) -> Icon {
    match place {
        Place::Home => Icon::Home,
        Place::Documents => Icon::Documents,
        Place::Pictures => Icon::Pictures,
        Place::Computer => Icon::Computer,
    }
}

fn column_name(column: Column) -> &'static str {
    match column {
        Column::Name => "Name",
        Column::Size => "Size",
        Column::Modified => "Date modified",
    }
}

impl View {
    fn new(window: Arc<Window>, folder: &str) -> Self {
        let (width, height) = window.size();
        let generation = fs::generation();
        Self {
            window,
            model: Explorer::new(folder, 1, &mut Disk),
            size: (width as i32, height as i32),
            search: TextField::new("Search this folder").with_icon(Icon::Search),
            scrollbar: Scrollbar::new(true),
            message: String::new(),
            focused: true,
            hover: Target::Nothing,
            drag: Drag::Nothing,
            new_open: false,
            new_closed: false,
            menu_for_search: false,
            generation,
            read_at: time::uptime_ms(),
            now: fs::clock(),
            clock_at: time::uptime_ms(),
            stale: true,
            title: String::new(),
            told: String::new(),
            told_list: String::new(),
        }
    }

    // --- Where things are --------------------------------------------------

    fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let control_y = (TOOLBAR - theme::CONTROL_HEIGHT) / 2;
        let back = Rect::new(8, control_y, theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let up = Rect::new(back.right() + 4, control_y, theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let search_width = (width / 3).clamp(120, 220);
        let search = Rect::new(width - 10 - search_width, control_y, search_width, theme::CONTROL_HEIGHT);
        let new_width = SMALL + 6 + font::text_width("New") + 24;
        let new = Rect::new(search.x - 8 - new_width, control_y, new_width, theme::CONTROL_HEIGHT);
        let way_x = up.right() + 12;
        let way = Rect::new(way_x, 0, (new.x - 12 - way_x).max(0), TOOLBAR);

        let status = Rect::new(0, height - theme::STATUS_HEIGHT, width, theme::STATUS_HEIGHT);
        let sidebar_width = if width < 580 { 132 } else { 156 };
        let sidebar = Rect::new(0, TOOLBAR, sidebar_width, (status.y - TOOLBAR).max(0));
        let header = Rect::new(sidebar.right(), TOOLBAR, (width - sidebar.right()).max(0), HEADER);
        let list = Rect::new(header.x, header.bottom(), header.w, (status.y - header.bottom()).max(0));
        // The room of the scroll bar stays free whether there is one or
        // not, so that the columns stay where they are.
        let right = width - theme::SCROLLBAR;
        let date_x = if header.w < DATE_FROM_WIDTH { right } else { right - DATE_COLUMN };
        Layout {
            back,
            up,
            new,
            search,
            way,
            sidebar,
            header,
            list,
            scrollbar: Rect::new(right, list.y, theme::SCROLLBAR, list.h),
            status,
            size_x: date_x - SIZE_COLUMN,
            date_x,
            right,
            rows: (list.h / ROW).max(1) as usize,
        }
    }

    fn place_rect(&self, layout: &Layout, index: usize) -> Rect {
        Rect::new(
            6,
            layout.sidebar.y + 8 + index as i32 * PLACE_ROW,
            layout.sidebar.w - 12,
            PLACE_ROW - 2,
        )
    }

    fn row_rect(&self, layout: &Layout, row: usize) -> Rect {
        Rect::new(layout.list.x, layout.list.y + row as i32 * ROW, layout.right - layout.list.x, ROW)
    }

    /// Where the heading of a column is. The date may have no room.
    fn header_rect(&self, layout: &Layout, column: Column) -> Rect {
        let (from, to) = match column {
            Column::Name => (layout.header.x, layout.size_x),
            Column::Size => (layout.size_x, layout.date_x),
            Column::Modified => (layout.date_x, layout.right),
        };
        Rect::new(from, layout.header.y, (to - from).max(0), layout.header.h - 1)
    }

    fn target_at(&self, x: i32, y: i32) -> Target {
        let layout = self.layout();
        if self.search.contains(x, y) {
            return Target::Search;
        }
        for (target, rect) in [(Target::Back, layout.back), (Target::Up, layout.up), (Target::New, layout.new)] {
            if rect.contains(x, y) {
                return target;
            }
        }
        if let Some(index) = (0..Place::ALL.len()).find(|&index| self.place_rect(&layout, index).contains(x, y)) {
            return Target::Place(index);
        }
        if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
            return Target::Scrollbar;
        }
        for column in [Column::Name, Column::Size, Column::Modified] {
            if self.header_rect(&layout, column).contains(x, y) {
                return Target::Header(column);
            }
        }
        if layout.list.contains(x, y) {
            let row = ((y - layout.list.y) / ROW) as usize;
            let index = self.model.top() + row;
            return if row < layout.rows && index < self.model.entries().len() && x < layout.right {
                Target::Row(index)
            } else {
                Target::List
            };
        }
        Target::Nothing
    }

    /// Tells the parts that keep their own place where they are.
    fn arrange(&mut self) {
        let layout = self.layout();
        self.search.place(layout.search);
        self.model.set_rows(layout.rows);
        self.scrollbar
            .set(layout.scrollbar, self.model.entries().len(), layout.rows, self.model.top());
    }

    // --- Drawing -----------------------------------------------------------

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let layout = self.layout();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        self.paint_list(&mut painter, &layout);
        self.paint_sidebar(&mut painter, &layout);
        self.paint_toolbar(&mut painter, &layout, bounds);

        // The status bar.
        painter.fill(layout.status, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, layout.status.y, bounds.w, 1), theme::DIVIDER);
        let y = text_y(layout.status) + 1;
        let after = painter.text(theme::PADDING, y, &self.model.status(), theme::TEXT_MUTED);
        let about;
        let words = if !self.message.is_empty() {
            &self.message
        } else if let Some(entry) = self.model.selected_entry() {
            let kind = FileKind::of(&entry.name, entry.is_dir).label();
            about = if entry.is_dir {
                format!("{} - {kind}", entry.name)
            } else {
                format!("{} - {kind}, {}", entry.name, words::size(entry.size))
            };
            &about
        } else {
            ""
        };
        let room = bounds.w - theme::PADDING - after - 3 * CELL;
        if !words.is_empty() && room > 4 * CELL {
            let width = font::text_width(words).min(room);
            painter.text_fitted(
                bounds.w - theme::PADDING - width,
                y,
                words,
                width,
                theme::TEXT_MUTED,
                Weight::Regular,
            );
        }
    }

    fn paint_toolbar(&self, painter: &mut Painter<'_, '_>, layout: &Layout, bounds: Rect) {
        painter.fill(Rect::new(0, 0, bounds.w, TOOLBAR), theme::SURFACE);
        painter.fill(Rect::new(0, TOOLBAR - 1, bounds.w, 1), theme::DIVIDER);
        let touch = |target: Target| Touch::new(self.hover == target, self.drag == Drag::Button(target));
        widgets::icon_button(
            painter,
            layout.back,
            Icon::Back,
            touch(Target::Back).disabled(!self.model.can_go_back()),
        );
        widgets::icon_button(
            painter,
            layout.up,
            Icon::Up,
            touch(Target::Up).disabled(!self.model.can_go_up()),
        );

        // The way to the folder; of a long one, the end.
        let way = way_to(self.model.folder());
        let width = |way: &[&str]| {
            way.iter().map(|name| font::text_width(name)).sum::<i32>() + (way.len() as i32 - 1) * ARROW
        };
        let mut first = 0;
        while first + 1 < way.len() && width(&way[first..]) > layout.way.w {
            first += 1;
        }
        let mut x = layout.way.x;
        let y = text_y(layout.way);
        for (index, name) in way.iter().enumerate().skip(first) {
            if index > first {
                painter.icon(
                    Icon::ChevronRight,
                    icons::SMALL,
                    x + 4,
                    layout.way.y + (layout.way.h - SMALL) / 2,
                    theme::TEXT_FAINT,
                );
                x += ARROW;
            }
            if index + 1 == way.len() {
                painter.text_fitted(x, y, name, layout.way.right() - x, theme::TEXT, Weight::Bold);
            } else {
                x = painter.text(x, y, name, theme::TEXT_MUTED);
            }
        }

        let new = Touch {
            hovered: self.hover == Target::New || self.new_open,
            pressed: self.new_open,
            ..Touch::default()
        };
        widgets::icon_text_button(painter, layout.new, Icon::Plus, "New", Look::Plain, new);
        self.search.paint(painter);
    }

    fn paint_sidebar(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.sidebar, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(layout.sidebar.right() - 1, layout.sidebar.y, 1, layout.sidebar.h), theme::DIVIDER);
        let here = Place::of(self.model.folder());
        for (index, place) in Place::ALL.into_iter().enumerate() {
            let area = self.place_rect(layout, index);
            if area.bottom() > layout.sidebar.bottom() {
                break;
            }
            let target = Target::Place(index);
            if self.drag == Drag::Button(target) && self.hover == target {
                painter.round(area, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if here == Some(place) {
                painter.round(area, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == target {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            painter.icon(icon_of_place(place), icons::SMALL, area.x + 10, area.y + (area.h - SMALL) / 2, theme::TEXT);
            let x = area.x + 10 + SMALL + 10;
            painter.text_fitted(x, text_y(area), place.label(), area.right() - 6 - x, theme::TEXT, Weight::Regular);
        }
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let entries = self.model.entries();
        let folder = self.model.folder();
        let name_x = layout.list.x + 14 + SMALL + 8;
        let size_right = layout.date_x - 18;
        let with_date = layout.date_x < layout.right;
        // What was cut is on its way out of here, and looks it.
        let cut = match clipboard::files() {
            Some((paths, true)) => paths,
            _ => Vec::new(),
        };

        for row in 0..layout.rows {
            let index = self.model.top() + row;
            let Some(entry) = entries.get(index) else {
                break;
            };
            let area = self.row_rect(layout, row);
            if area.bottom() > layout.list.bottom() {
                break;
            }
            let band = Rect::new(area.x + 4, area.y + 1, area.w - 8, area.h - 2);
            if self.model.selected() == Some(index) {
                let color = if self.focused && !self.search.is_focused() {
                    theme::SELECTION
                } else {
                    theme::HOVER_CHROME
                };
                painter.round(band, theme::RADIUS_CONTROL, color);
            } else if self.hover == Target::Row(index) {
                painter.round(band, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let leaving = !cut.is_empty() && {
                let full = path::join(folder, &entry.name);
                cut.iter().any(|other| other.eq_ignore_ascii_case(&full))
            };
            painter.icon(icon_of(entry), icons::SMALL, area.x + 14, area.y + (area.h - SMALL) / 2, theme::TEXT);
            let y = text_y(area);
            painter.text_fitted(
                name_x,
                y,
                &entry.name,
                layout.size_x - 6 - name_x,
                if leaving { theme::TEXT_FAINT } else { theme::TEXT },
                Weight::Regular,
            );
            if !entry.is_dir {
                let size = words::size(entry.size);
                painter.text(size_right - font::text_width(&size), y, &size, theme::TEXT_MUTED);
            }
            if with_date {
                let date = words::date(entry.modified, self.now);
                painter.text_fitted(
                    layout.date_x,
                    y,
                    &date,
                    layout.right - layout.date_x,
                    theme::TEXT_MUTED,
                    Weight::Regular,
                );
            }
        }
        if entries.is_empty() {
            let words = match self.model.error() {
                Some(error) => format!("This folder cannot be shown. {}", widgets::explain(error)),
                None if !self.model.search().is_empty() => {
                    format!("Nothing in this folder has \"{}\" in its name.", self.model.search())
                }
                None => String::from("This folder is empty."),
            };
            let columns = ((layout.right - layout.list.x - 28) / CELL).max(1) as usize;
            for (index, line) in widgets::wrap(&words, columns).iter().enumerate() {
                painter.text(layout.list.x + 14, layout.list.y + 12 + index as i32 * 20, line, theme::TEXT_MUTED);
            }
        }
        self.scrollbar.paint(painter, self.hover == Target::Scrollbar);

        // The headings of the columns.
        painter.fill(layout.header, theme::SURFACE);
        painter.fill(Rect::new(layout.header.x, layout.header.bottom() - 1, layout.header.w, 1), theme::DIVIDER);
        let sorting = self.model.sorting();
        for column in [Column::Name, Column::Size, Column::Modified] {
            let area = self.header_rect(layout, column);
            if area.w == 0 {
                continue;
            }
            let target = Target::Header(column);
            if self.drag == Drag::Button(target) && self.hover == target {
                painter.fill(area, theme::PRESSED);
            } else if self.hover == target {
                painter.fill(area, theme::HOVER);
            }
            let label = column_name(column);
            let sorted = sorting.column == column;
            let color = if sorted { theme::TEXT } else { theme::TEXT_MUTED };
            let arrow = if sorting.ascending { Icon::ChevronUp } else { Icon::ChevronDown };
            let arrow_y = area.y + (area.h - SMALL) / 2;
            match column {
                // The sizes are in a line at their right ends, and so is
                // their heading.
                Column::Size => {
                    let x = size_right - font::text_width(label);
                    painter.text(x, text_y(area), label, color);
                    if sorted {
                        painter.icon(arrow, icons::SMALL, x - SMALL - 2, arrow_y, theme::TEXT_MUTED);
                    }
                }
                Column::Name | Column::Modified => {
                    let x = if column == Column::Name { area.x + 14 } else { area.x };
                    let after = painter.text(x, text_y(area), label, color);
                    if sorted {
                        painter.icon(arrow, icons::SMALL, after + 4, arrow_y, theme::TEXT_MUTED);
                    }
                }
            }
        }
    }

    /// Brings the window up to date with the list.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.arrange();
        let title = format!("{} - {TITLE}", self.model.title());
        if title != self.title {
            self.window.set_title(&title);
            test_line!("explorer", "title: {title}");
            self.title = title;
        }
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if cfg!(feature = "test-mirror") {
            let sorting = self.model.sorting();
            let holds = match self.model.error() {
                Some(error) => format!("cannot be shown ({error})"),
                None => self.model.status(),
            };
            let told = format!(
                "{}: {holds}, selected {}, search {:?}, by {} {}, top {}, status {:?}",
                self.model.folder(),
                self.model.selected_entry().map_or("nothing", |entry| entry.name.as_str()),
                self.model.search(),
                column_name(sorting.column),
                if sorting.ascending { "up" } else { "down" },
                self.model.top(),
                self.message
            );
            if told != self.told {
                test_line!("explorer", "{told}");
                self.told = told;
            }
            let names: Vec<&str> = self.model.entries().iter().take(12).map(|entry| entry.name.as_str()).collect();
            let list = names.join(", ");
            if list != self.told_list {
                test_line!("explorer", "shows: {list}");
                self.told_list = list;
            }
        }
    }

    // --- The disk ----------------------------------------------------------

    /// Does something with the list that reads the disk.
    fn with_disk(&mut self, read: impl FnOnce(&mut Explorer, &mut Disk)) {
        // Asked first: a change that comes in the middle must not be missed.
        self.generation = fs::generation();
        read(&mut self.model, &mut Disk);
        self.read_at = time::uptime_ms();
        self.read_clock();
        self.stale = true;
    }

    fn read_clock(&mut self) {
        self.now = fs::clock();
        self.clock_at = time::uptime_ms();
    }

    /// Reads the folder again.
    fn sync(&mut self) {
        self.with_disk(|model, disk| model.refresh(disk));
    }

    /// Looks whether something else changed the disk, or the day, and shows
    /// what is there now.
    fn follow_disk(&mut self) {
        let now = time::uptime_ms();
        if fs::generation() != self.generation && now.saturating_sub(self.read_at) >= SETTLE_MS {
            self.sync();
        } else if now.saturating_sub(self.clock_at) >= CLOCK_MS {
            let day = self.now.day;
            self.read_clock();
            self.stale |= self.now.day != day;
        }
    }

    /// Does something that can take a while: the status bar says what, and
    /// what the user types and clicks in the meantime is not kept for
    /// later. The work is told to stop when the window has to close.
    fn busy<R>(&mut self, what: &str, work: impl FnOnce(&mut dyn Files, &mut dyn FnMut() -> bool) -> R) -> R {
        self.message = String::from(what);
        self.stale = true;
        self.refresh();
        let window = self.window.clone();
        // What the window has to know about afterwards all the same.
        let mut kept: Vec<WindowEvent> = Vec::new();
        let mut stopped = false;
        let mut go_on = || {
            while let Some(event) = window.poll_event() {
                match event {
                    WindowEvent::Close | WindowEvent::CloseRequest => {
                        kept.push(event);
                        stopped = true;
                    }
                    WindowEvent::Resized | WindowEvent::Focus(_) => {
                        kept.retain(|other| core::mem::discriminant(other) != core::mem::discriminant(&event));
                        kept.push(event);
                    }
                    _ => {}
                }
            }
            !stopped
        };
        let result = work(&mut Disk, &mut go_on);
        for event in kept.into_iter().rev() {
            window.unread(event);
        }
        self.message.clear();
        self.stale = true;
        result
    }

    // --- Questions ---------------------------------------------------------

    /// Shows a dialog over the window. Returns the number of the button the
    /// user chose, and what the text field of the dialog held.
    fn ask(&mut self, mut dialog: Dialog) -> (usize, String) {
        self.arrange();
        let window = self.window.clone();
        let choice = dialog.run(&window, &mut |canvas| self.paint(canvas));
        // The window is the program's own again.
        self.drag = Drag::Nothing;
        self.hover = Target::Nothing;
        self.scrollbar.release();
        self.search.release();
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.stale = true;
        (choice, dialog.value())
    }

    fn tell(&mut self, title: &str, text: &str) {
        self.ask(Dialog::message(title, text).warning());
    }

    /// Asks for a name until the user gives one that can be used, or gives
    /// up. `stem` selects the name without its ending, which is what one
    /// mostly wants to type over.
    fn ask_name(&mut self, title: &str, text: &str, offered: &str, action: &'static str, stem: bool) -> Option<String> {
        let mut offered = String::from(offered);
        loop {
            let mut dialog = Dialog::prompt(title, text, &offered, action);
            if stem {
                dialog = dialog.select_first(names::split(&offered).0.chars().count());
            }
            let (choice, typed) = self.ask(dialog);
            if choice != 0 {
                return None;
            }
            let name = String::from(typed.trim());
            match names::check(&name) {
                Ok(()) => return Some(name),
                Err(why) => {
                    self.tell("This name cannot be used", why);
                    offered = name;
                }
            }
        }
    }

    // --- Going places -------------------------------------------------------

    /// After another folder is shown.
    fn moved(&mut self) {
        self.search.set_text("");
        self.search.set_focused(false);
        self.message.clear();
    }

    fn go_to(&mut self, folder: &str) {
        self.with_disk(|model, disk| model.go_to(folder, disk));
        self.moved();
    }

    fn go_back(&mut self) {
        if self.model.can_go_back() {
            self.with_disk(|model, disk| {
                model.go_back(disk);
            });
            self.moved();
        }
    }

    fn go_up(&mut self) {
        if self.model.can_go_up() {
            self.with_disk(|model, disk| {
                model.go_up(disk);
            });
            self.moved();
        }
    }

    /// The text of the search box changed.
    fn searched(&mut self) {
        self.model.set_search(&self.search.text());
        self.message.clear();
        self.stale = true;
    }

    fn clear_search(&mut self) {
        self.search.set_text("");
        self.searched();
    }

    /// Shows a folder in a window of its own.
    fn open_window(&mut self, folder: &str) {
        if let Err(error) = apps::launch(Kind::FileExplorer, Some(String::from(folder))) {
            self.tell("Another window could not be opened", &format!("The folder was not opened: {error}."));
        }
    }

    // --- Doing things with files ---------------------------------------------

    /// The selected entry and its full path.
    fn chosen(&self) -> Option<(Metadata, String)> {
        Some((self.model.selected_entry()?.clone(), self.model.selected_path()?))
    }

    /// Like [`Self::chosen`], and says so if nothing is selected.
    fn chosen_or_say(&mut self) -> Option<(Metadata, String)> {
        let chosen = self.chosen();
        if chosen.is_none() {
            self.message = String::from("Select a file or a folder first.");
            self.stale = true;
        }
        chosen
    }

    fn open_selected(&mut self) {
        let Some((entry, target)) = self.chosen() else {
            return;
        };
        if entry.is_dir {
            self.go_to(&target);
            return;
        }
        // What a file is shows in what it holds, not in its name.
        let name = &entry.name;
        let mut sample = alloc::vec![0u8; SAMPLE_BYTES];
        let count = match fs::read_at(&target, 0, &mut sample) {
            Ok(count) => count,
            Err(error) => {
                self.tell("The file could not be opened", &format!("{name} could not be read. {}", widgets::explain(error)));
                self.sync();
                return;
            }
        };
        if !words::looks_like_text(&sample[..count]) {
            test_line!("explorer", "cannot open {target}");
            let text = match FileKind::of(name, false) {
                FileKind::Picture => format!("{name} is a picture. DuffOS cannot show pictures yet."),
                _ => format!("{name} is not a text file. DuffOS can only open text files so far."),
            };
            self.ask(Dialog::message("This file cannot be opened yet", &text));
            return;
        }
        match apps::launch(Kind::Notepad, Some(target)) {
            Ok(_) => {
                self.message = format!("Opened {name} in Notepad.");
                self.stale = true;
            }
            Err(error) => self.tell("Notepad could not be started", &format!("{name} was not opened: {error}.")),
        }
    }

    /// Makes a folder or an empty text file in the folder that is shown,
    /// with a name the user is asked for.
    fn create(&mut self, folder: bool) {
        let here = String::from(self.model.folder());
        let (title, question, wanted) = if folder {
            ("New folder", "Name of the new folder:", "New folder")
        } else {
            ("New text file", "Name of the new text file:", "New text file.txt")
        };
        let mut offered = names::free(wanted, &mut |name| ops::exists(&mut Disk, &path::join(&here, name)));
        loop {
            let Some(typed) = self.ask_name(title, question, &offered, "Create", !folder) else {
                return;
            };
            let name = if folder { typed } else { names::with_text_ending(&typed) };
            let target = path::join(&here, &name);
            if ops::exists(&mut Disk, &target) {
                self.tell(
                    "This name is taken",
                    &format!("There is already something called {name} in this folder. Choose another name."),
                );
                offered = name;
                continue;
            }
            let made = if folder { fs::create_dir(&target) } else { fs::write(&target, &[], WriteMode::Replace) };
            match made {
                Ok(()) => {
                    test_line!("explorer", "made {target}");
                    // The new thing is shown whatever was searched for.
                    self.search.set_text("");
                    self.model.set_search("");
                    self.sync();
                    self.model.select_name(&name);
                    self.message = format!("Made {name}.");
                }
                Err(error) => {
                    self.sync();
                    self.tell("That did not work", &format!("{name} could not be made. {}", widgets::explain(error)));
                }
            }
            return;
        }
    }

    fn rename(&mut self) {
        let Some((entry, source)) = self.chosen_or_say() else {
            return;
        };
        let here = String::from(self.model.folder());
        let question = format!("New name for {}:", entry.name);
        let mut offered = entry.name.clone();
        loop {
            let Some(name) = self.ask_name("Rename", &question, &offered, "Rename", !entry.is_dir) else {
                return;
            };
            if name == entry.name {
                return;
            }
            let target = path::join(&here, &name);
            // The same name in other letters is no other thing.
            if !name.eq_ignore_ascii_case(&entry.name) && ops::exists(&mut Disk, &target) {
                self.tell(
                    "This name is taken",
                    &format!("There is already something called {name} in this folder. Choose another name."),
                );
                offered = name;
                continue;
            }
            let renamed = fs::rename(&source, &target);
            self.sync();
            match renamed {
                Ok(()) => {
                    test_line!("explorer", "renamed {source} to {target}");
                    self.model.select_name(&name);
                    self.message = format!("{} is called {name} now.", entry.name);
                }
                Err(error) => self.tell(
                    "The name was not changed",
                    &format!("{} could not be renamed. {}", entry.name, widgets::explain(error)),
                ),
            }
            return;
        }
    }

    fn delete(&mut self) {
        let Some((entry, target)) = self.chosen_or_say() else {
            return;
        };
        let name = &entry.name;
        let (title, text) = if entry.is_dir {
            let inside = match ops::measure(&mut Disk, &target) {
                Ok(measure) if measure.files + measure.folders > 0 => {
                    format!(" and everything in it ({})", contents(measure).to_lowercase())
                }
                _ => String::new(),
            };
            (
                "Delete this folder?",
                format!("Do you want to delete the folder {name}{inside}? It cannot be brought back."),
            )
        } else {
            (
                "Delete this file?",
                format!("Do you want to delete {name}? It cannot be brought back."),
            )
        };
        if self.ask(Dialog::confirm(title, &text, &["Delete", "Cancel"]).warning()).0 != 0 {
            return;
        }
        let result = self.busy(&format!("Deleting {name}..."), |files, go_on| ops::remove(files, &target, go_on));
        self.sync();
        match result {
            Ok(()) => {
                test_line!("explorer", "deleted {target}");
                self.message = format!("Deleted {name}.");
            }
            Err(Halt::Stopped) => {}
            Err(Halt::Error(error)) => self.tell(
                "Not everything was deleted",
                &format!("{name} could not be deleted. {}", widgets::explain(error)),
            ),
        }
    }

    /// Remembers the selected entry for pasting: as a copy, or to be moved.
    fn copy(&mut self, cut: bool) {
        let Some((entry, target)) = self.chosen_or_say() else {
            return;
        };
        clipboard::set_files(alloc::vec![target], cut);
        self.message = if cut {
            format!("{} moves to where you paste it.", entry.name)
        } else {
            format!("Copied {}. Paste it where you want the copy.", entry.name)
        };
        self.stale = true;
    }

    fn paste(&mut self) {
        let Some((sources, cut)) = clipboard::files() else {
            self.message = String::from("There is nothing to paste. Copy or cut a file or a folder first.");
            self.stale = true;
            return;
        };
        let here = String::from(self.model.folder());
        let what = if cut { "Moving..." } else { "Copying..." };
        let result = self.busy(what, |files, go_on| ops::paste(files, &sources, cut, &here, go_on));
        self.search.set_text("");
        self.model.set_search("");
        self.sync();
        match result {
            Ok(pasted) => {
                test_line!("explorer", "pasted {} into {here}", pasted.join(", "));
                // What was cut has arrived, and is not pasted a second time.
                if cut && clipboard::files().is_some_and(|(now, _)| now == sources) {
                    clipboard::take();
                }
                if let Some(first) = pasted.first() {
                    self.model.select_name(first);
                }
                self.message = match (pasted.as_slice(), cut) {
                    ([one], true) => format!("Moved {one} here."),
                    ([one], false) => format!("Pasted {one}."),
                    (many, _) => format!("Pasted {} things.", many.len()),
                };
            }
            Err((_, Halt::Stopped)) => {}
            Err((source, Halt::Error(error))) => {
                let name = path::file_name(&source).unwrap_or(&source);
                let text = match error {
                    FsError::AlreadyExists => format!(
                        "There is already something called {name} in this folder. Give one of the two another name first."
                    ),
                    FsError::NotFound => format!("{name} is not where it was any more."),
                    other => format!(
                        "{name} could not be {} here. {}",
                        if cut { "moved" } else { "copied" },
                        widgets::explain(other)
                    ),
                };
                self.tell(if cut { "Nothing was moved" } else { "Nothing was copied" }, &text);
            }
        }
    }

    /// Shows what there is to know about the selected entry, or about the
    /// folder that is shown if nothing is selected.
    fn properties(&mut self) {
        let (entry, target) = match self.chosen() {
            Some((entry, target)) => (Some(entry), target),
            None => (None, String::from(self.model.folder())),
        };
        let mut facts: Vec<(&str, String)> = Vec::new();
        if target == path::ROOT {
            // The disk as a whole.
            facts.push(("Name", String::from(Place::Computer.label())));
            facts.push(("Kind", String::from("Disk")));
            match self.busy("Counting...", |files, _| ops::measure(files, &target)) {
                Ok(measure) => facts.push(("Contains", contents(measure))),
                Err(error) => facts.push(("Contains", String::from(widgets::explain(error)))),
            }
            if let Ok(info) = fs::info() {
                facts.push(("Disk size", words::size(info.total_bytes)));
                facts.push(("Free space", words::size(info.free_bytes)));
            }
        } else {
            let found = match entry {
                Some(entry) => Ok(entry),
                None => fs::metadata(&target),
            };
            let found = match found {
                Ok(found) => found,
                Err(error) => {
                    self.sync();
                    self.tell("Nothing to show", widgets::explain(error));
                    return;
                }
            };
            facts.push(("Name", found.name.clone()));
            facts.push(("Kind", String::from(FileKind::of(&found.name, found.is_dir).label())));
            facts.push(("Location", way_to(path::parent(&target)).join(" > ")));
            if found.is_dir {
                match self.busy("Counting...", |files, _| ops::measure(files, &target)) {
                    Ok(measure) => {
                        facts.push(("Contains", contents(measure)));
                        facts.push(("Size", both_sizes(measure.bytes)));
                    }
                    Err(error) => facts.push(("Contains", String::from(widgets::explain(error)))),
                }
            } else {
                facts.push(("Size", both_sizes(found.size)));
            }
            facts.push(("Modified", words::long_date(found.modified)));
        }
        self.ask(Dialog::facts("Properties", &facts));
    }

    // --- Menus -------------------------------------------------------------

    fn popup(&mut self, x: i32, y: i32, items: Vec<MenuItem>) {
        self.menu_for_search = false;
        self.window.popup_menu(x, y, items);
        self.stale = true;
    }

    /// The menu for an entry of the list.
    fn entry_menu(&self, entry: &Metadata) -> Vec<MenuItem> {
        let mut items = alloc::vec![MenuItem::new(OPEN, "Open").shortcut("Enter")];
        if entry.is_dir {
            items.push(MenuItem::new(OPEN_WINDOW, "Open in a new window"));
        }
        items.extend([
            MenuItem::separator(),
            MenuItem::new(CUT, "Cut").shortcut("Ctrl+X"),
            MenuItem::new(COPY, "Copy").shortcut("Ctrl+C"),
            MenuItem::separator(),
            MenuItem::new(RENAME, "Rename...").shortcut("F2"),
            MenuItem::new(DELETE, "Delete...").shortcut("Del"),
            MenuItem::separator(),
            MenuItem::new(PROPERTIES, "Properties").shortcut("Alt+Enter"),
        ]);
        items
    }

    /// The menu for the folder that is shown.
    fn folder_menu(&self) -> Vec<MenuItem> {
        let usable = self.model.error().is_none();
        alloc::vec![
            MenuItem::new(NEW_FOLDER, "New folder...")
                .shortcut("Ctrl+Shift+N")
                .icon(Icon::Folder)
                .enabled(usable),
            MenuItem::new(NEW_TEXT_FILE, "New text file...")
                .icon(Icon::TextFile)
                .enabled(usable),
            MenuItem::separator(),
            MenuItem::new(PASTE, "Paste")
                .shortcut("Ctrl+V")
                .enabled(usable && clipboard::has_files()),
            MenuItem::separator(),
            MenuItem::new(REFRESH, "Refresh").shortcut("F5"),
            MenuItem::new(PROPERTIES, "Properties").shortcut("Alt+Enter"),
        ]
    }

    fn sort_menu(&self) -> Vec<MenuItem> {
        alloc::vec![
            MenuItem::new(SORT_NAME, "Sort by name"),
            MenuItem::new(SORT_SIZE, "Sort by size"),
            MenuItem::new(SORT_MODIFIED, "Sort by date modified"),
        ]
    }

    fn place_menu(&self, index: usize) -> Vec<MenuItem> {
        alloc::vec![
            MenuItem::new(PLACE_OPEN + index as u16, "Open"),
            MenuItem::new(PLACE_WINDOW + index as u16, "Open in a new window"),
        ]
    }

    fn open_new_menu(&mut self) {
        let layout = self.layout();
        let items = alloc::vec![
            MenuItem::new(NEW_FOLDER, "Folder...").shortcut("Ctrl+Shift+N").icon(Icon::Folder),
            MenuItem::new(NEW_TEXT_FILE, "Text file...").icon(Icon::TextFile),
        ];
        self.popup(layout.new.x, layout.new.bottom() + 2, items);
        self.new_open = true;
    }

    fn command(&mut self, id: u16) {
        let place = |base: u16| Place::ALL.get(id.wrapping_sub(base) as usize).map(|place| place.path());
        match id {
            OPEN => self.open_selected(),
            OPEN_WINDOW => {
                if let Some((_, target)) = self.chosen() {
                    self.open_window(&target);
                }
            }
            CUT => self.copy(true),
            COPY => self.copy(false),
            PASTE => self.paste(),
            RENAME => self.rename(),
            DELETE => self.delete(),
            PROPERTIES => self.properties(),
            NEW_FOLDER => self.create(true),
            NEW_TEXT_FILE => self.create(false),
            REFRESH => {
                self.sync();
                self.message.clear();
            }
            SORT_NAME => self.model.sort_by(Column::Name),
            SORT_SIZE => self.model.sort_by(Column::Size),
            SORT_MODIFIED => self.model.sort_by(Column::Modified),
            _ => {
                if let Some(folder) = place(PLACE_OPEN) {
                    self.go_to(folder);
                } else if let Some(folder) = place(PLACE_WINDOW) {
                    self.open_window(folder);
                }
            }
        }
        self.stale = true;
    }

    // --- Keyboard and mouse --------------------------------------------------

    fn key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.ctrl && !key.modifiers.alt;
        let alt = key.modifiers.alt && !key.modifiers.ctrl;
        let shift = key.modifiers.shift;
        self.stale = true;
        if self.search.is_focused() && !alt {
            match key.key {
                Key::Escape => {
                    self.clear_search();
                    self.search.set_focused(false);
                }
                // On to the list, with what was found.
                Key::Enter | Key::Down | Key::Tab => {
                    self.search.set_focused(false);
                    if self.model.selected().is_none() {
                        self.model.move_selection(1);
                    }
                }
                _ => {
                    if self.search.key(&key) == Edited::Text {
                        self.searched();
                    }
                }
            }
            return;
        }
        let page = self.model.rows().saturating_sub(1).max(1) as isize;
        match key.key {
            Key::Up if alt => self.go_up(),
            Key::Left if alt => self.go_back(),
            Key::Enter if alt => self.properties(),
            _ if alt => {}
            Key::Up => self.model.move_selection(-1),
            Key::Down => self.model.move_selection(1),
            Key::PageUp => self.model.move_selection(-page),
            Key::PageDown => self.model.move_selection(page),
            Key::Home => self.model.select(Some(0)),
            Key::End => self.model.select(self.model.entries().len().checked_sub(1)),
            Key::Enter => self.open_selected(),
            Key::Backspace => self.go_up(),
            Key::Delete => self.delete(),
            Key::Function(2) => self.rename(),
            Key::Function(5) => self.command(REFRESH),
            Key::Escape if !self.model.search().is_empty() => self.clear_search(),
            Key::Escape => {
                self.model.select(None);
                self.message.clear();
            }
            Key::Tab => self.search.set_focused(true),
            Key::Character('c') if ctrl => self.copy(false),
            Key::Character('x') if ctrl => self.copy(true),
            Key::Character('v') if ctrl => self.paste(),
            Key::Character('n') if ctrl && shift => self.create(true),
            Key::Character('f') if ctrl => {
                self.search.set_focused(true);
                self.search.select_all();
            }
            // Typing looks for something.
            _ if !ctrl && key.character.is_some_and(|typed| !typed.is_control()) => {
                self.search.set_focused(true);
                if self.search.key(&key) == Edited::Text {
                    self.searched();
                }
            }
            _ => {}
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8, extend: bool, new_closed: bool) {
        let target = self.target_at(x, y);
        if target == Target::Search {
            self.search.set_focused(true);
            match button {
                MouseButton::Left => {
                    self.search.press(x, clicks, extend);
                    self.drag = Drag::Search;
                }
                MouseButton::Right => {
                    let items = self.search.menu_items();
                    self.popup(x, y, items);
                    self.menu_for_search = true;
                }
                MouseButton::Middle => {}
            }
            self.stale = true;
            return;
        }
        // The list has the keyboard from here on.
        if self.search.is_focused() {
            self.search.set_focused(false);
            self.stale = true;
        }
        match (button, target) {
            // A press on the button whose menu is open puts the menu away,
            // and that has happened already.
            (MouseButton::Left, Target::New) => {
                if !new_closed {
                    self.open_new_menu();
                }
            }
            (MouseButton::Left, Target::Back | Target::Up | Target::Place(_) | Target::Header(_)) => {
                self.drag = Drag::Button(target);
                self.hover = target;
                self.stale = true;
            }
            (MouseButton::Left, Target::Scrollbar) => {
                self.drag = Drag::Scroll;
                if let Some(top) = self.scrollbar.press(x, y) {
                    self.model.scroll_to(top);
                }
                self.stale = true;
            }
            (MouseButton::Left, Target::Row(index)) => {
                self.model.select(Some(index));
                self.message.clear();
                self.stale = true;
                if clicks == 2 {
                    self.open_selected();
                }
            }
            (MouseButton::Left, Target::List) => {
                self.model.select(None);
                self.message.clear();
                self.stale = true;
            }
            (MouseButton::Right, Target::Row(index)) => {
                self.model.select(Some(index));
                if let Some(entry) = self.model.selected_entry().cloned() {
                    let items = self.entry_menu(&entry);
                    self.popup(x, y, items);
                }
            }
            (MouseButton::Right, Target::Place(index)) => {
                let items = self.place_menu(index);
                self.popup(x, y, items);
            }
            (MouseButton::Right, Target::Header(_)) => {
                let items = self.sort_menu();
                self.popup(x, y, items);
            }
            // Everywhere else, the menu is about the folder that is shown.
            (MouseButton::Right, _) => {
                if target == Target::List {
                    self.model.select(None);
                }
                let items = self.folder_menu();
                self.popup(x, y, items);
            }
            _ => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        match self.drag {
            Drag::Scroll => {
                if let Some(top) = self.scrollbar.drag(x, y) {
                    self.model.scroll_to(top);
                    self.stale = true;
                }
            }
            Drag::Search => {
                self.search.drag(x);
                self.stale = true;
            }
            Drag::Button(_) | Drag::Nothing => {
                let hover = self.target_at(x, y);
                if hover != self.hover {
                    // Only what looks different under the pointer.
                    let shows = |target: Target| !matches!(target, Target::Nothing | Target::List | Target::Search);
                    self.stale |= shows(hover) || shows(self.hover);
                    self.hover = hover;
                }
                self.window
                    .set_cursor(if hover == Target::Search { Cursor::Text } else { Cursor::Arrow });
            }
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        let drag = core::mem::replace(&mut self.drag, Drag::Nothing);
        self.scrollbar.release();
        self.search.release();
        match drag {
            Drag::Nothing => return,
            Drag::Button(target) if self.target_at(x, y) == target => match target {
                Target::Back => self.go_back(),
                Target::Up => self.go_up(),
                Target::Place(index) => self.go_to(Place::ALL[index].path()),
                Target::Header(column) => self.model.sort_by(column),
                _ => {}
            },
            _ => {}
        }
        self.stale = true;
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        let new_closed = core::mem::take(&mut self.new_closed);
        match event {
            // There is nothing here that could be lost.
            WindowEvent::Close | WindowEvent::CloseRequest => return Flow::End,
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => self.mouse_down(x, y, button, clicks, modifiers.shift, new_closed),
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => self.mouse_up(x, y),
            WindowEvent::MouseUp { .. } => {}
            WindowEvent::MouseLeave => {
                if self.hover != Target::Nothing {
                    self.hover = Target::Nothing;
                    self.stale = true;
                }
            }
            WindowEvent::Wheel { delta, .. } => {
                let top = self.model.top();
                self.model.scroll(delta as isize * WHEEL_ROWS);
                self.stale |= self.model.top() != top;
            }
            WindowEvent::Menu(chosen) => {
                self.new_closed = core::mem::take(&mut self.new_open);
                let for_search = core::mem::take(&mut self.menu_for_search);
                self.stale = true;
                if let Some(id) = chosen {
                    self.new_closed = false;
                    if for_search {
                        if self.search.menu(id) == Edited::Text {
                            self.searched();
                        }
                    } else {
                        self.command(id);
                    }
                }
            }
        }
        Flow::Go
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed. `open` is the folder to start with.
pub fn run(window: Arc<Window>, open: Option<String>) {
    let mut view = View::new(window, open.as_deref().unwrap_or(FIRST_FOLDER));
    loop {
        view.follow_disk();
        view.refresh();
        let Some(mut event) = view.window.next_event_timeout(WATCH_MS) else {
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if view.handle(event) == Flow::End {
                return;
            }
            match view.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}
