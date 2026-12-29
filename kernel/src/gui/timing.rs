//! Test builds only: how quickly the windows react, measured where the
//! system sees it, with the time-stamp counter of the processor as the
//! clock. Five things are measured:
//!
//! * a reaction: from the moment the desktop hands a key, a press of a
//!   mouse button or a turn of the wheel to a window, until the program of
//!   that window has shown what it drew next;
//! * a hand-over: the copy of what a program drew in its own memory into
//!   the window that the desktop shows;
//! * a frame: the desktop painting what has changed on the screen and
//!   copying it there;
//! * the way to the screen: from the moment a driver has reported a key, a click
//!   or a movement of the mouse until the screen shows what came of it, which is
//!   what the user waits for. All tasks on the way have to get a processor in time
//!   for that. For a key and a click in a window that is the next picture of its
//!   program, or the menu that it opens; for everything that the mouse does it is
//!   the next frame. How much of that time the processor was with programs that nobody
//!   works with is measured as well: that says whether somebody had to wait for them, on a
//!   slow computer as on a fast one, and also if something else has kept that computer busy;
//! * the pixels: how many were drawn for the pictures of the screen, and how many
//!   went there, which are the same on every computer; and how long either took,
//!   which says what would make that one quicker.
//!
//! The first picture of every window is told to the tests as it comes, the
//! rest when the desktop stops ([`report`]), but for the way to the screen and the pixels,
//! which are told whenever a test wants to know them ([`report_ways`]). A program does not draw after
//! everything that is typed (a key it has no use for, a click on nothing),
//! and such a "reaction" ends with the next picture it shows for a reason
//! of its own, the blinking of the caret for one. That is why the report
//! says within which time half of them and nine in ten of them were over,
//! beside the average and the longest.
//!
//! Nothing here is part of a normal build.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::klog;
#[cfg(feature = "crash-test")]
use crate::klog::log_info;
use crate::sync::SpinLock;
use crate::task;
use crate::time::{self, microseconds};

/// Classes of length: four for each doubling of the microseconds.
const CLASSES: usize = 4 * 32;

/// The class of a length in microseconds, and the length below which
/// everything in that class lies.
fn class_of(microseconds: u64) -> (usize, u64) {
    if microseconds < 4 {
        return (microseconds as usize, microseconds + 1);
    }
    let doubling = 63 - microseconds.leading_zeros() as u64;
    let quarter = (microseconds >> (doubling - 2)) & 3;
    let class = (4 * doubling + quarter) as usize;
    if class >= CLASSES {
        return (CLASSES - 1, u64::MAX);
    }
    (class, (4 + quarter + 1) << (doubling - 2))
}

/// The length below which everything in a class lies.
fn limit_of(class: usize) -> u64 {
    // Nothing is ever put into the classes 4 to 7.
    if class < 8 {
        return class as u64 + 1;
    }
    let (doubling, quarter) = (class as u64 / 4, class as u64 % 4);
    (4 + quarter + 1) << (doubling - 2)
}

/// The class within which `share` of every `of` things that were counted lie, if they are
/// counted by their classes.
fn class_within(classes: &[AtomicU64], share: u64, of: u64) -> Option<usize> {
    let count: u64 = classes.iter().map(|times| times.load(Ordering::Relaxed)).sum();
    let wanted = (count * share).div_ceil(of).max(1);
    let mut seen = 0;
    classes.iter().position(|times| {
        seen += times.load(Ordering::Relaxed);
        seen >= wanted
    })
}

/// How often something happened, how long it took in all, how long the
/// longest time was, and how many times fell into each class of length.
pub struct Stat {
    count: AtomicU64,
    /// In cycles of the time-stamp counter, like `most`.
    total: AtomicU64,
    most: AtomicU64,
    classes: [AtomicU64; CLASSES],
}

impl Stat {
    const fn new() -> Self {
        Self {
            count: AtomicU64::new(0),
            total: AtomicU64::new(0),
            most: AtomicU64::new(0),
            classes: [const { AtomicU64::new(0) }; CLASSES],
        }
    }

    pub fn add(&self, cycles: u64) {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.total.fetch_add(cycles, Ordering::Relaxed);
        self.most.fetch_max(cycles, Ordering::Relaxed);
        self.classes[class_of(microseconds(cycles)).0].fetch_add(1, Ordering::Relaxed);
    }

    /// Forgets everything.
    #[cfg(feature = "crash-test")]
    fn clear(&self) {
        for number in [&self.count, &self.total, &self.most].into_iter().chain(&self.classes) {
            number.store(0, Ordering::Relaxed);
        }
    }

    /// The length, in microseconds, within which `share` of every `of`
    /// times were over: the upper end of the class the last of them is in.
    fn within(&self, share: u64, of: u64) -> u64 {
        class_within(&self.classes, share, of).map_or(0, limit_of)
    }

