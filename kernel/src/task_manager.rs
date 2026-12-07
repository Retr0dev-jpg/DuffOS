//! Task Manager: the program behind the "Task Manager" window.
//!
//! Shows what runs: the programs, each with its window, and the tasks of
//! the system itself, with the share of the processor each of them had
//! during the last second. From here a program can be brought to the front,
//! and it can be ended: it is told to end, and if it has not after a few
//! seconds the kernel takes it off the scheduler (see
//! [`crate::apps::end_program`]).

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use duffos_kcore::keyboard::{Key, KeyEvent};

use crate::apps;
use crate::gui::canvas::{Canvas, Corners, Rect};
use crate::gui::desktop::{self, Command};
use crate::gui::font::{self, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::menu::MenuItem;
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;
use crate::gui::widgets::{self, Dialog, Look, Scrollbar, Touch};
use crate::gui::window::{MouseButton, Window, WindowEvent};
use crate::klog::test_line;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::task::{self, Activity, MAX_TASKS, TaskId, TaskInfo};
use crate::time;

/// Title of the window.
pub const TITLE: &str = "Task Manager";
/// What the log calls the program.
pub const NAME: &str = "task manager";
/// Size of the client area of a new window.
pub const SIZE: (usize, usize) = (600, 440);
/// The smallest client area the program can work with.
pub const MIN_SIZE: (usize, usize) = (480, 300);

/// How often the list is brought up to date.
const REFRESH_MS: u64 = 1000;
/// How soon after the window opened the list first says how the processor
/// is shared out: that takes two looks at the scheduler.
const FIRST_REFRESH_MS: u64 = 300;
/// A program that leaves what the user does to its window waiting for this
/// long is shown as not responding.
const NOT_RESPONDING_MS: u64 = 3000;

/// Blank space around the contents of the window.
const MARGIN: i32 = 16;
/// The three boxes at the top: processor, memory and tasks.
const TILE_HEIGHT: i32 = 62;
const TILE_GAP: i32 = 12;
/// Height of the line that names the columns of the table.
const HEADING: i32 = 26;
/// Height of a row of the table.
const ROW: i32 = theme::ROW_HEIGHT;
/// Room below the table, for the buttons.
const FOOTER: i32 = 12 + theme::CONTROL_HEIGHT + MARGIN;
/// Widths of the columns at the right of the name.
const KIND_WIDTH: i32 = 84;
const STATE_WIDTH: i32 = 128;
const SHARE_WIDTH: i32 = 88;
/// Rows the table moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;

/// The items of the menu of a row.
const MENU_SWITCH: u16 = 1;
const MENU_END: u16 = 2;

/// What a task is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// On the processor, or waiting for its turn.
    Running,
    /// Waiting for something to happen.
    Waiting,
    /// A program that has left its window alone for seconds.
    NotResponding,
    /// A program that was told to end and has not yet.
    Ending,
    /// Over, and not cleaned up after yet.
    Ended,
}

impl State {
    fn text(self) -> &'static str {
        match self {
            State::Running => "Running",
            State::Waiting => "Waiting",
            State::NotResponding => "Not responding",
            State::Ending => "Ending",
            State::Ended => "Ended",
        }
    }

    fn of(activity: Activity) -> Self {
        match activity {
            Activity::Running => State::Running,
            Activity::Waiting => State::Waiting,
            Activity::Ended => State::Ended,
        }
    }
}

/// A row of the table: a program, or a task of the system.
struct Row {
    task: TaskId,
    /// The window of a program; a task of the system has none.
    window: Option<u32>,
    icon: Icon,
    name: String,
    state: State,
    /// The share of the processor the task had, in tenths of a percent.
    share: u32,
    /// The program holds work that is not saved.
    unsaved: bool,
}

impl Row {
    /// What tells this row from every other, also after the list changed.
    fn key(&self) -> (TaskId, Option<u32>) {
        (self.task, self.window)
    }
}

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    List,
    SwitchTo,
    EndTask,
}

/// What the pointer can be over, and pressed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Nothing,
    Row(usize),
    Scroll,
    SwitchTo,
    EndTask,
}

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

