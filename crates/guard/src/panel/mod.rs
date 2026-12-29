//! The panel of the system: it asks for passwords, and for a yes or a no.
//!
//! The kernel shows it over everything else, where no program can paint or
//! click, and a password that is typed into it reaches no program. Here is what
//! it asks ([`Question`]), what is on it and where ([`Panel::layout`]), what a
//! key or a click does to it, and how it looks ([`Panel::paint`]). The kernel
//! shows it, hands the keys and the mouse over, and does what the answer says.
//! It looks a password up, not this module: a panel waits for the kernel after
//! each answer ([`Panel::busy`]) and is told what came of it
//! ([`Panel::wrong`], [`Panel::say`]), or is taken away.
//!
//! A window that somebody works in is suddenly behind the panel when it comes, and
//! suddenly there when it goes. So in the first moment the panel takes nothing for
//! an answer ([`MOMENT_MS`]), and in the moment after the last one it still has the
//! keys and clicks that were meant for it ([`Meant`]).
//!
//! There are two forms. A **question** stands over what is on the screen, which
//! is darkened. A **full** panel is all there is: nobody is signed in, or nobody
//! is to see what is behind it.

mod after;
mod arrange;
mod network;
mod paint;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::{fmt, mem};

use duffos_gfx::canvas::Rect;
use duffos_gfx::controls::{Edited, TextField};
use duffos_gfx::icons::{Icon, PEOPLE};
use duffos_kcore::display::Size;
use duffos_kcore::keyboard::{Key, KeyEvent};
use duffos_lang::{t, tf, tr};
use zeroize::Zeroizing;

use crate::asks::Asks;
use crate::reach::{Asked, Choice, Protocol, Reaches};
use crate::users::{User, Users};

pub use after::Meant;
pub use arrange::{Item, STRIP, Tone, What};
pub use network::{Asking, MOST_SERVERS, Other};

/// How long the panel is on the screen before one of its buttons does anything,
/// in milliseconds, whatever it asks: whoever was typing or clicking when it came
/// has answered nothing, and has not shut the computer down. The time begins again
/// with each key that comes too early and could be an answer, so nobody types on
/// into it, and a key that is held does nothing until it was let go.
///
/// It is the time of a double click as well. So the second click of one on a
/// button of the panel is not for what is there when the panel has gone
/// ([`Meant`]).
pub const MOMENT_MS: u64 = 500;
/// A password with fewer characters is accepted, with a word about it.
const SHORT: usize = 8;

/// A user, as far as the panel shows him.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelUser {
    pub number: u16,
    pub name: String,
    pub picture: Icon,
    pub has_password: bool,
}

impl From<&User> for PanelUser {
    fn from(user: &User) -> Self {
        Self {
            number: user.number,
            name: user.name.clone(),
            // A later version may have more pictures than this one.
            picture: PEOPLE.get(usize::from(user.picture)).copied().unwrap_or(PEOPLE[0]),
            has_password: user.password.hash().is_some(),
        }
    }
}

/// Whose password is to be a new one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The user of this name. He may do without one.
    User(String),
    /// That of the disk, which is never without one.
    Disk,
}

/// What the panel asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// Who wants to use the computer. Full.
    SignIn { users: Vec<PanelUser>, chosen: usize },
    /// The password of the one who is signed in. Full.
    Unlock { user: PanelUser },
    /// Whether a program of the system may change what is not the user's
    /// alone. `who` are those who can allow it: the user himself (`own`) if he
    /// is an administrator, otherwise all administrators. A yes is for all the
    /// program does until it ends (`holds`), or for this one thing only.
    Elevate { program: String, reason: String, who: Vec<PanelUser>, own: bool, holds: bool },
    /// Whether a program is given the permissions it asks for. `file` is where
    /// it was started from, as it is shown. `maker` is who has signed the package
    /// it was installed from, as it follows "signed by"; nothing if nobody has. `servers` are those of its note
    /// that nothing was said about yet, [`MOST_SERVERS`] at the most: a yes to the network is one to them.
    Permission { program: String, icon: Icon, file: String, maker: Option<String>, asks: Asks, servers: Reaches },
    /// Whether a program may connect to a server, or to a device in the own network.
    Server { by: Box<Asking>, to: Asked },
    /// Whether others may connect to a program, which waits for them at this port.
    Entrance { by: Box<Asking>, port: u16, protocol: Protocol },
    /// Whether a network that nobody has said anything about is one at home. `network` is what tells it from
    /// others: the addresses it has. Yes is for at home, no for a public one.
    Network { network: String },
    /// A new password, typed twice, and the present one before it if `old`.
    NewPassword { whose: Whose, old: bool },
    /// The password of an encrypted disk with this name. Full. If `bluetooth_waits`, a
    /// keyboard by Bluetooth may be all there is, and it does not work before the disk is open.
    Disk { label: String, bluetooth_waits: bool },
    /// Its recovery key. Full.
    RecoveryKey,
    /// What opens an encrypted volume beside that of the system, a stick for
    /// example: its password, or its recovery key.
    Volume { name: String, by_key: bool },
    /// What opens the disk of the system today, before another recovery key takes the place of
    /// the one there is.
    NewRecoveryKey,
    /// Whether the screen stays as large as it has just become. Nobody may see anything of it, so without
    /// an answer by `until_ms` it is a no.
    ScreenSize { size: Size, until_ms: u64 },
    /// Something that cannot be gone on from: the computer can be restarted or
    /// shut down. Full.
    Notice { heading: String, text: String },
}

