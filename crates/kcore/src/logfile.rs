//! The file the log is kept in on the disk: when something is written to it,
//! and how much of it there is room for.
//!
//! The file is for the case that something goes wrong, so a warning goes to
//! the disk soon. Everything else can wait: each time takes a few requests to
//! the disk, and marks the volume as one that is being changed for as long as
//! they take.
//!
//! [`Schedule`] only counts. The clock, in milliseconds from any beginning,
//! belongs to the caller. [`Word`] is between those who log a warning and the one
//! who writes the file.

use core::sync::atomic::{AtomicU8, Ordering};

/// Without a warning the log is written this often.
pub const EVERY_MS: u64 = 5 * 60 * 1000;
/// A warning is written after this long: what belongs to it is mostly logged
/// right after it.
pub const WARNING_MS: u64 = 500;
/// And not sooner than this after the warning before it. A program can log one
/// warning after another.
pub const APART_MS: u64 = 30_000;
/// A disk that has failed a request gets nothing from here for this long.
pub const AFTER_FAILURE_MS: u64 = 60_000;

/// Says when the log is to be written.
#[derive(Debug, Default)]
pub struct Schedule {
    /// When it was written last.
    written: Option<u64>,
    /// Since when there has been a warning that is not on the disk.
    warned: Option<u64>,
    /// Before this no warning is a reason to write.
    warnings_from: u64,
    /// Before this nothing is.
    anything_from: u64,
}

impl Schedule {
    /// For a file that nothing is in yet. It is due at once.
    pub const fn new() -> Self {
        Self {
            written: None,
            warned: None,
            warnings_from: 0,
            anything_from: 0,
        }
    }

    /// There is a warning in the log that is not on the disk. May be said
    /// again and again until it is.
    pub fn warned(&mut self, now: u64) {
        self.warned.get_or_insert(now);
    }

    /// The disk has failed a request, whoever it was for. The line about that
    /// is a warning as well, and must not be what brings the disk the next
    /// request.
    pub fn disk_failed(&mut self, now: u64) {
        self.anything_from = now.saturating_add(AFTER_FAILURE_MS);
    }

    /// Everything that is in the log by now was written, or there was a reason
    /// not to.
    pub fn done(&mut self, now: u64) {
        if self.warned.take().is_some() {
            self.warnings_from = now.saturating_add(APART_MS);
        }
        self.written = Some(now);
    }

    /// In how many milliseconds the log is to be written; 0 means now.
    pub fn due_in(&self, now: u64) -> u64 {
        let regular = self.written.map_or(0, |written| written.saturating_add(EVERY_MS));
        let warning = self.warned.map(|since| since.saturating_add(WARNING_MS).max(self.warnings_from));
        warning.map_or(regular, |warning| warning.min(regular)).max(self.anything_from).saturating_sub(now)
    }
}

/// What the one who writes the file knows of warnings.
///
/// Whoever logs a warning leaves word of it, and somebody tells the writer. That
/// is done once, and not again until the file is written: a program can log one
/// warning after another, and all that come until then are written along with the
/// first. So the writer must never be taken to know of one when there is none left
/// to write, or it would not hear of the next.
#[derive(Debug, Default)]
pub struct Word {
    state: AtomicU8,
}

impl Word {
    /// There is nothing to know.
    const NONE: u8 = 0;
    /// There is a warning, and nobody has told the writer.
    const LEFT: u8 = 1;
    /// The writer knows of one, and is going to write it.
    const TOLD: u8 = 2;

    /// There has been no warning yet.
    pub const fn new() -> Self {
        Self {
            state: AtomicU8::new(Self::NONE),
        }
    }

    /// There is a warning. To be said once it is in the log, not before.
    pub fn leave(&self) {
        let _ = self.state.compare_exchange(Self::NONE, Self::LEFT, Ordering::AcqRel, Ordering::Relaxed);
    }

    /// Whether the writer has to be told of a warning. Whoever hears "yes" has to
    /// do it: the next one who asks hears "no".
    pub fn take(&self) -> bool {
        self.state.load(Ordering::Relaxed) == Self::LEFT
            && self.state.compare_exchange(Self::LEFT, Self::TOLD, Ordering::AcqRel, Ordering::Relaxed).is_ok()
    }