struct TaskManager {
    window: Arc<Window>,
    size: (i32, i32),
    focused: bool,
    focus: Focus,
    hover: Part,
    /// What the left button went down on and is still held on.
    pressed: Part,
    rows: Vec<Row>,
    /// The row that is chosen.
    cursor: usize,
    /// The first row that shows.
    top: usize,
    scroll: Scrollbar,
    /// The window of the row a menu is open for.
    menu_for: Option<u32>,
    /// The scheduler's tasks as they were at the last look, and the
    /// time-stamp counter of that moment.
    before: [Option<TaskInfo>; MAX_TASKS],
    before_at: u64,
    /// The share of the processor the task in each slot of the scheduler
    /// had between the last two looks, in tenths of a percent.
    shares: [u32; MAX_TASKS],
    /// The share of the processor that was in use, in tenths of a percent.
    busy: u32,
    stale: bool,
    /// What the tests were last told.
    told: String,
}

impl TaskManager {
    fn new(window: Arc<Window>) -> Self {
        let (width, height) = window.size();
        let (before, before_at) = task::snapshot();
        let mut this = Self {
            window,
            size: (width as i32, height as i32),
            focused: true,
            focus: Focus::List,
            hover: Part::Nothing,
            pressed: Part::Nothing,
            rows: Vec::new(),
            cursor: 0,
            top: 0,
            scroll: Scrollbar::new(true),
            menu_for: None,
            before,
            before_at,
            shares: [0; MAX_TASKS],
            busy: 0,
            stale: true,
            told: String::new(),
        };
        this.list(&before);
        this
    }

    // --- What runs ------------------------------------------------------------

    /// Looks at the scheduler and works out how the processor was shared
    /// out since the last look.
    fn measure(&mut self) {
        let (tasks, at) = task::snapshot();
        let elapsed = at.wrapping_sub(self.before_at).max(1);
        let mut idle = 0;
        for (slot, info) in tasks.iter().enumerate() {
            self.shares[slot] = info.map_or(0, |info| {
                // A task that began in between has had all of its time
                // since the last look.
                let earlier = self.before[slot]
                    .filter(|old| old.name == info.name && old.cpu_time <= info.cpu_time)
                    .map_or(0, |old| old.cpu_time);
                let used = (info.cpu_time - earlier).min(elapsed);
                (used.saturating_mul(1000) / elapsed) as u32
            });
            if info.is_some_and(|info| info.idle) {
                idle = self.shares[slot];
            }
        }
        self.busy = 1000 - idle.min(1000);
        self.before = tasks;
        self.before_at = at;
        self.list(&tasks);
    }

    /// Looks at what runs without measuring anything: for the moment after
    /// something was changed from here.
    fn look_again(&mut self) {
        let (tasks, _) = task::snapshot();
        self.list(&tasks);
    }

    /// Makes the rows of the table: the programs in the order they were
    /// started in, then the tasks of the system.
    fn list(&mut self, tasks: &[Option<TaskInfo>; MAX_TASKS]) {
        let chosen = self.rows.get(self.cursor).map(Row::key);
        let programs = apps::programs();
        let mut rows = Vec::with_capacity(MAX_TASKS);
        for program in &programs {
            let slot = program.task.index();
            let state = if program.ending {
                State::Ending
            } else if program.unanswered_ms >= NOT_RESPONDING_MS {
                State::NotResponding
            } else {
                // A program that was started a moment ago is not in the
                // scheduler's list yet.
                tasks.get(slot).copied().flatten().map_or(State::Running, |info| State::of(info.activity))
            };
            rows.push(Row {
                task: program.task,
                window: Some(program.window),
                icon: program.kind.icon(),
                name: program.title.clone(),
                state,
                share: self.shares.get(slot).copied().unwrap_or(0),
                unsaved: program.unsaved,
            });
        }
        for info in tasks.iter().flatten() {
            if programs.iter().any(|program| program.task == info.id) {
                continue;
            }
            rows.push(Row {
                task: info.id,
                window: None,
                icon: Icon::Computer,
                name: String::from(info.name),
                state: State::of(info.activity),
                share: self.shares[info.id.index()],
                unsaved: false,
            });
        }
        self.rows = rows;
        // The row that was chosen stays chosen wherever it is now; if it is
        // gone, the one that took its place is.
        if let Some(index) = chosen.and_then(|chosen| self.rows.iter().position(|row| row.key() == chosen)) {
            self.cursor = index;
        }
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        // The keyboard cannot stay on a button that does nothing any more.
        match self.focus {
            Focus::SwitchTo if !self.can_switch() => self.focus = Focus::List,
            Focus::EndTask if !self.can_end() => self.focus = Focus::List,
            _ => {}
        }
        self.stale = true;
    }

