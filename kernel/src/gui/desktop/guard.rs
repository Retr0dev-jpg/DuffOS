//! The guard: the panel in which the system asks for passwords, and for a yes or
//! a no.
//!
//! The desktop's own task shows it, over everything else. While it is there every
//! key and everything the mouse does goes to it, and nothing to a window: no
//! program has the keyboard, is told of a key, or can open a menu, carry something
//! or come to the front of the panel. Windows come and go behind it as they like. The
//! keys of the desktop itself rest as well (Alt+Tab, the system key, Ctrl+Shift+Esc),
//! all but the system key with the space bar, which changes the layout of the keyboard:
//! a password typed on another layout than it was made with is a wrong one.
//!
//! There are two forms ([`Question::is_full`]). A **question** stands over what is on the
//! screen, which is darkened and goes on. A **full** panel is all there is: the
//! windows are not painted at all. What a program tells the user meanwhile shows beside
//! it with its title and the name of the program, and no more (`notices`).
//!
//! What the panel does with a key or a click, and how it looks, is in
//! `duffos_guard::panel`, and which question is shown first in
//! `duffos_guard::waiting`. Both are tested without a screen. Here is what the desktop
//! does with them; the other side, whoever has something to ask, is in `asking`.
//!
//! # When it comes and goes
//!
//! A program can ask when it likes, and the computer is locked by itself after a while. So the panel comes and goes
//! under the hands of somebody who means something else. In its first moment no button of it does
//! anything, and what comes in the moment after the last one still belongs to it:
//! the second click of a double click on "Allow" is not one for the window that was behind it.
//! Both are rules of `duffos_guard::panel`, for every question alike.
//!
//! # What was typed
//!
//! A password stands in one place while it is typed, in the field of the panel, and in
//! one more on its way to whoever has asked. Both are wiped when they are done with.
//! The queue of the input keeps nothing of a key that was taken out of it
//! ([`crate::input`]). A key that belongs to the panel and comes when that has just gone
//! gets to no window either ([`Meant`]).

mod asking;
#[cfg(any(feature = "crash-test", feature = "ask-alone"))]
pub mod trial;

pub use asking::{ask, before_the_first_picture, reap, run_alone, stand};

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_gfx::theme::{SHADOW_OFFSET, SHADOW_SPREAD};
use duffos_guard::panel::{Answer, MOMENT_MS, Meant, Panel, Press, Question, Step, What};
use duffos_guard::waiting::{AT_ONCE, Waiting};
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};
use duffos_kcore::mouse::Buttons;

use super::geometry::Hit;
use super::mouse::{DOUBLE_CLICK_TICKS, Drag};
use super::paint::Pointer;
use super::{Desktop, REDRAW, wake_desktop};
use crate::gui::canvas::Rect;
use crate::gui::window::{MouseButton, WindowEvent};
use crate::input;
use crate::klog::log_ok;
use crate::power::{self, Action};
use crate::settings;
use crate::sync::{Mutex, WaitList};
use crate::time;

/// As long as a click can be the second one of a double click, the panel that has gone keeps it.
const _: () = assert!(DOUBLE_CLICK_TICKS * time::MS_PER_TICK <= MOMENT_MS);

/// Everything that somebody asks. The lock is held for a moment each time, and no
/// other lock is taken meanwhile.
static WAITING: Mutex<Waiting> = Mutex::new("guard", Waiting::new());
/// Those who wait for an answer.
static ASKERS: WaitList = WaitList::new();
/// Something is asked, was judged or was taken back since the desktop looked.
static NEWS: AtomicBool = AtomicBool::new(false);
/// How many questions were asked since the start.
static ASKED: AtomicUsize = AtomicUsize::new(0);

/// Has the desktop look at what is asked.
fn news() {
    NEWS.store(true, Ordering::Release);
    wake_desktop();
}