    /// The numbers in words; `what` is what was counted.
    fn describe(&self, what: &str) -> String {
        let count = self.count.load(Ordering::Relaxed);
        if count == 0 {
            return format!("no {what}");
        }
        format!(
            "{count} {what}: half within {} us, nine in ten within {} us, {} us on average, {} us at most",
            self.within(1, 2),
            self.within(9, 10),
            microseconds(self.total.load(Ordering::Relaxed)) / count,
            microseconds(self.most.load(Ordering::Relaxed))
        )
    }
}

static REACTIONS: Stat = Stat::new();
static HAND_OVERS: Stat = Stat::new();
/// The pixels that were handed over, all of them together.
static PIXELS: AtomicU64 = AtomicU64::new(0);
pub static FRAMES: Stat = Stat::new();
/// When the program manager was asked for the program it is starting
/// right now; zero if it is starting none.
static ASKED_FOR: AtomicU64 = AtomicU64::new(0);

/// What the user does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Key,
    /// A button of the mouse, or the wheel.
    Click,
    Movement,
}

const INPUTS: usize = 3;

/// A moment, and how long the processors had been with programs until then that nobody works
/// with.
#[derive(Clone, Copy)]
pub struct Moment {
    /// Zero if it stands for none.
    at: u64,
    lesser: u64,
}

impl Moment {
    pub const NONE: Self = Self { at: 0, lesser: 0 };

    pub fn now() -> Self {
        Self { at: now(), lesser: task::time_of_lesser() }
    }

    fn is_any(self) -> bool {
        self.at != 0
    }
}

/// The way to the screen of each [`Input`].
static WAYS: [Stat; INPUTS] = [const { Stat::new() }; INPUTS];
/// How many ways of each kind there were by the part of their time that the processor was with
/// programs which nobody works with, in hundredths.
static WAITED: [[AtomicU64; 101]; INPUTS] = [const { [const { AtomicU64::new(0) }; 101] }; INPUTS];
/// When the event came that the desktop is looking at.
static LOOKED_AT: SpinLock<Moment> = SpinLock::new("timing-event", Moment::NONE);
/// The windows show by now what came of an event, and the screen may not yet: when the
/// first event of each kind came for which that is so.
static ON_THE_WAY: SpinLock<[Moment; INPUTS]> = SpinLock::new("timing-ways", [Moment::NONE; INPUTS]);

/// The desktop looks at an event that has come at `came`.
pub fn looks_at(came: Moment) {
    *LOOKED_AT.lock() = came;
}

/// What the desktop has done for what has just been looked at will be on the screen with
/// the next frame, or the picture of a window is that has answered an event of `at`.
fn is_on_the_way(input: Input, came: Moment) {
    let first = &mut ON_THE_WAY.lock()[input as usize];
    if !first.is_any() {
        *first = came;
    }
}

/// The mouse has moved the pointer, or has done something to what the desktop itself shows.
pub fn pointer_moved() {
    let came = *LOOKED_AT.lock();
    is_on_the_way(Input::Movement, came);
}

/// What is on its way to the screen. Asked for before the desktop collects what it has to
/// draw: what comes after that is there for the next frame.
pub fn on_the_way() -> [Moment; INPUTS] {
    core::mem::replace(&mut *ON_THE_WAY.lock(), [Moment::NONE; INPUTS])
}

/// What was on its way is on the screen.
pub fn arrived(on_the_way: [Moment; INPUTS]) {
    if !on_the_way.iter().any(|since| since.is_any()) {
        return;
    }
    let now = Moment::now();
    for ((way, waited), since) in WAYS.iter().zip(&WAITED).zip(on_the_way).filter(|(_, since)| since.is_any()) {
        let cycles = now.at.saturating_sub(since.at);
        way.add(cycles);
        // With several processors those programs can have the others meanwhile, all of the time and more.
        let part = now.lesser.saturating_sub(since.lesser).saturating_mul(100) / cycles.max(1);
        waited[part.min(100) as usize].fetch_add(1, Ordering::Relaxed);
    }
}

/// What the desktop has painted since somebody last asked: how many pictures, how many pixels
/// were drawn for them (one that lies in several windows counts for each that was drawn
/// there) and in how many cycles, and how many went to the screen, and in how many.
static PAINTED: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// The desktop has brought a picture to the screen: so many pixels drawn, so many shown, and how
/// long each has taken.
pub fn painted(drawn: (u64, u64), shown: (u64, u64)) {
    for (number, more) in PAINTED.iter().zip([1, drawn.0, drawn.1, shown.0, shown.1]) {
        number.fetch_add(more, Ordering::Relaxed);
    }
}

