//! Notices: what the system and the programs tell the user, in panels above
//! the taskbar.
//!
//! Anything in the kernel can tell something ([`notice`], [`notify`]), and so
//! can every program ([`notify_from`], behind a system call). What has been
//! told is kept here for all of them ([`TOLD`]); how long it is on the screen,
//! what makes room for what and which was missed is decided in
//! `duffos_desk::notices`. The desktop draws it, asks again as the time goes
//! by, and does what a click means. The list of everything that was told, which
//! a click on the clock opens, is in `history`.
//!
//! While the computer is locked, or nobody has signed in, a notice shows its title
//! and the program it is from, and not what it says: whoever comes by reads that much
//! and no more. It stands beside the panel of the system or not at all, and cannot be
//! clicked. All of them are in full again when that panel has gone.
//!
//! A notice of the system looks different from one of a program: that one has
//! the name and the picture of the program it is from, so that no program can
//! speak for the system.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;
use core::sync::atomic::{AtomicU8, Ordering};

use duffos_abi::Error;
use duffos_desk::notices::{KEPT, Kind, Limit, Notice, Notices, Welcome, Words};
use duffos_gfx::controls::wrap;
use duffos_guard::panel::STRIP;
use duffos_lang::{Moment, shown, tf, tr};
use duffos_registry::{Value, programs};
use duffos_registry::system::SHOW_NOTICES;

use super::geometry::Hit;
use super::tray::open_settings;
use super::{Command, Desktop, post};
use crate::apps::{self, Identity};
use crate::gui::canvas::Rect;
use crate::gui::font::{self, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::painter::Painter;
use crate::gui::theme;
use crate::klog::{log_info, log_ok, log_warn};
use crate::lang::moment;
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::user::Process;
use crate::{registry, settings, time};

/// Characters in a line of a notice on the screen.
const COLUMNS: usize = 44;
/// The most lines of the text of a notice. The longest that the system has to
/// say without a title, that a program was closed and why, fits into
/// [`BARE_LINES`] in every language there is.
const TEXT_LINES: usize = 6;
const BARE_LINES: usize = 8;
/// Height of a line.
const LINE: i32 = 20;
/// Blank space around the picture and the words.
const PADDING: i32 = 14;
/// Room at the right that is kept free for the cross.
const CROSS_ROOM: i32 = 16;
/// Side of the cross that puts a notice away, and its distance from the corner.
pub(super) const CROSS: i32 = 22;
const CROSS_INSET: i32 = 6;
/// Room beside the name of a program for the sign that something needs
/// attention.
const SIGN_ROOM: i32 = 8 + icons::SMALL as i32;
/// Distance of the notices from the edges of the part of the screen that
/// windows can use, and from each other.
const MARGIN: i32 = 16;
const GAP: i32 = 10;
/// While the computer is locked: distance from the buttons at the lower edge of the
/// screen, and the least there is to be between a notice and the panel. On the smallest
/// screen one notice finds room there.
const LOCKED_MARGIN: i32 = 6;
const LOCKED_GAP: i32 = 4;
/// What the system is called where the list names who tells something. The same
/// in every language.
pub(super) const SYSTEM: &str = "DuffOS";

/// What was told, and who told how much of late. The lock is held for a moment
/// each time, and no other lock is taken meanwhile.
static TOLD: Mutex<Told> = Mutex::new(
    "notices",
    Told {
        notices: Notices::new(),
        limit: Limit::new(),
    },
);

struct Told {
    notices: Notices<Source>,
    limit: Limit<Arc<Identity>>,
}

/// Whether the user wants to be disturbed, as the desktop was told last and the
/// registry does not know yet: one of the three below. The kernel's own task
/// writes it down, because that can take the disk a moment.
static ANSWER: AtomicU8 = AtomicU8::new(NO_ANSWER);
const NO_ANSWER: u8 = 0;
const DISTURB: u8 = 1;
const DO_NOT_DISTURB: u8 = 2;

/// What a notice of the system is about: a click shows it.
#[derive(Clone)]
enum Subject {
    /// A folder, in the File Explorer.
    Folder(String),
    /// A page of Settings.
    Page(&'static str),
    /// Something that Recovery can put right.
    Recovery,
}

/// Where a notice comes from.
pub(super) struct Source {
    /// The program that tells it; none if the system itself does.
    pub(super) sender: Option<Sender>,
    subject: Option<Subject>,
    /// What the clock showed.
    pub(super) at: Moment,
}

/// A program that tells something.
#[derive(Clone)]
pub(super) struct Sender {
    pub(super) program: Arc<Identity>,
    /// The number the program ran under: it alone can take the notice back.
    number: u32,
    /// The number of its window, if it has one.
    window: Option<u32>,
    /// What it wants to be told when the user clicks on the notice.
    argument: Option<String>,
}

/// Something that happened, for the user to know, in the language in use.
pub struct Notification<'a> {
    /// What happened, in a few words and without a full stop.
    pub title: &'a str,
    /// What there is to say about it, in whole sentences.
    pub text: &'a str,
}

/// Tells the user something in a small panel above the taskbar.
pub fn notice(text: &str) {
    tell(Kind::Info, Notification { title: "", text });
}

/// Tells the user that something happened: a notice with a title and a text.
/// Any task may call this.
pub fn notify(notification: Notification<'_>) {
    tell(Kind::Info, notification);
}

/// Like [`notify`], for something that needs attention, or that is wrong.
pub fn notify_as(kind: Kind, notification: Notification<'_>) {
    tell(kind, notification);
}

/// Like [`notify_as`], for something that is about a folder: a click on it shows that.
pub fn notify_with_folder(kind: Kind, notification: Notification<'_>, folder: String) {
    add(kind, notification.words(), None, Some(Subject::Folder(folder)));
}

/// Like [`notify`], for something that can be changed on a page of Settings: a click on it opens that.
pub fn notify_with_page(notification: Notification<'_>, page: &'static str) {
    add(Kind::Info, notification.words(), None, Some(Subject::Page(page)));
}

/// Like [`notify_as`], for something that Recovery can put right: a click on it opens that.
pub fn notify_with_recovery(kind: Kind, notification: Notification<'_>) {
    add(kind, notification.words(), None, Some(Subject::Recovery));
}

fn tell(kind: Kind, notification: Notification<'_>) {
    add(kind, notification.words(), None, None);
}

impl Notification<'_> {
    fn words(&self) -> Words {
        Words {
            title: String::from(self.title),
            text: String::from(self.text),
        }
    }
}

