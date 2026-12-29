//! What is on the panel, and where.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_gfx::canvas::Rect;
pub(super) use duffos_gfx::controls::shortened as tidy;
use duffos_gfx::controls::{TICK_BOX, TICK_LINE, button_rects, button_width, wrap};
use duffos_gfx::font::{CELL_H, CELL_W, text_width};
use duffos_gfx::icons::{self, Icon};
use duffos_gfx::theme::CONTROL_HEIGHT;
use duffos_lang::{tf, tr};
use zeroize::Zeroizing;

use crate::asks::Word;

use super::network::until_it_ends;
use super::{Button, Panel, Part, Question, SHORT, Whose};

/// Width of the panel, where the screen is wide enough for it.
const WIDTH: i32 = 440;
/// Width of the one with three buttons in a row, whose names are long in some
/// languages.
const WIDE: i32 = 480;
/// Width of the one with a server on it, whose name is long and whose buttons say what is allowed. It fits on the
/// smallest screen.
const WIDEST: i32 = 560;
/// Blank space between the edge of the panel and what is in it, and between
/// the panel and the edge of the screen.
const INSET: i32 = 20;
const MARGIN: i32 = 16;
/// Blank space between two rows of different things.
pub(super) const GAP: i32 = 10;
/// Height of a line of text.
const LINE: i32 = 20;
/// Side of the picture beside the heading, and of the one of a single user.
pub(super) const PICTURE: i32 = icons::HUGE as i32;
/// Width and height of a user among others: his picture and his name. Six of them
/// go into a panel on the smallest screen, so that the most there can be take
/// three rows.
const PERSON: (i32, i32) = (94, 64);
/// So many stand in a row, and twice as many if there are more than two such
/// rows.
const IN_A_ROW: usize = 4;
/// Width of the button with the layout of the keyboard.
const LAYOUT_WIDTH: i32 = 44;
/// Lines kept free below a field for what the panel has to say, so that it
/// does not grow with every word.
const LINES_TO_SAY: usize = 2;
/// Height of the strip at the bottom of the screen with the buttons and the
/// time, where a full panel has one.
pub const STRIP: i32 = CONTROL_HEIGHT + MARGIN;

/// The longest name, reason or path that is shown. All of them come from
/// elsewhere, some from a program nobody knows, and none may push the buttons
/// out of the panel.
pub(super) const MAX_NAME: usize = 40;
pub(super) const MAX_TEXT: usize = 160;

/// How a text looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Heading,
    Plain,
    /// It matters less.
    Muted,
    /// Something is not right.
    Trouble,
}

/// What is to be drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Icon(Icon),
    /// One line of text, from the left edge of its area or in its middle.
    Text { text: String, tone: Tone, centred: bool },
    Person(usize),
    Field(usize),
    /// The recovery key as it was typed so far, in groups.
    Typed,
    Layout,
    Tick,
    Button(Button),
}

/// Something on the panel, or beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub area: Rect,
    pub what: What,
    /// What it is to the mouse and the keyboard, if it is more than something
    /// to look at.
    pub part: Option<Part>,
}

impl Item {
    fn new(area: Rect, what: What) -> Self {
        let part = match what {
            What::Person(index) => Some(Part::Person(index)),
            What::Field(index) => Some(Part::Field(index)),
            What::Layout => Some(Part::Layout),
            What::Tick => Some(Part::Tick),
            What::Button(button) => Some(Part::Button(button)),
            What::Icon(_) | What::Text { .. } | What::Typed => None,
        };
        Self { area, what, part }
    }
}

/// Where a program is from, and who stands for it. If there is little room (`short`), with half as much of both.
pub(super) fn where_from(file: &str, maker: Option<&str>, short: bool) -> String {
    let most = if short { MAX_TEXT / 4 } else { MAX_TEXT / 2 };
    let file = tidy(file, most);
    match maker {
        Some(maker) => {
            let maker = tidy(maker, most);
            tf!("It was started from {file}. It is signed by {maker}.", file = file, maker = maker)
        }
        None => tf!("It was started from {file}. Nobody has checked this program.", file = file),
    }
}