/// Says in the log how long the ways to the screen were since the last time, and how much
/// was painted for them, and begins anew. A command of the Command Prompt asks for it, which
/// only some test builds have. (It is the log and not the serial port alone, because few
/// computers have one, and the times are those of the computer.)
#[cfg(feature = "crash-test")]
pub fn report_ways() {
    for ((way, waited), what) in WAYS.iter().zip(&WAITED).zip(["keys", "clicks", "movements"]) {
        log_info!("desktop| to the screen: {}", way.describe(what));
        let part = |share, of| class_within(waited, share, of).unwrap_or(0);
        log_info!(
            "desktop| to the screen: of that time of {what} other programs had up to {} hundredths in half of them, up to {} in nine of ten",
            part(1, 2),
            part(9, 10)
        );
        way.clear();
        waited.iter().for_each(|times| times.store(0, Ordering::Relaxed));
    }
    let [pictures, drawn, drawing, shown, showing] = PAINTED.each_ref().map(|number| number.swap(0, Ordering::Relaxed));
    log_info!(
        "desktop| painted: {pictures} pictures, {drawn} pixels drawn in {} us, {shown} pixels to the screen in {} us",
        microseconds(drawing),
        microseconds(showing)
    );
}

/// The clock: cycles of the time-stamp counter.
pub fn now() -> u64 {
    time::stamp()
}

/// The program manager begins (`true`) or has done (`false`) starting a
/// program that somebody asked for.
pub fn starting(begins: bool) {
    ASKED_FOR.store(if begins { now() } else { 0 }, Ordering::Release);
}

/// What is measured about one window.
pub struct WindowTiming {
    /// When the program of the window was asked for, if the program
    /// manager was; when the window was made, if not.
    began: u64,
    /// Whether `began` is the moment the program was asked for.
    asked_for: bool,
    /// The program has shown its first picture.
    shown: AtomicBool,
    /// When the user did something to the window that the program has not
    /// answered with a picture yet; zero if there is nothing of the kind.
    asked: AtomicU64,
    /// When the event had come which that was, and whether it was a key.
    came: SpinLock<Moment>,
    was_key: AtomicBool,
}

impl WindowTiming {
    pub fn new() -> Self {
        let asked_for = ASKED_FOR.swap(0, Ordering::AcqRel);
        Self {
            began: if asked_for != 0 { asked_for } else { now() },
            asked_for: asked_for != 0,
            shown: AtomicBool::new(false),
            asked: AtomicU64::new(0),
            came: SpinLock::new("timing-window", Moment::NONE),
            was_key: AtomicBool::new(false),
        }
    }

    /// The desktop hands the window something the user did.
    pub fn asked(&self, input: Input) {
        // The first of several counts: the picture answers all of them.
        if self.asked.compare_exchange(0, now(), Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            self.was_key.store(input == Input::Key, Ordering::Relaxed);
            let came = *LOOKED_AT.lock();
            *self.came.lock() = came;
        }
    }

    /// The window shows what has come of the last thing that the user did to it, or the
    /// desktop does for it, with a menu.
    pub fn answered(&self) {
        let came = core::mem::replace(&mut *self.came.lock(), Moment::NONE);
        if came.is_any() {
            is_on_the_way(if self.was_key.load(Ordering::Relaxed) { Input::Key } else { Input::Click }, came);
        }
    }

    /// The program of window `id` has shown a picture.
    fn shown(&self, id: u32, at: u64) {
        let asked = self.asked.swap(0, Ordering::AcqRel);
        if asked != 0 {
            REACTIONS.add(at.saturating_sub(asked));
        }
        self.answered();
        if !self.shown.swap(true, Ordering::AcqRel) {
            klog::show_aside(format!(
                "desktop| timing: window {id} showed its first picture {} ms after {}",
                microseconds(at.saturating_sub(self.began)) / 1000,
                if self.asked_for { "its program was asked for" } else { "it was made" }
            ));
        }
    }

    /// The program of window `id` has handed over a picture of `pixels`
    /// pixels; the copy began at `began`.
    pub fn handed_over(&self, id: u32, began: u64, pixels: u64) {
        if pixels == 0 {
            return;
        }
        let at = now();
        HAND_OVERS.add(at.saturating_sub(began));
        PIXELS.fetch_add(pixels, Ordering::Relaxed);
        self.shown(id, at);
    }
}

/// Tells the tests what was measured since the start.
pub fn report() {
    klog::show_aside(format!(
        "desktop| timing: {}; {}, {} KiB in all; {}",
        REACTIONS.describe("reactions to input"),
        HAND_OVERS.describe("pictures handed over"),
        PIXELS.load(Ordering::Relaxed) * 4 / 1024,
        FRAMES.describe("frames")
    ));
}