fn add(kind: Kind, words: Words, sender: Option<Sender>, subject: Option<Subject>) -> u32 {
    let source = Source { sender, subject, at: moment() };
    let number = TOLD.lock().notices.add(kind, words, source);
    post(Command::Notices);
    number
}

/// A program tells the user something, and wants to be told `argument` when the
/// user clicks on it. Answers the number of the notice.
pub fn notify_from(process: &Process, kind: Kind, words: Words, argument: Option<String>) -> Result<u32, Error> {
    let sender = Sender {
        program: apps::identity_of(process),
        number: process.id(),
        window: process.window_id(),
        argument,
    };
    if !TOLD.lock().limit.allows(sender.program.clone(), now()) {
        return Err(Error::Busy);
    }
    Ok(add(kind, words, Some(sender), None))
}

/// A program takes a notice back. `false` if there is none with this number
/// that is its own.
pub fn withdraw(process: &Process, number: u32) -> bool {
    let withdrawn = {
        let notices = &mut TOLD.lock().notices;
        let sender = notices.get(number).and_then(|notice| notice.about.sender.as_ref());
        sender.is_some_and(|sender| sender.number == process.id()) && notices.withdraw(number)
    };
    if withdrawn {
        post(Command::Withdrawn(number));
    }
    withdrawn
}