impl Question {
    /// Who signs in. `last` is the number of the one who did so last.
    pub fn sign_in(users: &Users, last: Option<u16>) -> Self {
        let shown: Vec<PanelUser> = users.iter().map(PanelUser::from).collect();
        let chosen = shown.iter().position(|user| Some(user.number) == last).unwrap_or(0);
        Question::SignIn { users: shown, chosen }
    }

    /// Whether `program` may change this computer, for the user `signed_in`: from
    /// now on until it ends (`holds`), or once.
    pub fn elevate(users: &Users, signed_in: u16, program: &str, reason: &str, holds: bool) -> Self {
        let own = users.administrators().any(|user| user.number == signed_in);
        let who = users.administrators().filter(|user| !own || user.number == signed_in).map(PanelUser::from).collect();
        Question::Elevate { program: String::from(program), reason: String::from(reason), who, own, holds }
    }

    /// That the list of the users cannot be read.
    pub fn users_damaged() -> Self {
        Question::Notice {
            heading: String::from(tr("The list of users cannot be read.")),
            text: String::from(tr("Nobody can sign in as long as it is so. The files on the disk are still there.")),
        }
    }

    /// Whether the panel is all there is on the screen.
    pub fn is_full(&self) -> bool {
        !matches!(
            self,
            Question::Elevate { .. }
                | Question::Permission { .. }
                | Question::Server { .. }
                | Question::Entrance { .. }
                | Question::Network { .. }
                | Question::NewPassword { .. }
                | Question::Volume { .. }
                | Question::NewRecoveryKey
                | Question::ScreenSize { .. }
        )
    }

    /// Whether what is asked for opens a disk, and is nobody's password.
    fn is_about_a_disk(&self) -> bool {
        matches!(
            self,
            Question::Disk { .. } | Question::RecoveryKey | Question::Volume { .. } | Question::NewRecoveryKey
        )
    }

    /// Whether what is to be typed is a recovery key.
    fn wants_key(&self) -> bool {
        matches!(self, Question::RecoveryKey | Question::Volume { by_key: true, .. })
    }

    /// Whether the user says to what his answer is, and for how long.
    fn is_about_reach(&self) -> bool {
        matches!(self, Question::Server { .. } | Question::Entrance { .. })
    }

    /// The users one of whom is chosen on the panel.
    fn people(&self) -> &[PanelUser] {
        match self {
            Question::SignIn { users, .. } => users,
            Question::Unlock { user } => core::slice::from_ref(user),
            Question::Elevate { who, .. } => who,
            _ => &[],
        }
    }
}

/// What somebody has typed and nobody else is to see. It is wiped from memory
/// when it is done with.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    fn of(field: &TextField) -> Self {
        // In one piece that never grows: what grows leaves a copy behind.
        Self::from_text(field.secret().unwrap_or_default())
    }

    /// Something that was not typed but is to be tried like that.
    pub fn from_text(text: &str) -> Self {
        Self(Zeroizing::new(String::from(text)))
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

/// Says nothing about it, so that no log ever shows a password.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// What the user has answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// This password of this user; 0 for that of a disk, or for its recovery
    /// key. Empty for a user without a password, and for nobody else.
    Password { user: u16, text: Secret },
    /// This is to be the new password. Empty for none.
    NewPassword { old: Option<Secret>, new: Secret },
    Yes,
    No,
    /// What the user has said about a server, or about those who come to a program. `for_now`: it holds until
    /// the program ends, and is written down nowhere.
    Reach { choice: Choice, for_now: bool },
    Restart,
    ShutDown,
    /// The recovery key is to be asked for in place of the password,
    UseRecoveryKey,
    /// or the password in place of the recovery key.
    UsePassword,
    /// Somebody else wants to use the computer.
    OtherUser,
}