/// What was typed of a recovery key, as it is written on paper: capitals, in
/// groups of five.
pub(super) fn in_groups(typed: &str) -> Zeroizing<String> {
    // Room for all of it from the start: what grows leaves a copy behind.
    let mut shown = Zeroizing::new(String::with_capacity(typed.len() * 2));
    for (index, ch) in typed.chars().filter(|ch| *ch != '-' && !ch.is_whitespace()).enumerate() {
        if index > 0 && index % 5 == 0 {
            shown.push('-');
        }
        shown.push(ch.to_ascii_uppercase());
    }
    shown
}

/// What is to be typed where the recovery key is asked for.
fn what_a_key_is() -> &'static str {
    tr("Type the 40 letters and digits you have written down. Blanks and small letters make no difference.")
}

/// What stands below each other in the panel, as it is put together. The
/// places count from the corner where the first of it begins.
pub(super) struct Rows {
    items: Vec<Item>,
    pub(super) width: i32,
    pub(super) y: i32,
}

impl Rows {
    fn put(&mut self, x: i32, width: i32, height: i32, what: What) {
        self.items.push(Item::new(Rect::new(x, self.y, width, height), what));
    }

    pub(super) fn gap(&mut self) {
        self.y += GAP;
    }

    /// A text in as many lines as it takes, `indent` from the left.
    pub(super) fn text(&mut self, text: &str, tone: Tone, indent: i32) {
        for line in wrap(text, self.columns(indent)) {
            self.put(indent, self.width - indent, LINE, What::Text { text: line, tone, centred: false });
            self.y += LINE;
        }
    }

    /// One line in the middle.
    fn centred(&mut self, text: &str, tone: Tone) {
        self.put(0, self.width, LINE, What::Text { text: String::from(text), tone, centred: true });
        self.y += LINE;
    }

    /// How many characters stand in a line that begins `indent` from the left.
    pub(super) fn columns(&self, indent: i32) -> usize {
        ((self.width - indent) / CELL_W as i32) as usize
    }

    /// A picture with the heading beside it, and lines below that.
    pub(super) fn heading(&mut self, icon: Icon, heading: &str, lines: &[(&str, Tone)]) {
        let from = self.y;
        self.put(0, PICTURE, PICTURE, What::Icon(icon));
        let indent = PICTURE + GAP;
        self.text(heading, Tone::Heading, indent);
        for (line, tone) in lines {
            self.text(line, *tone, indent);
        }
        self.y = self.y.max(from + PICTURE);
    }

    /// The users, some in a row.
    fn people(&mut self, count: usize, in_a_row: usize) {
        for index in 0..count {
            let (row, column) = (index / in_a_row, index % in_a_row);
            // The last row is in the middle too.
            let in_this = (count - row * in_a_row).min(in_a_row) as i32;
            let left = (self.width - in_this * PERSON.0) / 2;
            self.put(left + column as i32 * PERSON.0, PERSON.0, PERSON.1, What::Person(index));
            if column + 1 == in_a_row || index + 1 == count {
                self.y += PERSON.1;
            }
        }
    }

    /// A field with the layout of the keyboard at its right end. Only the first
    /// has the button; the others end where that one does.
    fn field(&mut self, index: usize) {
        let width = self.width - LAYOUT_WIDTH - 6;
        self.put(0, width, CONTROL_HEIGHT, What::Field(index));
        if index == 0 {
            self.put(self.width - LAYOUT_WIDTH, LAYOUT_WIDTH, CONTROL_HEIGHT, What::Layout);
        }
        self.y += CONTROL_HEIGHT;
    }

    /// The box for an answer that does not hold for long.
    pub(super) fn tick(&mut self) {
        let width = TICK_BOX + 8 + text_width(until_it_ends());
        self.put(0, width, TICK_LINE, What::Tick);
        self.y += TICK_LINE;
    }

    /// The buttons at the bottom, the answer first.
    pub(super) fn buttons(&mut self, buttons: &[Button]) {
        let labels: Vec<&str> = buttons.iter().map(|button| button.label()).collect();
        for (button, area) in buttons.iter().zip(button_rects(&labels, self.width, self.y)) {
            self.items.push(Item::new(area, What::Button(*button)));
        }
        self.y += CONTROL_HEIGHT;
    }
}

impl Panel {
    /// Everything there is to see, with its places on the screen.
    pub fn layout(&self) -> &[Item] {
        &self.items
    }