/// The system takes back what it has told about a folder, which is not there any more: a
/// click on such a notice would lead nowhere. Any task may call this.
pub fn withdraw_about(folder: &str) {
    let withdrawn = TOLD.lock().notices.withdraw_about(|source| matches!(&source.subject, Some(Subject::Folder(own)) if own == folder));
    withdrawn.into_iter().for_each(|number| post(Command::Withdrawn(number)));
}

/// Throws all notices away: they were for the user who has signed out.
pub(super) fn forget() {
    TOLD.lock().notices.clear();
    // What was answered of them last is not to become a setting of the next one.
    ANSWER.store(NO_ANSWER, Ordering::Release);
}

/// Milliseconds since the start of the system.
fn now() -> u64 {
    time::ticks() * time::MS_PER_TICK
}

/// Writes down whether the user wants to be disturbed, if they have answered
/// that since. For the kernel's own task.
pub fn keep_answer() {
    let show = match ANSWER.swap(NO_ANSWER, Ordering::AcqRel) {
        NO_ANSWER => return,
        answer => answer == DISTURB,
    };
    // What cannot be written to the disk is in use all the same, and is in the
    // log by then.
    if let Err(error) = registry::write_together(&[(SHOW_NOTICES, Value::YesNo(show))]) {
        log_warn!("Notifications — whether to show them cannot be kept: {error}");
    }
}

/// Makes room for the notices, and writes the lines of the log about the start.
pub fn log_start() {
    TOLD.lock().notices.make_room();
    log_ok!("Started notifications ({KEPT} are kept)");
    if !settings::get().show_notices {
        log_info!("The user does not want to be disturbed: notifications are only in the list above the clock");
    }
}

/// The line of the log about the end.
pub fn log_stop() {
    log_ok!("Stopped notifications ({} shown)", TOLD.lock().notices.shown());
}

/// Whether the notices have something for the user that was missed: how many.
pub(super) fn missed() -> usize {
    TOLD.lock().notices.missed()
}

/// What a notice says, broken into lines: on the screen and in the list alike.
#[derive(PartialEq, Eq)]
pub(super) struct Body {
    pub(super) icon: Icon,
    pub(super) kind: Kind,
    /// The program it is from. The system does not name itself. A program that
    /// calls itself what the system is called goes by its file.
    pub(super) from: Option<String>,
    pub(super) title: Vec<String>,
    pub(super) text: Vec<String>,
}

impl Body {
    pub(super) fn new(notice: &Notice<Source>, columns: usize, most: usize) -> Self {
        let sender = notice.about.sender.as_ref();
        let sign = if notice.kind == Kind::Info { Icon::Info } else { Icon::Warning };
        let words = &notice.words;
        let mut text = if words.text.is_empty() { Vec::new() } else { wrap(&words.text, columns) };
        if text.len() > most {
            text.truncate(most);
            if let Some(last) = text.last_mut() {
                let short: String = last.chars().take(columns.saturating_sub(3)).collect();
                *last = format!("{}...", short.trim_end_matches([' ', '.', ',']));
            }
        }
        Self {
            icon: sender.map_or(sign, |sender| sender.program.icon()),
            kind: notice.kind,
            from: sender.map(|sender| {
                let name = sender.program.shown_title();
                String::from(if name.eq_ignore_ascii_case(SYSTEM) { sender.program.file() } else { name })
            }),
            title: if words.title.is_empty() { Vec::new() } else { wrap(&words.title, columns) },
            text,
        }
    }
}

/// A notice on the screen.
pub(super) struct Toast {
    number: u32,
    body: Body,
    pub(super) rect: Rect,
}