impl Answer {
    /// Whether somebody has to look at it for a moment before anybody knows what
    /// comes of it.
    pub fn takes_time(&self) -> bool {
        matches!(self, Answer::Password { .. } | Answer::NewPassword { .. } | Answer::OtherUser)
    }
}

/// What came of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It is taken, and nothing more is asked: the panel goes.
    Taken,
    /// It was not the password, or not the recovery key. The next one can be
    /// typed at `until_ms`.
    Wrong { until_ms: u64 },
    /// It will not do. The text says why, in the language in use.
    Say(String),
    /// Nobody else is let in, because something is not saved in this program.
    Unsaved(String),
    /// This is asked in its place.
    Ask(Question),
}

/// What a key, a click or the time did to the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// It looks different now.
    Redraw,
    Answered(Answer),
    /// The keyboard is to have its next layout; [`Panel::set_layout`] says which
    /// that is.
    NextLayout,
}

/// What the mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Move,
    /// The left button went down, for the so-manieth time in a row.
    Down { clicks: u8 },
    Up,
}

/// The buttons there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    SignIn,
    Unlock,
    Allow,
    Refuse,
    Ok,
    Cancel,
    ChangeUser,
    RecoveryKey,
    /// The password in place of the recovery key.
    Password,
    /// This server, or all there are on the Internet,
    ThisServer,
    AllServers,
    /// this device at home, or an address there that more than one of them listens to, or all of them,
    ThisDevice,
    ThisAddress,
    AllDevices,
    /// those at home, or anybody,
    FromHome,
    FromAnywhere,
    /// or none of it.
    No,
    /// What a network is.
    AtHome,
    Public,
    /// The size of the screen stays, or it is what it was before.
    Keep,
    GoBack,
    Restart,
    ShutDown,
}

impl Button {
    fn label(self) -> &'static str {
        tr(match self {
            Button::SignIn => t!("Sign in"),
            Button::Unlock => t!("Unlock"),
            Button::Allow => t!("Allow"),
            Button::Refuse => t!("Refuse"),
            Button::Ok => t!("OK"),
            Button::Cancel => t!("Cancel"),
            Button::ChangeUser => t!("Change user"),
            Button::RecoveryKey => t!("Use the recovery key"),
            Button::Password => t!("Use the password"),
            Button::ThisServer => t!("Only this server"),
            Button::AllServers => t!("All of the Internet"),
            Button::ThisDevice => t!("Only this device"),
            Button::ThisAddress => t!("Only this address"),
            Button::AllDevices => t!("All devices at home"),
            Button::FromHome => t!("Only from my home network"),
            Button::FromAnywhere => t!("From anywhere"),
            Button::No => t!("No"),
            Button::AtHome => t!("At home"),
            Button::Public => t!("Public"),
            Button::Keep => t!("Keep"),
            Button::GoBack => t!("Go back"),
            Button::Restart => t!("Restart"),
            Button::ShutDown => t!("Shut down"),
        })
    }
}

/// What on the panel can be clicked, and can have the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// One of the users.
    Person(usize),
    Field(usize),
    /// The name of the layout of the keyboard, at the right end of the field.
    Layout,
    /// The box for an answer that does not hold for longer than the program runs.
    Tick,
    Button(Button),
}

/// The panel with one question.
pub struct Panel {
    question: Question,
    screen: Rect,
    /// Where the panel itself is.
    area: Rect,
    items: Vec<Item>,
    fields: Vec<TextField>,
    /// The user who is chosen, among those of the question.
    chosen: usize,
    /// The answer holds until the program ends.
    for_now: bool,
    focus: Option<Part>,
    hovered: Option<Part>,
    /// What the mouse button went down on, while it is held.
    pressed: Option<Part>,
    /// What is not right, below the field.
    said: Option<String>,
    /// Until when each user has to wait, by his number; 0 for a disk.
    waits: Vec<(u16, u64)>,
    busy: bool,
    caps_lock: bool,
    layout: String,
    time: String,
    /// When the question appeared, and what time it is, in milliseconds since
    /// the start of the computer.
    since_ms: u64,
    now_ms: u64,
}

