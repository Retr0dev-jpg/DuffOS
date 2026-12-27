//! How much of what the programs do is written to the log.
//!
//! The log says which programs were started, which windows they open, what they were refused and how they
//! ended. A program can do most of that in a loop and needs no permission for it, and the log is a ring: in a
//! minute everything else would be gone from it, and with it what somebody needs who looks for the reason of
//! something. So such lines go through here. The first ones of a kind are written as they are, and after
//! them only how many there have been, now and then and at the end ([`duffos_kcore::tally`]).
//!
//! # Who is counted together
//!
//! A program could start itself again and again, and each time begin with the first line. So all the
//! programs that come from one start by the user, or by the system, have one [`Account`]: whoever is started
//! by a program that has permissions, whatever it is, is counted with that one. The programs of the system that do
//! what the user wants are not counted: what they start in a loop he has told them to.
//!
//! What happens once in the life of a program that the user has started is always written: that it was started, and how it
//! has ended.
//!
//! So is each reason for which one of those that are counted together was refused something, once and with its count at the
//! end. Otherwise somebody would have himself refused what does not matter until nobody sees any more what he is after.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_kcore::tally::{Measure, Telling};

use super::{Process, current_thread};
use crate::klog::log_info;
use crate::sync::Mutex;

/// What a line of the log is about.
#[derive(Clone, Copy)]
pub enum About {
    /// Windows that come and go.
    Windows,
    /// Programs that were started, or could not be, and that have ended.
    Programs,
    /// Files that a program was given or leaves behind, and settings that cannot be kept.
    Files,
    /// What was refused. Each program has only a few lines for each reason ([`REFUSALS`]).
    Refusals,
}

/// The kinds, by what the log calls them.
const KINDS: [&str; 4] = ["windows", "programs", "files", "refusals"];

/// So much of each kind is written for one account.
const LINES: Measure = Measure { whole: 32, first_count: 64 };
// All of them together are a small part of the lines that the log has room for. So are they with the two for each
// reason of a refusal that are written in any case: there are some thirty reasons.
const _: () = assert!(LINES.most_lines() as usize * KINDS.len() < 256);

/// So much is written of each reason why a program was refused something: it is seen once, and then with its count.
pub const REFUSALS: Measure = Measure { whole: 1, first_count: 64 };

/// How many lines there have been about a program, and about those that it has started.
pub(super) struct Account {
    /// The program that it began with.
    name: String,
    id: u32,
    /// Everything is written about it.
    is_free: bool,
    counts: [AtomicU32; KINDS.len()],
    /// The reasons for which one of them was refused something. They are texts of the system, so there are not many.
    reasons: Mutex<Vec<&'static str>>,
}

impl Account {
    /// That of a program that the calling task starts. `is_free` says that it does what the user wants.
    pub(super) fn of(name: &str, id: u32, is_free: bool) -> Arc<Self> {
        let starter = current_thread().map(|thread| thread.process.account.clone()).filter(|account| !account.is_free);
        starter.unwrap_or_else(|| {
            let reasons = Mutex::new("log-reasons", Vec::new());
            Arc::new(Self { name: String::from(name), id, is_free, counts: Default::default(), reasons })
        })
    }

    /// There is one more line about something: `write` writes it, if there have not been too many of them or if it is to be
    /// there `in_any_case`.
    fn one_more(&self, about: About, in_any_case: bool, write: impl FnOnce()) {
        if self.is_free {
            return write();
        }
        let count = self.counts[about as usize]
            .update(Ordering::Relaxed, Ordering::Relaxed, |count| count.saturating_add(1))
            .saturating_add(1);
        let telling = LINES.at(count);
        if in_any_case || telling == Telling::Whole {
            write();
        }
        if let Telling::Count(count) = telling {
            self.tell(about as usize, count, "by now");
        }
    }

    fn tell(&self, kind: usize, count: u32, so_far: &str) {
        log_info!(
            "{} (program {}) — {count} lines about {} {so_far}, of which the first {} are in the log",
            self.name,
            self.id,
            KINDS[kind],
            LINES.whole
        );
    }
}

impl Drop for Account {
    /// The last of its programs is over.
    fn drop(&mut self) {
        for kind in 0..KINDS.len() {
            let count = *self.counts[kind].get_mut();
            if !self.is_free && LINES.is_more(count) {
                self.tell(kind, count, "in all");
            }
        }
    }
}

impl Process {
    /// Writes a line about something that the program does, or that becomes of it: with `write`, as long as
    /// there have not been too many of them.
    pub fn tells(&self, about: About, write: impl FnOnce()) {
        // The start and the end of the one that the user has started himself.
        if matches!(about, About::Programs) && self.account.id == self.id {
            return write();
        }
        self.account.one_more(about, false, write);
    }

    /// Writes a line about something that the program was refused, as above, or `in_any_case`.
    pub fn tells_refusal(&self, in_any_case: bool, write: impl FnOnce()) {
        self.account.one_more(About::Refusals, in_any_case, write);
    }

    /// The program was refused something for this reason. Returns whether that is the first time for all that are counted
    /// together with it.
    pub fn is_first_refused(&self, why: &'static str) -> bool {
        let mut reasons = self.account.reasons.lock();
        let is_first = !reasons.contains(&why);
        if is_first {
            reasons.push(why);
        }
        is_first
    }
}

/// The same for something that the calling task does, of which nobody knows whether it is one of a program.
pub fn caller_tells(about: About, write: impl FnOnce()) {
    match current_thread() {
        Some(thread) => thread.process.account.one_more(about, false, write),
        None => write(),
    }
}