impl Toast {
    /// The notice as it is drawn, with its size and not in its place yet. On a computer
    /// that is locked it does not show what it says. One that has no title then says only
    /// that there is something.
    fn new(notice: &Notice<Source>, is_locked: bool) -> Self {
        let bare = notice.words.title.is_empty() && !is_locked;
        let mut body = Body::new(notice, COLUMNS, if bare { BARE_LINES } else { TEXT_LINES });
        if is_locked {
            body.text.clear();
            if body.title.is_empty() {
                body.title.push(tr("1 new notification").to_string());
            }
        }
        let rows = body.from.is_some() as usize + body.title.len() + body.text.len();
        // A sentence of the system has a panel of its own width. All others are
        // equally wide: they look like a pile when there are several.
        let columns = match bare {
            true => body.text.iter().map(|line| line.chars().count()).max().unwrap_or(0),
            false => COLUMNS,
        };
        let side = icons::LARGE as i32;
        let width = columns as i32 * font::CELL_W as i32 + side + 3 * PADDING + CROSS_ROOM;
        let height = (rows as i32 * LINE).max(side) + 2 * PADDING;
        Self {
            number: notice.number,
            body,
            rect: Rect::new(0, 0, width, height),
        }
    }

    fn outer(&self) -> Rect {
        self.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
    }

    /// The cross that puts the notice away.
    fn cross(&self) -> Rect {
        Rect::new(self.rect.right() - CROSS_INSET - CROSS, self.rect.y + CROSS_INSET, CROSS, CROSS)
    }
}

/// The cross of a notice, under the pointer.
pub(super) fn paint_cross(painter: &mut Painter<'_, '_>, area: Rect, hovered: bool) {
    let color = if hovered {
        painter.round(area, theme::RADIUS_CONTROL, theme::DANGER_GROUND);
        theme::ON_ACCENT
    } else {
        theme::TEXT_MUTED
    };
    painter.icon_centred(Icon::Close, icons::SMALL, area, color);
}

impl Desktop {
    /// Something was told, or taken back, or a notice has left the screen:
    /// brings everything up to date that shows notices.
    pub(super) fn update_notices(&mut self) {
        // The desktop that is there for a question alone leaves them to the real one.
        if self.is_alone {
            return;
        }
        let work = self.work();
        let is_locked = self.guard.is_full();
        let panel = self.guard.panel().filter(|_| is_locked).map(|panel| panel.area());
        let welcome = match (&self.history, self.settings.show_notices) {
            (Some(_), _) => Welcome::Seen,
            (None, true) => Welcome::Show,
            (None, false) => Welcome::Keep,
        };
        let mut lines = Vec::new();
        let toasts = {
            let notices = &mut TOLD.lock().notices;
            let room = work.h - 2 * MARGIN + GAP;
            let height = |notice: &Notice<Source>| Toast::new(notice, is_locked).rect.h + GAP;
            let taken = notices.take_in(now(), welcome, self.notices_held, room, height);
            if cfg!(feature = "test-mirror") {
                lines.extend(taken.iter().filter_map(|&number| notices.get(number)).map(|notice| {
                    let from = match &notice.about.sender {
                        Some(sender) => format!(" from {}", sender.program.title()),
                        None => String::new(),
                    };
                    let place = match welcome {
                        Welcome::Seen => " for the open list",
                        _ if notice.was_shown() => "",
                        _ => " for the list only",
                    };
                    format!("notice{from}{place}: {}", notice.words.in_one_line())
                }));
            }
            // The oldest stands where a single one does, and the others above
            // it: a new one moves none of those that the user is reading.
            let mut bottom = match is_locked {
                true => self.screen().bottom() - STRIP - LOCKED_MARGIN,
                false => work.bottom() - MARGIN,
            };
            let mut toasts: Vec<Toast> = notices.on_screen().map(|notice| Toast::new(notice, is_locked)).collect();
            for toast in &mut toasts {
                toast.rect.x = work.right() - MARGIN - toast.rect.w;
                toast.rect.y = bottom - toast.rect.h;
                bottom = toast.rect.y - GAP;
            }
            // One that would lie on the panel is not shown. Neither is one that came
            // while the computer was locked and has no room with all of its text: it
            // waits until another one goes. Its time goes by, and then it counts as missed.
            let top = self.screen().y;
            toasts.retain(|toast| {
                let is_beside = |panel| toast.rect.inset(-LOCKED_GAP).intersect(&panel).is_empty();
                toast.rect.y >= top && panel.is_none_or(is_beside)
            });
            toasts
        };
        for line in lines {
            mirror!("{line}");
        }
        self.put_toasts(toasts);
        self.lay_out_history();
        self.read_signs();
        self.refresh_hover();
        // Another may have come under the pointer in the place of the one that
        // was put away: it stays too, for somebody who puts them away one after
        // the other. With none there the time goes on.
        if !matches!(self.hover, Hit::Notice(..)) {
            self.notices_held = false;
        }
    }