    /// Where the panel itself is. The rest of the screen is darkened, or it is
    /// one plain colour.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// The lines below the field. The one about Caps Lock stands there as long
    /// as it is on: a password shows as dots, whatever was typed.
    fn says(&self) -> Vec<(String, Tone)> {
        let columns = ((self.width() - 2 * INSET) / CELL_W as i32) as usize;
        let mut lines = Vec::new();
        let mut say = |text: &str, tone| lines.extend(wrap(text, columns).into_iter().map(|line| (line, tone)));
        let wait = self.wait_left();
        if self.busy {
            say(tr("Checking..."), Tone::Muted);
        } else {
            let wait = match wait {
                0 => None,
                1 => Some(String::from(tr("Wait 1 second."))),
                _ => Some(tf!("Wait {seconds} seconds.", seconds = wait)),
            };
            let trouble: Vec<&str> = self.said.iter().chain(&wait).map(String::as_str).collect();
            if !trouble.is_empty() {
                say(&trouble.join(" "), Tone::Trouble);
            }
            if self.said.is_none() && let Question::NewPassword { whose, old } = &self.question {
                let typed = self.fields[usize::from(*old)].secret().unwrap_or_default().chars().count();
                match (typed, whose) {
                    (0, Whose::User(user)) => {
                        let user = tidy(user, MAX_NAME);
                        say(&tf!("Without a password, everybody can sign in as {user}.", user = user), Tone::Muted);
                    }
                    (1..SHORT, _) => say(tr("Short passwords are easy to guess."), Tone::Muted),
                    _ => {}
                }
            }
        }
        if self.caps_lock {
            say(tr("Caps Lock is on."), Tone::Plain);
        }
        lines
    }

    /// The field for the password of the one who is chosen, if he has one, and
    /// what there is to say.
    fn password(&self, rows: &mut Rows) {
        if !self.fields.is_empty() {
            rows.gap();
            rows.field(0);
        } else if self.said.is_none() {
            return;
        }
        self.said(rows);
    }

    fn said(&self, rows: &mut Rows) {
        rows.y += GAP / 2;
        let from = rows.y;
        for (line, tone) in self.says() {
            rows.put(0, rows.width, LINE, What::Text { text: line, tone, centred: false });
            rows.y += LINE;
        }
        rows.y = rows.y.max(from + LINES_TO_SAY as i32 * LINE);
    }

    /// The field for the recovery key, what was typed of it so far, and what there is to say.
    fn recovery_key(&self, rows: &mut Rows) {
        rows.gap();
        rows.field(0);
        rows.y += GAP / 2;
        rows.put(0, rows.width, LINE, What::Typed);
        rows.y += LINE;
        self.said(rows);
        rows.gap();
    }

    /// How many users stand in a row.
    fn in_a_row(&self) -> usize {
        let count = self.question.people().len();
        let wished = if count > 2 * IN_A_ROW { 2 * IN_A_ROW } else { IN_A_ROW };
        wished.min(((self.screen.w - 2 * MARGIN - 2 * INSET) / PERSON.0).max(1) as usize)
    }

    fn width(&self) -> i32 {
        let people = if self.question.people().len() > 1 { self.in_a_row() as i32 * PERSON.0 } else { 0 };
        let least = match self.question {
            Question::Volume { .. } => WIDE,
            Question::Server { .. } | Question::Entrance { .. } | Question::Network { .. } => WIDEST,
            Question::Permission { ref servers, .. } if !servers.is_empty() => WIDEST,
            _ => WIDTH,
        };
        least.max(people + 2 * INSET).min(self.screen.w - 2 * MARGIN)
    }