impl Panel {
    /// Asks `question` on a screen that covers `screen`. The clock is that of
    /// the computer, in milliseconds since its start; every event brings the
    /// time with it.
    pub fn new(question: Question, screen: Rect, now_ms: u64) -> Self {
        let chosen = match &question {
            Question::SignIn { users, chosen } => (*chosen).min(users.len().saturating_sub(1)),
            _ => 0,
        };
        let mut panel = Self {
            question,
            screen,
            area: Rect::default(),
            items: Vec::new(),
            fields: Vec::new(),
            chosen,
            for_now: false,
            focus: None,
            hovered: None,
            pressed: None,
            said: None,
            waits: Vec::new(),
            busy: false,
            caps_lock: false,
            layout: String::new(),
            time: String::new(),
            since_ms: now_ms,
            now_ms,
        };
        panel.begin();
        panel
    }

    pub fn question(&self) -> &Question {
        &self.question
    }

    fn person(&self) -> Option<&PanelUser> {
        self.question.people().get(self.chosen)
    }

    /// The number of the one whose password is asked for.
    fn user(&self) -> u16 {
        self.person().map_or(0, |user| user.number)
    }

    /// Makes the fields anew that the question has now, empty, and puts the
    /// keyboard where it belongs: into the first field, or else on the answer
    /// that changes nothing.
    fn begin(&mut self) {
        let fields = match &self.question {
            Question::NewPassword { old, .. } => 2 + usize::from(*old),
            question if question.is_about_a_disk() => 1,
            Question::Permission { .. } | Question::Network { .. } | Question::Notice { .. } => 0,
            question if question.is_about_reach() => 0,
            _ => usize::from(self.person().is_some_and(|user| user.has_password)),
        };
        let hint = self.hint();
        let field = || {
            let field = TextField::new(hint).masked(true);
            // Nobody types forty letters and digits off a piece of paper without seeing them.
            let is_key = matches!(self.question, Question::RecoveryKey | Question::Volume { by_key: true, .. });
            if is_key { field.readable() } else { field }
        };
        self.fields = (0..fields).map(|_| field()).collect();
        self.pressed = None;
        let first = if fields > 0 {
            Part::Field(0)
        } else {
            Part::Button(match self.question {
                Question::Elevate { .. } => Button::Cancel,
                Question::Permission { .. } => Button::Refuse,
                Question::Server { .. } | Question::Entrance { .. } => Button::No,
                Question::Network { .. } => Button::Public,
                Question::ScreenSize { .. } => Button::GoBack,
                Question::Notice { .. } => Button::Restart,
                Question::Unlock { .. } => Button::Unlock,
                _ => Button::SignIn,
            })
        };
        self.arrange();
        self.set_focus(Some(first));
    }