    fn chosen(&self) -> Option<&Row> {
        self.rows.get(self.cursor)
    }

    /// Whether the chosen row is a program whose window can come to the
    /// front: any but this one.
    fn can_switch(&self) -> bool {
        self.chosen()
            .and_then(|row| row.window)
            .is_some_and(|window| window != self.window.id())
    }

    /// Whether the chosen row can be ended: a program that is not ending
    /// already. The tasks of the system stay.
    fn can_end(&self) -> bool {
        self.chosen().is_some_and(|row| row.window.is_some() && row.state != State::Ending)
    }

    // --- Layout -------------------------------------------------------------

    fn tile_rect(&self, index: i32) -> Rect {
        let width = (self.size.0 - 2 * MARGIN - 2 * TILE_GAP) / 3;
        Rect::new(MARGIN + index * (width + TILE_GAP), MARGIN, width, TILE_HEIGHT)
    }

    /// The table, with its line around it.
    fn table_rect(&self) -> Rect {
        let top = MARGIN + TILE_HEIGHT + 12;
        Rect::new(
            MARGIN,
            top,
            self.size.0 - 2 * MARGIN,
            (self.size.1 - top - FOOTER).max(HEADING + ROW + 2),
        )
    }

    /// The part of the table the rows are in.
    fn body_rect(&self) -> Rect {
        let table = self.table_rect();
        Rect::new(table.x + 1, table.y + 1 + HEADING, table.w - 2, table.h - 2 - HEADING)
    }

    /// Rows that fit.
    fn visible_rows(&self) -> usize {
        (self.body_rect().h / ROW).max(1) as usize
    }

    fn row_rect(&self, row: usize) -> Rect {
        let body = self.body_rect();
        let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(body.x, body.y + (row as i32 - self.top as i32) * ROW, body.w - bar, ROW)
    }

    /// Where the columns are: the left edges of the name, the kind and the
    /// state, and the right edge of the share of the processor.
    fn columns(&self) -> (i32, i32, i32, i32) {
        let body = self.body_rect();
        let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
        let right = body.right() - bar - 12;
        let state = right - SHARE_WIDTH - STATE_WIDTH;
        (body.x + 10, state - KIND_WIDTH, state, right)
    }

    fn end_rect(&self) -> Rect {
        let width = widgets::button_width("End task");
        Rect::new(
            self.size.0 - MARGIN - width,
            self.size.1 - MARGIN - theme::CONTROL_HEIGHT,
            width,
            theme::CONTROL_HEIGHT,
        )
    }

    fn switch_rect(&self) -> Rect {
        let width = widgets::button_width("Switch to");
        let end = self.end_rect();
        Rect::new(end.x - 8 - width, end.y, width, end.h)
    }

    fn part_at(&self, x: i32, y: i32) -> Part {
        if self.scroll.needed() && self.scroll.contains(x, y) {
            return Part::Scroll;
        }
        let body = self.body_rect();
        if body.contains(x, y) {
            let row = self.top + ((y - body.y) / ROW) as usize;
            if row < self.rows.len() && self.row_rect(row).contains(x, y) {
                return Part::Row(row);
            }
            return Part::Nothing;
        }
        if self.switch_rect().contains(x, y) {
            return Part::SwitchTo;
        }
        if self.end_rect().contains(x, y) {
            return Part::EndTask;
        }
        Part::Nothing
    }

    /// Brings the scroll bar of the table up to date.
    fn arrange(&mut self) {
        let visible = self.visible_rows();
        self.top = self.top.min(self.rows.len().saturating_sub(visible));
        let body = self.body_rect();
        self.scroll.set(
            Rect::new(body.right() - theme::SCROLLBAR, body.y, theme::SCROLLBAR, body.h),
            self.rows.len(),
            visible,
            self.top,
        );
    }

    /// Moves the table so that the chosen row shows.
    fn show_cursor(&mut self) {
        let visible = self.visible_rows();
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + visible {
            self.top = self.cursor + 1 - visible;
        }
    }