    /// The writer looks whether there is a warning that is not in the file, which
    /// `is_there` finds out from the log. If not, it wants to be told of the next.
    pub fn look(&self, is_there: impl FnOnce() -> bool) -> bool {
        // First this, then the look: what comes after the look is told.
        self.forget();
        let is_there = is_there();
        if is_there {
            self.state.store(Self::TOLD, Ordering::Release);
        }
        is_there
    }

    /// The writer is about to take the lines out of the log. A warning that is
    /// not among them has to be told.
    pub fn forget(&self) {
        self.state.store(Self::NONE, Ordering::Release);
    }
}

/// The largest the file gets.
pub const MAX_BYTES: usize = 256 * 1024;
/// The last line of a file that has got that large.
const FULL: &str = "(This file has reached its largest size; the rest of the log is not in it.)";

/// Counts what is in the file, so that it does not grow without an end.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sheet {
    bytes: usize,
    full: bool,
}

impl Sheet {
    /// What a line adds to the file at most, besides its own bytes: its end,
    /// or the line that is the last with its end.
    pub const OVERHEAD: usize = FULL.len() + 1;

    /// For a file that nothing is in yet.
    pub const fn new() -> Self {
        Self { bytes: 0, full: false }
    }

    /// Adds a line to what is written to the file next, as long as there is
    /// room for it. The first one for which there is none leaves a line that
    /// says so, and nothing comes after that.
    pub fn add(&mut self, line: &str, mut put: impl FnMut(&[u8])) {
        if self.full {
            return;
        }
        let text = if self.bytes + line.len() + 1 + FULL.len() < MAX_BYTES {
            line
        } else {
            self.full = true;
            FULL
        };
        put(text.as_bytes());
        put(b"\n");
        self.bytes += text.len() + 1;
    }

    /// Whether nothing more goes into the file.
    pub fn is_full(&self) -> bool {
        self.full
    }

    /// How large the file is.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    use super::*;

    const START: u64 = 7_000;

    /// A schedule whose file was written at `START`.
    fn started() -> Schedule {
        let mut schedule = Schedule::new();
        assert_eq!(schedule.due_in(START), 0);
        schedule.done(START);
        schedule
    }

    #[test]
    fn what_is_only_information_waits_for_its_turn() {
        let mut schedule = started();
        assert_eq!(schedule.due_in(START), EVERY_MS);
        assert_eq!(schedule.due_in(START + EVERY_MS - 1), 1);
        assert_eq!(schedule.due_in(START + EVERY_MS + 5), 0);
        schedule.done(START + EVERY_MS + 5);
        assert_eq!(schedule.due_in(START + EVERY_MS + 5), EVERY_MS);
    }

    #[test]
    fn a_warning_is_written_soon() {
        let mut schedule = started();
        schedule.warned(START + 100);
        assert_eq!(schedule.due_in(START + 100), WARNING_MS);
        // Said again, it is the same one.
        schedule.warned(START + 400);
        assert_eq!(schedule.due_in(START + 400), WARNING_MS - 300);
        assert_eq!(schedule.due_in(START + 100 + WARNING_MS), 0);
        schedule.done(START + 700);
        assert_eq!(schedule.due_in(START + 700), EVERY_MS);
        // One that comes when the log is written anyway does not hold it up.
        schedule.warned(START + 700 + EVERY_MS - 10);
        assert_eq!(schedule.due_in(START + 700 + EVERY_MS - 10), 10);
    }

    #[test]
    fn warnings_without_an_end_do_not_keep_the_disk_busy() {
        let mut schedule = started();
        let mut writes = Vec::new();
        for now in (START..START + 600_000).step_by(100) {
            schedule.warned(now);
            if schedule.due_in(now) == 0 {
                writes.push(now);
                schedule.done(now);
            }
        }
        assert_eq!(writes[0], START + WARNING_MS);
        assert!(writes.windows(2).all(|pair| pair[1] - pair[0] == APART_MS), "{writes:?}");
        assert_eq!(writes.len(), 20);
    }

    #[test]
    fn a_warning_after_a_quiet_time_is_written_soon_again() {
        let mut schedule = started();
        schedule.warned(START);
        schedule.done(START + WARNING_MS);
        let later = START + WARNING_MS + APART_MS;
        schedule.warned(later);
        assert_eq!(schedule.due_in(later), WARNING_MS);
    }