    /// What stands in a field as long as nothing is typed.
    fn hint(&self) -> &'static str {
        match self.question {
            // Each has a line above it that says what it is for.
            Question::NewPassword { .. } => "",
            _ if self.question.wants_key() => tr("Recovery key"),
            _ => tr("Password"),
        }
    }

    fn set_focus(&mut self, part: Option<Part>) {
        self.focus = part;
        for (index, field) in self.fields.iter_mut().enumerate() {
            field.set_focused(part == Some(Part::Field(index)));
        }
    }

    fn redraw(&mut self) -> Step {
        self.arrange();
        Step::Redraw
    }

    /// Redraws if `changed`.
    fn after(&mut self, changed: bool) -> Step {
        if changed { self.redraw() } else { Step::Nothing }
    }

    // --- What the kernel says --------------------------------------------------

    /// The screen has another size, or the language is another one.
    pub fn fit(&mut self, screen: Rect) -> Step {
        self.screen = screen;
        let hint = self.hint();
        for field in &mut self.fields {
            field.set_hint(hint);
        }
        self.redraw()
    }

    /// Says that the answer is being looked at, or that it was. Nothing can be
    /// done meanwhile.
    pub fn busy(&mut self, busy: bool) -> Step {
        let changed = mem::replace(&mut self.busy, busy) != busy;
        self.after(changed)
    }

    /// Says something about the answer, in the language in use. It stays until
    /// the next key.
    pub fn say(&mut self, message: &str) -> Step {
        self.busy = false;
        self.said = Some(String::from(message));
        self.redraw()
    }

    /// Says that it was not the password. The next one can be typed at
    /// `until_ms`.
    pub fn wrong(&mut self, until_ms: u64) -> Step {
        let user = self.user();
        self.wait(user, until_ms);
        self.empty_field(0);
        self.say(if self.question.wants_key() {
            tr("That is not the recovery key.")
        } else {
            tr("That is not the password.")
        })
    }

    /// Says that somebody has to wait before he can type a password: for those
    /// who had typed wrong ones before the panel was there. 0 stands for the
    /// disk.
    pub fn wait(&mut self, user: u16, until_ms: u64) {
        self.waits.retain(|(other, _)| *other != user);
        self.waits.push((user, until_ms));
        self.arrange();
    }

    /// Says that nobody else can be let in, because the one who is signed in
    /// has not saved something in `program`.
    pub fn say_unsaved(&mut self, program: &str) -> Step {
        let name = self.person().map(|user| user.name.clone()).unwrap_or_default();
        self.say(&tf!("{name} has unsaved work in {program}. Only {name} can unlock.", name = name, program = program))
    }

    /// Asks something else in place of what it asked. Whoever has to wait before he
    /// can type a password waits on.
    fn ask(&mut self, question: Question) -> Step {
        let waits = mem::take(&mut self.waits);
        let (caps_lock, layout, time) = (self.caps_lock, mem::take(&mut self.layout), mem::take(&mut self.time));
        let next = Self::new(question, self.screen, self.now_ms);
        *self = Self { waits, caps_lock, layout, time, ..next };
        self.redraw()
    }

    /// Says what came of the answer. Of one that was taken there is nothing to
    /// say: the panel is about to go.
    pub fn judged(&mut self, verdict: Verdict) -> Step {
        match verdict {
            Verdict::Taken => Step::Nothing,
            Verdict::Wrong { until_ms } => self.wrong(until_ms),
            Verdict::Say(why) => self.say(&why),
            Verdict::Unsaved(program) => self.say_unsaved(&program),
            Verdict::Ask(question) => self.ask(question),
        }
    }

    pub fn set_caps_lock(&mut self, on: bool) -> Step {
        let changed = mem::replace(&mut self.caps_lock, on) != on;
        self.after(changed)
    }

    /// Says which layout the keyboard has, in two or three letters. A password
    /// that is typed on another one than it was made with is a wrong one.
    pub fn set_layout(&mut self, name: &str) -> Step {
        let changed = self.layout != name;
        self.layout = String::from(name);
        self.after(changed)
    }

    /// Says what time it is, as it is to be shown.
    pub fn set_time(&mut self, time: &str) -> Step {
        let changed = self.time != time;
        self.time = String::from(time);
        self.after(changed)
    }

    /// Tells the time. To be called now and then: somebody who has to wait is
    /// told for how long, and a question that has its time is answered with no when that
    /// is over.
    pub fn tick(&mut self, now_ms: u64) -> Step {
        let before = (self.wait_left(), self.time_left());
        self.now_ms = now_ms;
        let now = (self.wait_left(), self.time_left());
        if now.1 == Some(0) {
            return Step::Answered(self.no());
        }
        self.after(now != before)
    }

    /// How many seconds there are left to answer, if the question has its time.
    fn time_left(&self) -> Option<u64> {
        match self.question {
            Question::ScreenSize { until_ms, .. } => Some(until_ms.saturating_sub(self.now_ms).div_ceil(1000)),
            _ => None,
        }
    }

    /// How many seconds the one who is chosen still has to wait.
    fn wait_left(&self) -> u64 {
        let user = self.user();
        let until = self.waits.iter().find(|(other, _)| *other == user).map_or(0, |(_, until)| *until);
        until.saturating_sub(self.now_ms).div_ceil(1000)
    }

    // --- What the user does ----------------------------------------------------

    /// Whether the panel is so new that nobody can have meant it.
    fn is_early(&self) -> bool {
        self.now_ms < self.since_ms + MOMENT_MS
    }

    /// Whether a part can be used now.
    fn works(&self, part: Part) -> bool {
        let is_answer = matches!(part, Part::Button(Button::SignIn | Button::Unlock | Button::Allow | Button::Ok));
        !self.busy && !(is_answer && self.wait_left() > 0)
    }

    /// The parts that can have the keyboard, in their order. Of the users that
    /// is only the one who is chosen: the arrows go from one to the next. The layout
    /// comes behind all fields, although it stands beside the first: whoever types a
    /// password twice goes from the one field to the other.
    fn stops(&self) -> Vec<Part> {
        let parts = self.items.iter().filter_map(|item| item.part);
        let mut parts: Vec<Part> =
            parts.filter(|part| !matches!(part, Part::Person(index) if *index != self.chosen)).collect();
        parts.sort_by_key(|part| match part {
            Part::Person(_) => 0,
            Part::Field(_) => 1,
            Part::Layout => 2,
            Part::Tick => 3,
            Part::Button(_) => 4,
        });
        parts
    }

    /// Hands the keyboard to the next part, or to the one before.
    fn step_focus(&mut self, back: bool) -> Step {
        let stops = self.stops();
        let at = stops.iter().position(|part| Some(*part) == self.focus).unwrap_or(0);
        let next = if back { at + stops.len() - 1 } else { at + 1 };
        self.set_focus(stops.get(next % stops.len().max(1)).copied());
        Step::Redraw
    }

    /// Chooses the user before or behind the one who is chosen.
    fn step_person(&mut self, back: bool) -> Step {
        let count = self.question.people().len();
        let was_on_person = matches!(self.focus, Some(Part::Person(_)));
        self.choose(if back { self.chosen + count - 1 } else { self.chosen + 1 } % count);
        if was_on_person {
            self.set_focus(Some(Part::Person(self.chosen)));
        }
        Step::Redraw
    }

    fn choose(&mut self, person: usize) {
        self.chosen = person;
        self.said = None;
        self.begin();
    }

    fn empty_field(&mut self, index: usize) {
        if let Some(field) = self.fields.get_mut(index) {
            field.set_text("");
            self.set_focus(Some(Part::Field(index)));
        }
    }

    /// A key went down or up.
    pub fn key(&mut self, key: &KeyEvent, now_ms: u64) -> Step {
        self.now_ms = now_ms;
        if !key.pressed || self.busy {
            return Step::Nothing;
        }
        let in_field = matches!(self.focus, Some(Part::Field(_)));
        // With Ctrl or Alt a key is a command, and the panel has none. Those that a
        // field has go into the field: Ctrl+A.
        let is_for_field = in_field && !matches!(key.key, Key::Enter | Key::Escape | Key::Tab | Key::Up | Key::Down);
        if key.modifiers.alt || key.modifiers.ctrl && !is_for_field {
            return Step::Nothing;
        }
        // What goes into the field answers nothing by itself. And whoever has typed a password into the
        // field of a full panel, where there is nothing else to be seen, does mean the Enter behind it.
        let is_meant = is_for_field || in_field && self.question.is_full();
        if self.is_early() && !is_meant {
            self.since_ms = now_ms;
            return Step::Nothing;
        }
        let has_people = self.question.people().len() > 1;
        match key.key {
            Key::Tab => self.step_focus(key.modifiers.shift),
            Key::Escape => self.escape(),
            Key::Enter => self.enter(),
            Key::Up | Key::Down if has_people => self.step_person(key.key == Key::Up),
            Key::Left | Key::Right if matches!(self.focus, Some(Part::Person(_))) => self.step_person(key.key == Key::Left),
            _ if in_field => self.type_in(key),
            Key::Up | Key::Left => self.step_focus(true),
            Key::Down | Key::Right => self.step_focus(false),
            Key::Character(' ') => self.focus.map_or(Step::Nothing, |part| self.activate(part)),
            _ => Step::Nothing,
        }
    }

    fn type_in(&mut self, key: &KeyEvent) -> Step {
        let Some(Part::Field(index)) = self.focus else {
            return Step::Nothing;
        };
        match self.fields.get_mut(index).map_or(Edited::No, |field| field.key(key)) {
            Edited::No => Step::Nothing,
            Edited::Refused(why) => self.say(why),
            Edited::Caret => Step::Redraw,
            Edited::Text => {
                self.said = None;
                self.redraw()
            }
        }
    }

    /// Escape says no where there is a no, and otherwise empties the field.
    fn escape(&mut self) -> Step {
        if !self.question.is_full() {
            return Step::Answered(self.no());
        }
        if self.fields.is_empty() {
            return Step::Nothing;
        }
        self.said = None;
        self.empty_field(0);
        self.redraw()
    }

    /// The answer that changes nothing.
    fn no(&self) -> Answer {
        if self.question.is_about_reach() { self.reach(Choice::No) } else { Answer::No }
    }

    fn reach(&self, choice: Choice) -> Answer {
        Answer::Reach { choice, for_now: self.for_now }
    }

    /// Enter goes from field to field, and behind the last one it is the button
    /// that answers. On a button it is that button. On the box to tick it is a no: the blank ticks it.
    fn enter(&mut self) -> Step {
        match self.focus {
            Some(Part::Tick) => Step::Answered(self.no()),
            Some(Part::Field(index)) if index + 1 < self.fields.len() => {
                self.set_focus(Some(Part::Field(index + 1)));
                Step::Redraw
            }
            Some(Part::Field(_)) => self.activate(Part::Button(self.answers_with())),
            Some(part) => self.activate(part),
            None => Step::Nothing,
        }
    }

    /// The button that takes what is in the fields, or allows no more than what was asked.
    fn answers_with(&self) -> Button {
        match &self.question {
            Question::SignIn { .. } => Button::SignIn,
            Question::Elevate { .. } | Question::Permission { .. } => Button::Allow,
            Question::NewPassword { .. } | Question::NewRecoveryKey => Button::Ok,
            Question::Server { to, .. } => network::this(to),
            Question::Entrance { .. } => Button::FromHome,
            Question::Network { .. } => Button::AtHome,
            Question::ScreenSize { .. } => Button::Keep,
            _ => Button::Unlock,
        }
    }

    /// Does what a part is there for.
    fn activate(&mut self, part: Part) -> Step {
        if !self.works(part) {
            return Step::Nothing;
        }
        let answer = match part {
            Part::Field(_) => return Step::Nothing,
            Part::Layout => return Step::NextLayout,
            Part::Tick => {
                self.for_now = !self.for_now;
                return Step::Redraw;
            }
            Part::Person(person) => {
                if person != self.chosen {
                    self.choose(person);
                }
                let gets_in = matches!(self.question, Question::SignIn { .. }) && self.fields.is_empty();
                if gets_in {
                    return self.activate(Part::Button(Button::SignIn));
                }
                if !self.fields.is_empty() {
                    self.set_focus(Some(Part::Field(0)));
                }
                return Step::Redraw;
            }
            Part::Button(button) => match button {
                Button::Ok if self.question == Question::NewRecoveryKey => return self.answer_password(),
                Button::Ok => return self.answer_new(),
                Button::Allow if matches!(self.question, Question::Permission { .. }) => Answer::Yes,
                Button::SignIn | Button::Unlock | Button::Allow => return self.answer_password(),
                Button::ThisServer | Button::ThisDevice | Button::ThisAddress | Button::FromHome => self.reach(Choice::This),
                Button::AllServers | Button::AllDevices | Button::FromAnywhere => self.reach(Choice::All),
                Button::AtHome | Button::Keep => Answer::Yes,
                Button::Cancel | Button::Refuse | Button::No | Button::Public | Button::GoBack => self.no(),
                Button::ChangeUser => Answer::OtherUser,
                Button::RecoveryKey => Answer::UseRecoveryKey,
                Button::Password => Answer::UsePassword,
                Button::Restart => Answer::Restart,
                Button::ShutDown => Answer::ShutDown,
            },
        };
        Step::Answered(answer)
    }

    fn answer_password(&mut self) -> Step {
        // Without anybody whose password it could be there is no answer. No list
        // of users is like that.
        if !self.question.is_about_a_disk() && self.person().is_none() {
            return Step::Nothing;
        }
        let text = match self.fields.first() {
            // An Enter too many is not a wrong password.
            Some(field) if field.is_empty() => {
                return self.say(if self.question.wants_key() {
                    tr("Type the recovery key first.")
                } else {
                    tr("Type the password first.")
                });
            }
            Some(field) => Secret::of(field),
            None => Secret(Zeroizing::default()),
        };
        Step::Answered(Answer::Password { user: self.user(), text })
    }

    fn answer_new(&mut self) -> Step {
        let (needs_old, is_disk) = match &self.question {
            Question::NewPassword { whose, old } => (*old, *whose == Whose::Disk),
            _ => return Step::Nothing,
        };
        // The present one, if it is asked for, the new one, the new one again.
        let new = usize::from(needs_old);
        let typed = |index: usize| self.fields[index].secret().unwrap_or_default();
        if needs_old && typed(0).is_empty() {
            self.empty_field(0);
            return self.say(tr("Type the present password first."));
        }
        if typed(new) != typed(new + 1) {
            self.empty_field(new + 1);
            return self.say(tr("The two passwords are not the same."));
        }
        if is_disk && typed(new).is_empty() {
            return self.say(tr("An encrypted disk needs a password."));
        }
        Step::Answered(Answer::NewPassword {
            old: needs_old.then(|| Secret::of(&self.fields[0])),
            new: Secret::of(&self.fields[new]),
        })
    }

    /// The mouse did something at a place on the screen.
    pub fn mouse(&mut self, at: (i32, i32), what: Press, now_ms: u64) -> Step {
        self.now_ms = now_ms;
        let (x, y) = at;
        let under = self.items.iter().find(|item| item.part.is_some() && item.area.contains(x, y)).and_then(|item| item.part);
        let changed = mem::replace(&mut self.hovered, under) != under;
        match what {
            Press::Move => match self.pressed {
                Some(Part::Field(index)) => {
                    self.fields[index].drag(x);
                    Step::Redraw
                }
                _ if changed => Step::Redraw,
                _ => Step::Nothing,
            },
            Press::Down { clicks } => {
                let is_early = self.is_early();
                self.pressed = under.filter(|part| self.works(*part) && (!is_early || matches!(part, Part::Field(_))));
                match self.pressed {
                    Some(Part::Field(index)) => {
                        self.set_focus(self.pressed);
                        self.fields[index].press(x, clicks, false);
                        Step::Redraw
                    }
                    Some(_) => Step::Redraw,
                    None if changed => Step::Redraw,
                    None => Step::Nothing,
                }
            }
            Press::Up => match self.pressed.take() {
                Some(Part::Field(index)) => {
                    self.fields[index].release();
                    Step::Redraw
                }
                // A click is one only where it began.
                Some(part) if under == Some(part) => match self.activate(part) {
                    Step::Nothing => Step::Redraw,
                    step => step,
                },
                Some(_) => Step::Redraw,
                None if changed => Step::Redraw,
                None => Step::Nothing,
            },
        }
    }

    // --- What the tests read ---------------------------------------------------

    /// What is on the panel in one line, for the lines a test build writes:
    /// `sign in: Anna, field empty`. Never what is in a field, nor how long it
    /// is. It can name a server, which the log of a usual build never does.
    pub fn state(&self) -> String {
        let name = self.person().map_or("", |user| &user.name);
        let mut state = match &self.question {
            Question::SignIn { .. } => format!("sign in: {name}"),
            Question::Unlock { .. } => format!("locked: {name}"),
            Question::Elevate { program, reason, .. } => format!("administrator: {program} ({reason}), {name}"),
            Question::Permission { program, asks, servers, .. } if servers.is_empty() => format!("permission: {program} ({asks})"),
            Question::Permission { program, asks, servers, .. } => format!("permission: {program} ({asks}; {servers})"),
            Question::Server { by, to } => format!("server: {by} to {}", network::place(to)),
            Question::Entrance { by, port, protocol } => format!("way in: {by} at {port}/{}", network::name_of(*protocol)),
            Question::Network { network } => format!("network: {network}"),
            Question::NewPassword { whose: Whose::User(user), .. } => format!("new password: {user}"),
            Question::NewPassword { whose: Whose::Disk, .. } => String::from("new password: the disk"),
            Question::Disk { label, .. } => format!("disk: {label}"),
            Question::RecoveryKey => String::from("recovery key"),
            Question::Volume { name, by_key: false } => format!("volume: {name}"),
            Question::Volume { name, by_key: true } => format!("volume: {name}, recovery key"),
            Question::NewRecoveryKey => String::from("new recovery key"),
            Question::ScreenSize { size, .. } => format!("screen size: {size}"),
            Question::Notice { heading, .. } => format!("notice: {heading}"),
        };
        for field in &self.fields {
            state += if field.is_empty() { ", field empty" } else { ", field filled" };
        }
        if self.for_now {
            state += ", until it ends";
        }
        if self.busy {
            state += ", busy";
        }
        if self.wait_left() > 0 {
            state += &format!(", {} s to wait", self.wait_left());
        }
        if let Some(said) = &self.said {
            state += &format!("; \"{said}\"");
        }
        state
    }
}

#[cfg(test)]
mod tests;