    // --- Painting -----------------------------------------------------------

    /// One of the boxes at the top: what it is about, how much of it there
    /// is, and, if `part` (in thousandths) is given, a bar that shows it.
    fn paint_tile(&self, painter: &mut Painter<'_, '_>, index: i32, label: &str, value: &str, part: Option<u64>) {
        let tile = self.tile_rect(index);
        painter.round(tile, theme::RADIUS_PANEL, theme::CHROME);
        painter.text_fitted(tile.x + 12, tile.y + 9, label, tile.w - 24, theme::TEXT_MUTED, Weight::Regular);
        painter.text_fitted(tile.x + 12, tile.y + 27, value, tile.w - 24, theme::TEXT, Weight::Bold);
        if let Some(part) = part {
            let track = Rect::new(tile.x + 12, tile.bottom() - 11, tile.w - 24, 4);
            painter.round(track, 2, theme::BORDER);
            let filled = (track.w as u64 * part.min(1000) / 1000) as i32;
            if filled > 0 {
                painter.round(Rect::new(track.x, track.y, filled.max(4), track.h), 2, theme::ACCENT);
            }
        }
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);

        let busy = format!("{} %", (self.busy + 5) / 10);
        self.paint_tile(&mut painter, 0, "Processor", &busy, Some(self.busy as u64));
        let (free, tracked) = phys::frame_counts();
        let used = tracked.saturating_sub(free) as u64;
        let mib = |frames: u64| frames * PAGE_SIZE / (1024 * 1024);
        let memory = format!("{} of {} MiB", mib(used), mib(tracked as u64));
        self.paint_tile(&mut painter, 1, "Memory", &memory, Some(used * 1000 / (tracked as u64).max(1)));
        let count = self.rows.len() as u64;
        let tasks = format!("{count} of {MAX_TASKS}");
        self.paint_tile(&mut painter, 2, "Tasks", &tasks, Some(count * 1000 / MAX_TASKS as u64));

        let table = self.table_rect();
        let on_list = self.focused && self.focus == Focus::List;
        let line = if on_list { theme::ACCENT } else { theme::BORDER };
        painter.panel(table, theme::RADIUS_CONTROL, theme::SURFACE, line);
        let heading = Rect::new(table.x + 1, table.y + 1, table.w - 2, HEADING);
        painter.round_corners(heading, theme::RADIUS_CONTROL - 1, theme::CHROME, Corners::TOP);
        painter.fill(Rect::new(heading.x, heading.bottom() - 1, heading.w, 1), theme::DIVIDER);
        let (name_x, kind_x, state_x, right) = self.columns();
        painter.text(name_x, text_y(heading), "Name", theme::TEXT_MUTED);
        painter.text(kind_x, text_y(heading), "Kind", theme::TEXT_MUTED);
        painter.text(state_x, text_y(heading), "State", theme::TEXT_MUTED);
        painter.text(right - font::text_width("Processor"), text_y(heading), "Processor", theme::TEXT_MUTED);

        let side = icons::SMALL as i32;
        for index in self.top..(self.top + self.visible_rows()).min(self.rows.len()) {
            let row = &self.rows[index];
            let area = self.row_rect(index);
            if index == self.cursor {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Part::Row(index) {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::HOVER);
            }
            let program = row.window.is_some();
            let tint = if program { theme::TEXT } else { theme::TEXT_MUTED };
            painter.icon(row.icon, icons::SMALL, name_x, area.y + (area.h - side) / 2, tint);
            let text_x = name_x + side + 8;
            painter.text_fitted(text_x, text_y(area), &row.name, kind_x - 10 - text_x, theme::TEXT, Weight::Regular);
            painter.text(kind_x, text_y(area), if program { "Program" } else { "System" }, theme::TEXT_MUTED);
            let color = match row.state {
                State::NotResponding => theme::DANGER,
                State::Running => theme::TEXT,
                State::Waiting | State::Ending | State::Ended => theme::TEXT_MUTED,
            };
            painter.text(state_x, text_y(area), row.state.text(), color);
            let share = format!("{}.{} %", row.share / 10, row.share % 10);
            painter.text(right - font::text_width(&share), text_y(area), &share, theme::TEXT);
        }
        if self.scroll.needed() {
            self.scroll.paint(&mut painter, self.hover == Part::Scroll);
        }