    /// Puts together what the question needs. If that is too much for the
    /// screen, a second time and `short`: without the name of the user below the
    /// pictures with all names, with a reason in one line and nothing about how
    /// long a yes holds, and with less of the names of files, makers and servers.
    fn rows(&self, short: bool) -> Rows {
        let mut rows = Rows { items: Vec::new(), width: self.width() - 2 * INSET, y: 0 };
        let people = self.question.people();
        match &self.question {
            Question::SignIn { .. } | Question::Unlock { .. } => {
                let is_locked = matches!(self.question, Question::Unlock { .. });
                if is_locked {
                    rows.centred(tr("Locked"), Tone::Heading);
                    rows.gap();
                }
                if let [user] = people {
                    rows.put((rows.width - PICTURE) / 2, PICTURE, PICTURE, What::Icon(user.picture));
                    rows.y += PICTURE + GAP / 2;
                } else {
                    rows.people(people.len(), self.in_a_row());
                }
                if let Some(user) = self.person().filter(|_| !short) {
                    rows.centred(&tidy(&user.name, MAX_NAME), if is_locked { Tone::Plain } else { Tone::Heading });
                }
                self.password(&mut rows);
                rows.gap();
                rows.buttons(if is_locked { &[Button::Unlock, Button::ChangeUser] } else { &[Button::SignIn] });
            }
            Question::Elevate { program, reason, own, holds, .. } => {
                let program = tidy(program, MAX_NAME);
                let heading = tf!("{program} wants to change this computer", program = program);
                let reason = tidy(reason, if short { rows.columns(PICTURE + GAP) } else { MAX_TEXT });
                let how_long = tf!("Holds until {program} is closed.", program = program);
                let lines = [(reason.as_str(), Tone::Plain), (how_long.as_str(), Tone::Muted)];
                rows.heading(Icon::Shield, &heading, if short || !holds { &lines[..1] } else { &lines });
                if !own {
                    if !short {
                        rows.gap();
                        rows.text(tr("An administrator has to allow this."), Tone::Muted, 0);
                    }
                    rows.gap();
                    rows.people(people.len(), self.in_a_row());
                }
                self.password(&mut rows);
                rows.gap();
                rows.buttons(&[Button::Allow, Button::Cancel]);
            }
            Question::Permission { program, icon, file, maker, asks, servers } => {
                let program = tidy(program, MAX_NAME);
                rows.heading(*icon, &tf!("{program} wants to", program = program), &[]);
                rows.y += GAP / 2;
                for word in asks.words() {
                    let dot = What::Text { text: '\u{2022}'.to_string(), tone: Tone::Plain, centred: false };
                    rows.put(PICTURE - CELL_W as i32, CELL_W as i32, LINE, dot);
                    rows.text(tr(word.shown()), Tone::Plain, PICTURE + GAP);
                    if word == Word::Network && !servers.is_empty() {
                        rows.servers(servers, short);
                    }
                }
                rows.gap();
                rows.text(&where_from(file, maker.as_deref(), short), Tone::Muted, 0);
                rows.y += 2 * GAP;
                rows.buttons(&[Button::Allow, Button::Refuse]);
            }
            Question::Server { by, to } => rows.server(by, to),
            Question::Entrance { by, port, protocol } => rows.entrance(by, *port, *protocol),
            Question::Network { network } => rows.network(network),
            Question::NewPassword { whose, old } => {
                let heading = match whose {
                    Whose::User(user) => tf!("New password for {user}", user = tidy(user, MAX_NAME)),
                    Whose::Disk => String::from(tr("Password for the disk")),
                };
                let present = match whose {
                    Whose::User(_) => tr("Present password"),
                    Whose::Disk => tr("Present password, or the recovery key"),
                };
                match whose {
                    Whose::User(_) => rows.heading(Icon::Key, &heading, &[]),
                    Whose::Disk => {
                        let text = tr("The disk asks for it whenever the computer is switched on.");
                        rows.heading(Icon::Key, &heading, &[(text, Tone::Muted)]);
                    }
                }
                let labels = [present, tr("New password"), tr("The new password once more")];
                for (index, label) in labels.into_iter().skip(usize::from(!old)).enumerate() {
                    rows.gap();
                    rows.text(label, Tone::Plain, 0);
                    rows.field(index);
                }
                self.said(&mut rows);
                rows.gap();
                rows.buttons(&[Button::Ok, Button::Cancel]);
            }
            Question::Disk { label, bluetooth_waits } => {
                let label = tidy(label, MAX_NAME);
                let which = tr("A Bluetooth keyboard does not work here yet. Any other one does.");
                let lines = [(label.as_str(), Tone::Muted), (which, Tone::Muted)];
                rows.heading(Icon::Lock, tr("This disk is encrypted"), &lines[..1 + usize::from(*bluetooth_waits)]);
                self.password(&mut rows);
                rows.gap();
                rows.buttons(&[Button::Unlock, Button::RecoveryKey]);
            }
            Question::RecoveryKey => {
                rows.heading(Icon::Key, tr("Recovery key"), &[(what_a_key_is(), Tone::Muted)]);
                self.recovery_key(&mut rows);
                rows.buttons(&[Button::Unlock, Button::Password]);
            }
            Question::Volume { name, by_key } => {
                let heading = tf!("{name} is encrypted", name = tidy(name, MAX_NAME));
                if *by_key {
                    rows.heading(Icon::Key, &heading, &[(what_a_key_is(), Tone::Muted)]);
                    self.recovery_key(&mut rows);
                    rows.buttons(&[Button::Unlock, Button::Password, Button::Cancel]);
                } else {
                    let text = tr("Its password opens it, until it is ejected or you sign out.");
                    rows.heading(Icon::Lock, &heading, &[(text, Tone::Muted)]);
                    self.password(&mut rows);
                    rows.gap();
                    rows.buttons(&[Button::Unlock, Button::RecoveryKey, Button::Cancel]);
                }
            }
            Question::NewRecoveryKey => {
                let text = tr("From then on the recovery key there was opens the disk no more.");
                rows.heading(Icon::Key, tr("New recovery key"), &[(text, Tone::Muted)]);
                rows.gap();
                rows.text(tr("Password of the disk, or the present recovery key"), Tone::Plain, 0);
                rows.field(0);
                self.said(&mut rows);
                rows.gap();
                rows.buttons(&[Button::Ok, Button::Cancel]);
            }
            Question::ScreenSize { size, .. } => {
                let now = tf!("The screen has {size} pixels now.", size = size.to_string());
                let left = match self.time_left().unwrap_or(0) {
                    0 | 1 => String::from(tr("In 1 second it goes back to the size it had before.")),
                    seconds => tf!("In {seconds} seconds it goes back to the size it had before.", seconds = seconds),
                };
                rows.heading(Icon::Monitor, tr("Keep this size?"), &[(&now, Tone::Plain), (&left, Tone::Muted)]);
                rows.y += 2 * GAP;
                rows.buttons(&[Button::Keep, Button::GoBack]);
            }
            Question::Notice { heading, text } => {
                rows.heading(Icon::Warning, heading, &[(text, Tone::Plain)]);
                rows.y += 2 * GAP;
                rows.buttons(&[Button::Restart, Button::ShutDown]);
            }
        }
        rows
    }

