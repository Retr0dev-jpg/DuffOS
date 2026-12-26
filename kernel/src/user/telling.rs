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

use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_kcore::tally::{Measure, Telling};

use super::{Process, current_thread};
use crate::klog::log_info;

/// What a line of the log is about.
#[derive(Clone, Copy)]
pub enum About {
    /// Windows that come and go.
    Windows,
    /// Programs that were started, or could not be, and that have ended.
    Programs,
    /// Files that a program was given, and settings that cannot be kept.
    Files,
    /// What was refused. Each program has only one line for each reason ([`REFUSALS`]).
    Refusals,
}

/// The kinds, by what the log calls them.
const KINDS: [&str; 4] = ["windows", "programs", "files", "refusals"];

/// So much of each kind is written for one account.
const LINES: Measure = Measure { whole: 32, first_count: 64 };
// All of them together are a small part of the lines that the log has room for.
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
}

impl Account {
    /// That of a program that the calling task starts. `is_free` says that it does what the user wants.
    pub(super) fn of(name: &str, id: u32, is_free: bool) -> Arc<Self> {
        let starter = current_thread().map(|thread| thread.process.account.clone()).filter(|account| !account.is_free);
        starter.unwrap_or_else(|| Arc::new(Self { name: String::from(name), id, is_free, counts: Default::default() }))
    }

    /// There is one more line about something: `write` writes it, if there have not been too many of them.
    fn one_more(&self, about: About, write: impl FnOnce()) {
        if self.is_free {
            return write();
        }
        let count = self.counts[about as usize]
            .update(Ordering::Relaxed, Ordering::Relaxed, |count| count.saturating_add(1))
            .saturating_add(1);
        match LINES.at(count) {
            Telling::Whole => write(),
            Telling::Count(count) => self.tell(about as usize, count, "by now"),
            Telling::Nothing => {}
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
        self.account.one_more(about, write);
    }
}

/// The same for something that the calling task does, of which nobody knows whether it is one of a program.
pub fn caller_tells(about: About, write: impl FnOnce()) {
    match current_thread() {
        Some(thread) => thread.process.account.one_more(about, write),
        None => write(),
    }
}