    #[test]
    fn the_writer_is_told_once_of_many_warnings() {
        let word = Word::new();
        assert!(!word.take());
        word.leave();
        assert!(word.take());
        for _ in 0..3 {
            word.leave();
            assert!(!word.take());
            // It looks, and it is not time to write yet.
            assert!(word.look(|| true));
        }
        word.forget();
        // One that comes while the file is written, which is not in it.
        word.leave();
        assert!(word.take());
    }

    #[test]
    fn a_warning_that_is_written_before_the_word_of_it_does_not_hide_the_next() {
        // The writer has taken the lines, that of the warning too, by the time
        // the one who logged it comes to say so.
        let word = Word::new();
        word.forget();
        word.leave();
        assert!(word.take());
        // So it comes for nothing, and has to be told of the next one again.
        assert!(!word.look(|| false));
        word.leave();
        assert!(word.take());
        // The same if nobody could tell it, and it has looked by itself.
        assert!(!word.look(|| false));
        word.leave();
        assert!(!word.look(|| false));
        assert!(!word.take());
        word.leave();
        assert!(word.take());
    }

    #[test]
    fn no_warning_is_lost_between_those_who_log_and_the_one_who_writes() {
        const WARNINGS: u64 = 20_000;
        // The log, as the number of the last warning, and the bell that wakes
        // the writer: a wake-up that comes too early is kept.
        let (log, word) = (Mutex::new(0u64), Word::new());
        let (bell, rung) = (Mutex::new(false), Condvar::new());
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    for _ in 0..WARNINGS / 2 {
                        *log.lock().unwrap() += 1;
                        word.leave();
                        if word.take() {
                            *bell.lock().unwrap() = true;
                            rung.notify_one();
                        }
                    }
                });
            }
            let mut written = 0;
            loop {
                if word.look(|| *log.lock().unwrap() > written) {
                    word.forget();
                    written = *log.lock().unwrap();
                    continue;
                }
                if written == WARNINGS {
                    return;
                }
                let (mut wakes, waited) =
                    rung.wait_timeout_while(bell.lock().unwrap(), Duration::from_secs(20), |rung| !*rung).unwrap();
                assert!(!waited.timed_out(), "nobody has told of a warning after number {written}");
                *wakes = false;
            }
        });
    }

    #[test]
    fn a_disk_that_has_failed_is_left_alone() {
        let mut schedule = started();
        schedule.disk_failed(START + 1_000);
        schedule.warned(START + 1_000);
        assert_eq!(schedule.due_in(START + 1_000), AFTER_FAILURE_MS);
        // It fails again: another while.
        schedule.disk_failed(START + 50_000);
        assert_eq!(schedule.due_in(START + 50_000), AFTER_FAILURE_MS);
        assert_eq!(schedule.due_in(START + 50_000 + AFTER_FAILURE_MS), 0);
        // Nor does it get what is due anyway.
        let mut schedule = started();
        schedule.disk_failed(START + EVERY_MS - 1);
        assert_eq!(schedule.due_in(START + EVERY_MS), AFTER_FAILURE_MS - 1);
        // At the very end of time nothing overflows.
        schedule.disk_failed(u64::MAX);
        schedule.done(u64::MAX);
        assert_eq!(schedule.due_in(u64::MAX), 0);
    }

    #[test]
    fn a_file_that_is_full_says_so_and_grows_no_more() {
        for length in [0, 1, 79, 399] {
            let mut sheet = Sheet::new();
            let mut file = Vec::new();
            let line = "x".repeat(length);
            for _ in 0..MAX_BYTES {
                let before = file.len();
                sheet.add(&line, |bytes| file.extend_from_slice(bytes));
                assert!(file.len() - before <= length + Sheet::OVERHEAD);
                assert_eq!(file.len(), sheet.bytes());
            }
            assert!(sheet.is_full());
            assert!(file.len() <= MAX_BYTES && file.len() + length + 1 + FULL.len() >= MAX_BYTES - 1, "{}", file.len());
            let text = String::from_utf8(file).unwrap();
            assert!(text.ends_with(&format!("{line}\n{FULL}\n")));
            assert_eq!(text.matches(FULL).count(), 1);
        }
    }
}
