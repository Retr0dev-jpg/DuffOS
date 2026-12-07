//! Test builds only: how quickly the windows react, measured where the
//! system sees it, with the time-stamp counter of the processor as the
//! clock. Three things are measured:
//!
//! * a reaction: from the moment the desktop hands a key, a press of a
//!   mouse button or a turn of the wheel to a window, until the program of
//!   that window has shown what it drew next;
//! * a hand-over: the copy of what a program drew in its own memory into
//!   the window that the desktop shows;
//! * a frame: the desktop painting what has changed on the screen and
//!   copying it there.
//!
//! The first picture of every window is told to the tests as it comes, the
//! rest when the desktop stops ([`report`]). A program does not draw after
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

use crate::arch::cpu;
use crate::drivers::serial;
use crate::time;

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

    /// The length, in microseconds, within which `share` of every `of`
    /// times were over: the upper end of the class the last of them is in.
    fn within(&self, share: u64, of: u64) -> u64 {
        let wanted = (self.count.load(Ordering::Relaxed) * share).div_ceil(of).max(1);
        let mut seen = 0;
        for (class, times) in self.classes.iter().enumerate() {
            seen += times.load(Ordering::Relaxed);
            if seen >= wanted {
                return limit_of(class);
            }
        }
        0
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

/// The clock: cycles of the time-stamp counter.
pub fn now() -> u64 {
    cpu::rdtsc()
}

fn microseconds(cycles: u64) -> u64 {
    (cycles as u128 * 1_000_000 / time::tsc_hz().max(1) as u128) as u64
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
}

impl WindowTiming {
    pub fn new() -> Self {
        let asked_for = ASKED_FOR.swap(0, Ordering::AcqRel);
        Self {
            began: if asked_for != 0 { asked_for } else { now() },
            asked_for: asked_for != 0,
            shown: AtomicBool::new(false),
            asked: AtomicU64::new(0),
        }
    }

    /// The desktop hands the window something the user did.
    pub fn asked(&self) {
        // The first of several counts: the picture answers all of them.
        let _ = self.asked.compare_exchange(0, now(), Ordering::AcqRel, Ordering::Relaxed);
    }

    /// The program of window `id` has shown a picture.
    fn shown(&self, id: u32, at: u64) {
        let asked = self.asked.swap(0, Ordering::AcqRel);
        if asked != 0 {
            REACTIONS.add(at.wrapping_sub(asked));
        }
        if !self.shown.swap(true, Ordering::AcqRel) {
            serial::write_line(&format!(
                "desktop| timing: window {id} showed its first picture {} ms after {}",
                microseconds(at.wrapping_sub(self.began)) / 1000,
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
        HAND_OVERS.add(at.wrapping_sub(began));
        PIXELS.fetch_add(pixels, Ordering::Relaxed);
        self.shown(id, at);
    }
}

/// Tells the tests what was measured since the start.
pub fn report() {
    serial::write_line(&format!(
        "desktop| timing: {}; {}, {} KiB in all; {}",
        REACTIONS.describe("reactions to input"),
        HAND_OVERS.describe("pictures handed over"),
        PIXELS.load(Ordering::Relaxed) * 4 / 1024,
        FRAMES.describe("frames")
    ));
}