    /// Whether the buttons that switch the computer off stand at the bottom of
    /// the screen, with the time: where nobody is signed in to do it in the
    /// usual way.
    fn has_strip(&self) -> bool {
        self.question.is_full() && !matches!(self.question, Question::Notice { .. })
    }

    /// Works out where everything is.
    pub(super) fn arrange(&mut self) {
        let screen = self.screen;
        let room = Rect::new(screen.x, screen.y, screen.w, screen.h - if self.has_strip() { STRIP } else { 0 });
        let mut rows = self.rows(false);
        if rows.y + 2 * INSET > room.h {
            rows = self.rows(true);
        }
        let (width, height) = (rows.width + 2 * INSET, rows.y + 2 * INSET);
        self.area = Rect::new(room.x + (room.w - width) / 2, room.y + ((room.h - height) / 2).max(0), width, height);
        self.items = rows.items;
        for item in &mut self.items {
            item.area = item.area.translate(self.area.x + INSET, self.area.y + INSET);
        }
        if self.has_strip() {
            let y = screen.bottom() - STRIP;
            let mut x = screen.x + MARGIN;
            for button in [Button::Restart, Button::ShutDown] {
                let width = button_width(button.label());
                self.items.push(Item::new(Rect::new(x, y, width, CONTROL_HEIGHT), What::Button(button)));
                x += width + GAP;
            }
            let width = text_width(&self.time);
            let height = CELL_H as i32;
            let place = Rect::new(screen.right() - MARGIN - width, y + (CONTROL_HEIGHT - height) / 2, width, height);
            let time = What::Text { text: self.time.clone(), tone: Tone::Plain, centred: false };
            self.items.push(Item::new(place, time));
        }
        for item in &self.items {
            if let What::Field(index) = item.what {
                self.fields[index].place(item.area);
            }
        }
    }
}