    /// Shows these notices in place of those that are on the screen.
    fn put_toasts(&mut self, toasts: Vec<Toast>) {
        let old = mem::replace(&mut self.toasts, toasts);
        let same = |one: &Toast, other: &Toast| {
            (one.number, one.rect) == (other.number, other.rect) && one.body == other.body
        };
        let gone = old.iter().filter(|toast| !self.toasts.iter().any(|new| same(toast, new)));
        let come = self.toasts.iter().filter(|toast| !old.iter().any(|before| same(toast, before)));
        let changed: Vec<Rect> = gone.chain(come).map(Toast::outer).collect();
        if changed.is_empty() {
            return;
        }
        for rect in changed {
            self.add_damage(rect);
        }
        if cfg!(feature = "test-mirror") {
            let places: Vec<String> = self
                .toasts
                .iter()
                .map(|Toast { number, rect, .. }| format!("{number} at {} {} {} {}", rect.x, rect.y, rect.w, rect.h))
                .collect();
            mirror!("notices on the screen: {}", if places.is_empty() { "none".to_string() } else { places.join(" | ") });
        }
    }

    /// Lets the time go on for the notices on the screen.
    pub(super) fn notices_pass(&mut self) {
        // While the computer is locked some may be there that had no room.
        if self.toasts.is_empty() && !self.guard.is_full() {
            return;
        }
        let (gone, waiting) = {
            let notices = &mut TOLD.lock().notices;
            (notices.pass(now(), self.notices_held), notices.is_waiting())
        };
        for number in &gone {
            mirror!("notice {number}: its time is over");
        }
        if !gone.is_empty() || (waiting && !self.notices_held) {
            self.update_notices();
        }
    }

    /// The notice on the screen at a point of it, and whether the point is on
    /// its cross.
    pub(super) fn notice_at(&self, x: i32, y: i32) -> Option<(u32, bool)> {
        let toast = self.toasts.iter().find(|toast| toast.rect.contains(x, y))?;
        Some((toast.number, toast.cross().contains(x, y)))
    }

    pub(super) fn notice_rect(&self, number: u32) -> Rect {
        self.toasts.iter().find(|toast| toast.number == number).map(|toast| toast.rect).unwrap_or_default()
    }

    /// The user has put a notice away, and is done with it.
    pub(super) fn put_away_notice(&mut self, number: u32) {
        mirror!("notice {number}: put away");
        TOLD.lock().notices.answered(number);
        self.update_notices();
    }