/// Test builds only: tells the serial port what is asked and how that stands. Never
/// what was typed, nor how much of it there is.
#[cfg(feature = "test-mirror")]
fn tell(line: fmt::Arguments<'_>) {
    crate::klog::show_aside(alloc::format!("guard| {line}"));
}
#[cfg(not(feature = "test-mirror"))]
fn tell(_line: fmt::Arguments<'_>) {}

/// Whether nobody is to see what is on the screen: the computer is locked, or nobody
/// has signed in.
pub fn is_locked() -> bool {
    WAITING.lock().is_full()
}

/// Says on the panel that the computer is locked with that something in `program`
/// is not saved: whoever wanted to switch it off learns why it stays on.
pub fn say_unsaved(program: &str) {
    WAITING.lock().say_unsaved(program);
    news();
}

/// Says until when a user has to wait before he can type a password, because he had typed wrong
/// ones before the computer was switched off.
pub fn wait(user: u16, until_ms: u64) {
    WAITING.lock().wait(user, until_ms);
}

/// Whatever is asked gets no for an answer, because the system shuts down or the user signs out: a program that
/// waits for one is to end by itself. A lock stays as long as there is a desktop.
pub fn withdraw_questions() {
    if WAITING.lock().withdraw_questions() {
        ASKERS.wake_all();
        news();
    }
}

/// Whoever waits for an answer looks whether he still wants one: what he has asked about may
/// be gone.
pub fn ask_whether_it_is_over() {
    ASKERS.wake_all();
}

/// The line of the log about the start.
pub fn log_start() {
    log_ok!("Started guard (asks for passwords and permissions; up to {AT_ONCE} questions wait)");
}

/// The line of the log about the end.
pub fn log_stop() {
    let asked = ASKED.load(Ordering::Relaxed);
    log_ok!("Stopped guard ({asked} {} since boot)", if asked == 1 { "question" } else { "questions" });
}

/// The desktop is over: whatever is still asked gets no for an answer.
pub(super) fn end() {
    WAITING.lock().withdraw_all();
    ASKERS.wake_all();
}

/// What the desktop keeps of the panel.
#[derive(Default)]
pub(super) struct Guard {
    open: Option<Open>,
    /// Which keys and clicks belong to it, also when it has just gone.
    meant: Meant,
}

/// The panel while it is there.
struct Open {
    /// The number of the question.
    number: u32,
    panel: Panel,
    /// The user has answered, and nobody has said yet what came of that.
    is_answered: bool,
    /// What it takes of the screen: the panel with its shadow, and whatever stands
    /// at the lower edge.
    places: [Rect; 2],
    /// What the tests were told last.
    told: String,
}

impl Open {
    /// Finds out again what the panel takes of the screen.
    fn measure(&mut self) -> [Rect; 2] {
        let panel = self.panel.area();
        let beside = self
            .panel
            .layout()
            .iter()
            .filter(|item| item.area.intersect(&panel).is_empty())
            .fold(Rect::default(), |all, item| all.union(&item.area));
        // With the line around a button that has the keyboard.
        self.places = [panel.inset(-(SHADOW_SPREAD + SHADOW_OFFSET)), beside.inset(-4)];
        self.places
    }
}

impl Guard {
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether the panel is all there is to see.
    pub(super) fn is_full(&self) -> bool {
        self.panel().is_some_and(|panel| panel.question().is_full())
    }

    pub(super) fn panel(&self) -> Option<&Panel> {
        self.open.as_ref().map(|open| &open.panel)
    }

    /// The shape of the pointer at this place, if it is over the panel.
    pub(super) fn pointer(&self, (x, y): (i32, i32)) -> Option<Pointer> {
        let is_field = |what: &What| matches!(what, What::Field(_));
        let over_field = self.panel()?.layout().iter().any(|item| is_field(&item.what) && item.area.contains(x, y));
        Some(if over_field { Pointer::Text } else { Pointer::Arrow })
    }

    /// Whether a key belongs to the panel and gets to nobody else ([`Meant::keeps_key`]).
    pub(super) fn keeps(&mut self, event: &KeyEvent) -> bool {
        self.meant.keeps_key(event)
    }

    /// Whether what the mouse buttons do still belongs to a panel that has gone.
    pub(super) fn keeps_buttons(&mut self, at: (i32, i32), before: Buttons, now: Buttons) -> bool {
        let keeps = self.meant.keeps_buttons(at, before, now, time::uptime_ms());
        if keeps && now.goes_beyond(before) {
            tell(format_args!("kept a click at {} {}", at.0, at.1));
        }
        keeps
    }

    /// The screen shows what there is now.
    pub(super) fn is_shown(&mut self) {
        self.meant.is_shown(time::uptime_ms());
    }
}

impl Desktop {
    /// Brings the panel up to date with what is asked: it comes, goes, asks something
    /// else, or is told what came of an answer.
    pub(super) fn follow_guard(&mut self) {
        // Whoever shuts the computer down is asked about unsaved work next, in a window. Not so
        // behind a lock, where nobody gets to see that window: the shutdown may be refused there
        // (`apps::close_unsaved`), and then what is asked behind the lock is asked on.
        if self.guard.is_open() && power::is_requested() && !is_locked() {
            withdraw_questions();
        }
        if !NEWS.swap(false, Ordering::AcqRel) {
            return;
        }
        let (shown, verdict, waits) = {
            let mut waiting = WAITING.lock();
            let shown = waiting.shown().map(|(number, question, is_answered)| (number, question.clone(), is_answered));
            let (verdict, waits) = match &shown {
                Some((number, ..)) => (waiting.take_verdict(*number), waiting.waits(*number)),
                None => (None, Vec::new()),
            };
            (shown, verdict, waits)
        };
        let Some((number, question, is_answered)) = shown else {
            self.close_guard();
            return;
        };
        let was_full = self.guard.is_full();
        let is_new = self.guard.open.as_ref().is_none_or(|open| open.number != number);
        if is_new {
            self.open_guard(number, question, is_answered, &waits);
        }
        if let (Some(verdict), Some(open)) = (verdict, self.guard.open.as_mut()) {
            open.is_answered = false;
            // How long somebody waits counts from now.
            open.panel.tick(time::uptime_ms());
            open.panel.judged(verdict);
        }
        self.show_guard();
        if is_new || self.guard.is_full() != was_full {
            self.uncover();
        }
    }

    /// Puts a question on the screen, in the place of another one if there was one. `waits`
    /// says who cannot type a password yet, and until when.
    fn open_guard(&mut self, number: u32, question: Question, is_answered: bool, waits: &[(u16, u64)]) {
        if !self.guard.is_open() {
            self.make_way();
        }
        let mut panel = Panel::new(question, self.screen(), time::uptime_ms());
        panel.busy(is_answered);
        for &(user, until_ms) in waits {
            panel.wait(user, until_ms);
        }
        panel.mouse(self.pointer, Press::Move, time::uptime_ms());
        let told = String::new();
        self.guard.meant.came();
        self.guard.open = Some(Open { number, panel, is_answered, places: Default::default(), told });
        self.tick_guard();
    }

    /// Takes the panel off the screen, and what was typed with it.
    fn close_guard(&mut self) {
        let Some(open) = self.guard.open.take() else {
            return;
        };
        self.guard.meant.went(open.places, self.buttons);
        // Its release is not to open the Menu, nor is the next click to be the second of
        // two.
        self.system_key.used();
        self.last_click = None;
        tell(format_args!("closed"));
        self.uncover();
    }

    /// Another part of what is behind the panel is to be seen than before: all of the
    /// screen is painted again.
    pub(super) fn uncover(&mut self) {
        self.add_damage(self.screen());
        // Nobody has looked for what the windows have drawn behind a full panel.
        REDRAW.store(true, Ordering::Release);
        self.update_notices();
        self.refresh_hover();
    }

    /// Ends whatever the user was doing on the desktop, before the panel comes or somebody else
    /// signs in.
    ///
    /// A window that is being moved stays where it is, and takes no place at an edge of the
    /// screen: nobody has let go of it. A window in which a button is held is told that it
    /// was let go outside of it, which chooses nothing there.
    pub(super) fn make_way(&mut self) {
        self.close_panels();
        self.drop_hint();
        self.sign_rest = None;
        self.resting = None;
        self.left_preview = None;
        self.switching = None;
        self.last_click = None;
        self.system_key.used();
        match self.drag {
            Drag::Client(id) => {
                let held = self.buttons;
                for (button, is_held) in
                    [(MouseButton::Left, held.left), (MouseButton::Right, held.right), (MouseButton::Middle, held.middle)]
                {
                    if is_held {
                        self.send_to(id, WindowEvent::MouseUp { x: -1, y: -1, button });
                    }
                }
            }
            Drag::Move { id, .. } | Drag::Resize { id, .. } => {
                if let Some(index) = self.index_of(id) {
                    self.tell_frame(index);
                }
            }
            _ => {}
        }
        self.end_hold("the system has something to ask");
        self.follow_edge();
        if let Some(inside) = self.inside.take() {
            self.send_to(inside, WindowEvent::MouseLeave);
        }
        self.notices_held = false;
        self.hover = Hit::Background;
    }

    /// Paints the panel again, wherever it has moved to, and tells the tests how things
    /// stand if that has changed.
    fn show_guard(&mut self) {
        let is_full = self.guard.is_full();
        let Some(open) = self.guard.open.as_mut() else {
            return;
        };
        let before = open.places;
        let now = open.measure();
        if cfg!(feature = "test-mirror") {
            let state = open.panel.state();
            if state != open.told {
                tell(format_args!("{state}"));
                open.told = state;
            }
        }
        for rect in before.into_iter().chain(now) {
            self.add_damage(rect);
        }
        // There may be more room for the notices beside it now, or less.
        if is_full && now[0] != before[0] {
            self.update_notices();
        }
    }

    /// Lets the time go on for the panel, and tells it what the keyboard and the clock
    /// say.
    pub(super) fn tick_guard(&mut self) {
        if !self.guard.is_open() {
            return;
        }
        let (_, time) = self.clock_text();
        let Some(open) = self.guard.open.as_mut() else {
            return;
        };
        let steps = [
            open.panel.tick(time::uptime_ms()),
            open.panel.set_time(&time),
            open.panel.set_layout(settings::layouts().layout.sign),
            open.panel.set_caps_lock(input::is_caps_lock_on()),
        ];
        // Nobody has answered in time.
        if let Some(over) = steps.iter().find(|step| matches!(step, Step::Answered(_))) {
            self.guard_step(over.clone());
        } else if steps.contains(&Step::Redraw) {
            self.show_guard();
        }
    }

    /// The settings are not the same as before: the panel may be in another language, or
    /// in other colours.
    pub(super) fn refit_guard(&mut self) {
        let screen = self.screen();
        if let Some(open) = self.guard.open.as_mut() {
            open.panel.fit(screen);
            self.show_guard();
        }
    }

    /// A key that belongs to the panel ([`Guard::keeps`]).
    pub(super) fn guard_key(&mut self, event: KeyEvent) {
        if event.key == Key::System {
            self.system_key.changed(event.pressed);
        }
        if event.pressed {
            self.system_key.used();
        }
        if event.key == Key::System || !self.guard.is_open() {
            return;
        }
        self.tick_guard();
        if self.system_key.is_held() {
            if event.pressed && event.key == Key::Character(' ') && event.modifiers == Modifiers::default() {
                self.next_layout();
            }
            return;
        }
        if let Some(open) = self.guard.open.as_mut() {
            let step = open.panel.key(&event, time::uptime_ms());
            self.guard_step(step);
        }
    }

    /// The mouse did something, and the pointer is where [`Self::pointer`] says.
    pub(super) fn guard_mouse(&mut self, what: Press) {
        let at = self.pointer;
        if let Some(open) = self.guard.open.as_mut() {
            let step = open.panel.mouse(at, what, time::uptime_ms());
            self.guard_step(step);
        }
    }

    /// The left button went down or up. The others have nothing to do on the panel.
    pub(super) fn guard_button(&mut self, is_down: bool) {
        if is_down {
            self.system_key.used();
            let clicks = self.count_click(Hit::Background);
            self.guard_mouse(Press::Down { clicks });
        } else {
            self.guard_mouse(Press::Up);
        }
    }

    /// The next layout for the keyboard, if the user has chosen several.
    fn next_layout(&mut self) {
        if settings::change_layout() {
            self.read_signs();
            self.tick_guard();
        }
    }

    /// Does what follows from a key or a click.
    fn guard_step(&mut self, step: Step) {
        let is_alone = self.is_alone;
        let Some(open) = self.guard.open.as_mut() else {
            return;
        };
        let answer = match step {
            Step::Nothing => return,
            Step::NextLayout => return self.next_layout(),
            Step::Answered(answer) if !open.is_answered => answer,
            Step::Redraw | Step::Answered(_) => return self.show_guard(),
        };
        // To switch the computer off nobody has to be asked, just as in the Menu.
        let action = match answer {
            Answer::Restart => Some(Action::Reboot),
            Answer::ShutDown => Some(Action::PowerOff),
            _ => None,
        };
        if let Some(action) = action.filter(|_| !is_alone) {
            power::request(action);
            return self.show_guard();
        }
        open.is_answered = true;
        if answer.takes_time() {
            open.panel.busy(true);
        }
        WAITING.lock().answer(open.number, answer);
        ASKERS.wake_all();
        self.show_guard();
    }

    /// The desktop ends with the panel on the screen: nothing of it stays in the copy of the
    /// screen and in the letters that are kept, which go back to the memory. A recovery key can
    /// be read there.
    pub(super) fn wipe_guard(&mut self) {
        if self.guard.open.take().is_some() {
            self.back.wipe();
            self.glyphs.wipe();
        }
    }
}