        let switch = self.switch_rect();
        let end = self.end_rect();
        let programs = self.rows.iter().filter(|row| row.window.is_some()).count();
        let system = self.rows.len() - programs;
        let summary = format!(
            "{programs} {}, {system} system {}",
            if programs == 1 { "program" } else { "programs" },
            if system == 1 { "task" } else { "tasks" }
        );
        painter.text_fitted(MARGIN, text_y(switch), &summary, switch.x - 12 - MARGIN, theme::TEXT_MUTED, Weight::Regular);
        let touch = Touch::new(self.hover == Part::SwitchTo, self.pressed == Part::SwitchTo)
            .disabled(!self.can_switch())
            .focused(self.focused && self.focus == Focus::SwitchTo);
        widgets::button(&mut painter, switch, "Switch to", Look::Plain, touch);
        let touch = Touch::new(self.hover == Part::EndTask, self.pressed == Part::EndTask)
            .disabled(!self.can_end())
            .focused(self.focused && self.focus == Focus::EndTask);
        widgets::button(&mut painter, end, "End task", Look::Plain, touch);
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
            // What stays the same from one look to the next: who is there,
            // and what is wrong with them, but not who has the processor.
            let name = |row: &Row| match (row.window, row.state) {
                (Some(window), State::NotResponding) => format!("{} (window {window}, not responding)", row.name),
                (Some(window), State::Ending) => format!("{} (window {window}, ending)", row.name),
                (Some(window), _) => format!("{} (window {window})", row.name),
                (None, _) => row.name.clone(),
            };
            let names = |program: bool| -> String {
                let names: Vec<String> =
                    self.rows.iter().filter(|row| row.window.is_some() == program).map(name).collect();
                names.join(", ")
            };
            let told = format!(
                "programs: {}; system: {}; on {}; keyboard on {:?}",
                names(true),
                names(false),
                self.chosen().map_or(String::from("nothing"), name),
                self.focus
            );
            if told != self.told {
                test_line!("taskmgr", "{told}");
                self.told = told;
            }
        }
    }

    // --- Doing things ---------------------------------------------------------

    /// Brings the window of the chosen program to the front.
    fn switch_to(&mut self) {
        if self.can_switch()
            && let Some(window) = self.chosen().and_then(|row| row.window)
        {
            desktop::post(Command::Raise(window));
        }
    }

    /// Ends the chosen program.
    fn end_task(&mut self) {
        if self.can_end()
            && let Some(window) = self.chosen().and_then(|row| row.window)
        {
            self.end_window(window);
        }
    }

    /// Ends the program of a window, after asking if work would be lost.
    fn end_window(&mut self, window: u32) {
        let Some(row) = self.rows.iter().find(|row| row.window == Some(window)) else {
            return;
        };
        if row.state == State::Ending {
            return;
        }
        if row.unsaved {
            // Without the mark for unsaved work some programs put in front
            // of their titles: the sentence says it.
            let text = format!(
                "\"{}\" holds work that is not saved. If the program is ended now, that work is lost.",
                row.name.trim_start_matches('*')
            );
            let mut dialog = Dialog::confirm("End task", &text, &["End task", "Cancel"]).warning();
            self.arrange();
            let own = self.window.clone();
            let answer = dialog.run(&own, &mut |canvas| self.paint(canvas));
            self.hover = Part::Nothing;
            self.pressed = Part::Nothing;
            self.scroll.release();
            self.stale = true;
            if answer != 0 {
                return;
            }
        }
        apps::end_program(window);
        self.look_again();
    }

    // --- Keyboard and mouse ---------------------------------------------------

    fn step_focus(&mut self, forward: bool) {
        let mut stops = vec![Focus::List];
        if self.can_switch() {
            stops.push(Focus::SwitchTo);
        }
        if self.can_end() {
            stops.push(Focus::EndTask);
        }
        let at = stops.iter().position(|stop| *stop == self.focus).unwrap_or(0);
        let next = if forward { (at + 1) % stops.len() } else { (at + stops.len() - 1) % stops.len() };
        self.focus = stops[next];
        self.stale = true;
    }

    fn key(&mut self, key: KeyEvent) {
        let activate = matches!(key.key, Key::Enter | Key::Character(' '));
        match (self.focus, key.key) {
            (_, Key::Tab) => self.step_focus(!key.modifiers.shift),
            (_, Key::Delete) => self.end_task(),
            (Focus::List, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End) => {
                let last = self.rows.len().saturating_sub(1);
                let page = self.visible_rows();
                self.cursor = match key.key {
                    Key::Up => self.cursor.saturating_sub(1),
                    Key::Down => (self.cursor + 1).min(last),
                    Key::PageUp => self.cursor.saturating_sub(page),
                    Key::PageDown => (self.cursor + page).min(last),
                    Key::Home => 0,
                    _ => last,
                };
                self.show_cursor();
                self.stale = true;
            }
            (Focus::List, Key::Enter) => self.switch_to(),
            (Focus::SwitchTo, _) if activate => self.switch_to(),
            (Focus::EndTask, _) if activate => self.end_task(),
            _ => {}
        }
    }

    fn scroll_to(&mut self, top: usize) {
        let last = self.rows.len().saturating_sub(self.visible_rows());
        let top = top.min(last);
        if top != self.top {
            self.top = top;
            self.stale = true;
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8) {
        let part = self.part_at(x, y);
        match button {
            MouseButton::Left => {
                self.pressed = part;
                self.stale = true;
                match part {
                    Part::Row(row) => {
                        self.focus = Focus::List;
                        self.cursor = row;
                        if clicks == 2 {
                            self.switch_to();
                        }
                    }
                    Part::Scroll => {
                        if let Some(top) = self.scroll.press(x, y) {
                            self.scroll_to(top);
                        }
                    }
                    Part::SwitchTo => {
                        if self.can_switch() {
                            self.focus = Focus::SwitchTo;
                        }
                    }
                    Part::EndTask => {
                        if self.can_end() {
                            self.focus = Focus::EndTask;
                        }
                    }
                    Part::Nothing => {}
                }
            }
            MouseButton::Right => {
                let Part::Row(row) = part else {
                    return;
                };
                self.focus = Focus::List;
                self.cursor = row;
                self.stale = true;
                // The tasks of the system have nothing to choose from.
                if let Some(window) = self.rows[row].window {
                    self.menu_for = Some(window);
                    self.window.popup_menu(
                        x,
                        y,
                        vec![
                            MenuItem::new(MENU_SWITCH, "Switch to").enabled(self.can_switch()),
                            MenuItem::new(MENU_END, "End task")
                                .shortcut("Delete")
                                .enabled(self.can_end()),
                        ],
                    );
                }
            }
            MouseButton::Middle => {}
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
        match (pressed, self.part_at(x, y)) {
            (Part::SwitchTo, Part::SwitchTo) => self.switch_to(),
            (Part::EndTask, Part::EndTask) => self.end_task(),
            _ => {}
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
                self.stale = true;
                if focused {
                    // Whatever was started or ended while the user was
                    // elsewhere is in the list before the next key arrives.
                    self.look_again();
                }
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown { x, y, button, clicks, .. } => self.mouse_down(x, y, button, clicks),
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
                if self.table_rect().contains(x, y) {
                    self.scroll_to(self.top.saturating_add_signed(delta as isize * WHEEL_ROWS));
                }
            }
            WindowEvent::Menu(choice) => {
                // The menu was for one program, whatever is chosen by now.
                match (choice, self.menu_for.take()) {
                    (Some(MENU_SWITCH), Some(window)) if window != self.window.id() => {
                        desktop::post(Command::Raise(window));
                    }
                    (Some(MENU_END), Some(window)) => self.end_window(window),
                    _ => {}
                }
            }
        }
        Flow::Go
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed. The list is brought up to date once a second.
pub fn run(window: Arc<Window>) {
    let mut manager = TaskManager::new(window);
    let ticks = |milliseconds: u64| milliseconds.div_ceil(time::MS_PER_TICK);
    let mut next = time::ticks() + ticks(FIRST_REFRESH_MS);
    loop {
        manager.refresh();
        let now = time::ticks();
        if now >= next {
            manager.measure();
            next = now + ticks(REFRESH_MS);
            continue;
        }
        let Some(mut event) = manager.window.next_event_timeout((next - now) * time::MS_PER_TICK) else {
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if manager.handle(event) == Flow::End {
                return;
            }
            match manager.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}