    /// The user has clicked on a notice, on the screen or in the list. That of
    /// a program brings its window to the front, or starts the program again if
    /// it has ended. One of the system may be about a folder, which the File
    /// Explorer shows then, or lead to a page of Settings. A program that has no window can say what it is to be
    /// started with; if it does not, it has nothing to show, and neither has any
    /// other notice of the system: it goes.
    pub(super) fn answer_notice(&mut self, number: u32) {
        let (sender, subject) = {
            let notices = &mut TOLD.lock().notices;
            notices.answered(number);
            notices.get(number).map_or((None, None), |notice| (notice.about.sender.clone(), notice.about.subject.clone()))
        };
        self.update_notices();
        if let Some(subject) = subject {
            match &subject {
                Subject::Folder(folder) => mirror!("notice {number}: answered; {folder} is shown"),
                Subject::Page(page) => mirror!("notice {number}: answered; Settings opens on its page {page}"),
                Subject::Recovery => mirror!("notice {number}: answered; Recovery opens"),
            }
            self.close_history();
            self.close_sound();
            match subject {
                Subject::Page(page) => open_settings(page),
                Subject::Recovery => {
                    if let Err(error) = apps::launch_own(programs::RECOVERY, None) {
                        notice(&tf!("Recovery cannot be opened: {error}.", error = shown(&error)));
                    }
                }
                Subject::Folder(folder) => {
                    // If the folder is not there any more, the File Explorer says so.
                    if let Err(error) = apps::launch_own(programs::EXPLORER, Some(folder)) {
                        notice(&tf!("File Explorer cannot be opened: {error}.", error = shown(&error)));
                    }
                }
            }
            return;
        }
        let Some(sender) = sender.filter(|sender| sender.window.is_some() || sender.argument.is_some()) else {
            mirror!("notice {number}: answered");
            return;
        };
        self.close_history();
        self.close_sound();
        if let Some((window, index)) = sender.window.and_then(|window| Some((window, self.index_of(window)?))) {
            mirror!("notice {number}: answered; window {window} comes to the front");
            if let Some(argument) = &sender.argument {
                self.windows[index].window.ask_again(argument);
            }
            self.activate(window);
            return;
        }
        mirror!("notice {number}: answered; {} is started", sender.program.title());
        apps::launch_for_desktop(sender.program, sender.argument);
    }

    /// The user looks at the list of the notices: they need not be on the
    /// screen besides, and none has been missed.
    pub(super) fn look_at_notices(&mut self) {
        TOLD.lock().notices.look();
    }

    /// Throws a notice of the list away.
    pub(super) fn drop_notice(&mut self, number: u32) {
        mirror!("notice {number}: thrown away");
        TOLD.lock().notices.withdraw(number);
        self.update_notices();
    }

    /// Throws all notices away.
    pub(super) fn clear_notices(&mut self) {
        mirror!("notices: all thrown away");
        TOLD.lock().notices.clear();
        self.update_notices();
    }

    /// What the list shows, the newest first: each notice with the time.
    pub(super) fn kept_notices<R>(&self, mut take: impl FnMut(&Notice<Source>) -> R) -> Vec<R> {
        TOLD.lock().notices.kept().map(&mut take).collect()
    }

    /// The user wants to be disturbed, or does not any more. That holds at
    /// once, and is written down a moment later.
    pub(super) fn turn_do_not_disturb(&mut self) {
        let show = !self.settings.show_notices;
        self.settings.show_notices = show;
        ANSWER.store(if show { DISTURB } else { DO_NOT_DISTURB }, Ordering::Release);
        task::wake_soon(TaskId::KERNEL);
        mirror!("do not disturb: {}", if show { "off" } else { "on" });
    }

    pub(super) fn paint_notices(&self, painter: &mut Painter<'_, '_>) {
        for toast in &self.toasts {
            let Toast { number, body, rect } = toast;
            painter.shadow(*rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
            painter.panel(*rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
            painter.icon(body.icon, icons::LARGE, rect.x + PADDING, rect.y + PADDING, theme::TEXT);
            let x = rect.x + 2 * PADDING + icons::LARGE as i32;
            let mut y = rect.y + PADDING + 2;
            if let Some(from) = &body.from {
                // The picture is that of the program: that something needs
                // attention stands beside its name. A name can be as long as
                // the program likes, the panel is not.
                let signs = if body.kind == Kind::Info { 0 } else { SIGN_ROOM };
                let room = toast.cross().x - x - signs;
                let end = painter.text_fitted(x, y, from, room, theme::TEXT_MUTED, Weight::Regular);
                if body.kind != Kind::Info {
                    painter.icon(Icon::Warning, icons::SMALL, end + 8, y, theme::TEXT);
                }
                y += LINE;
            }
            for line in &body.title {
                painter.bold(x, y, line, theme::TEXT);
                y += LINE;
            }
            for line in &body.text {
                painter.text(x, y, line, theme::TEXT);
                y += LINE;
            }
            if let Hit::Notice(over, on_cross) = self.hover
                && over == *number
            {
                paint_cross(painter, toast.cross(), on_cross);
            }
        }
    }
}
