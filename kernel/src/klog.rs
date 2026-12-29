//! The kernel log.
//!
//! Every boot, runtime and shutdown step is reported through this module in
//! the systemd-like format
//!
//! ```text
//! [  OK  ] Initialized serial port (COM1)
//! [FAILED] <step> — <reason>
//! [ WARN ] <step> — <reason>
//! [ INFO ] <detail>
//! ```
//!
//! A line is emitted when the caller invokes one of the `log_*!` macros, which
//! callers do only after the step has actually finished. Each line goes to
//! three sinks:
//!
//! 1. the kernel ring buffer (shown later by the `dmesg` shell command),
//! 2. the serial port COM1, so the host can capture it,
//! 3. the full-screen boot console, while it owns the screen.
//!
//! From the ring it also gets into a file on the disk, now and then
//! ([`crate::logfile`]).
//!
//! # Who shows a line
//!
//! The serial port takes a hundredth of a second for a long line, and moving
//! the whole console up by one takes its time as well. Nobody is made to wait
//! for that with interrupts masked, or because somebody else has a line, too.
//! So the first of the three is what counts: a line is in the log once it is in
//! the ring, which takes a moment and gives it its place among the others. The
//! other two are up to one at a time, who holds [`PRINTER`]. Whoever has put a
//! line into the ring takes it if it is free, and shows what has not been shown
//! yet, in the order of the ring, with interrupts as they are for the caller.
//! If it is taken, the line is left to the one who has it, who looks again after
//! letting go of it.
//!
//! A program can have more lines written than can be shown. So that nobody else
//! is kept busy with them, only a few lines are left to others: a task that
//! writes many waits for its turn after all, and whoever shows lines hands over
//! to it as soon as its own are done. The rules are in [`duffos_kcore::turns`].
//!
//! So a line may not have been shown yet when [`log`] returns. Before the
//! processor is stopped, or something is done that could stop it, everything has
//! to be ([`finish`], which `serial::flush` begins with). A panic does not wait
//! for anybody; it shows itself what is left ([`show_rest_in_emergency`]).

#[cfg(feature = "test-mirror")]
use alloc::collections::VecDeque;
#[cfg(feature = "test-mirror")]
use alloc::string::String;
use core::fmt::{self, Write};

use duffos_kcore::logring::{Line, LogRing, Place};
use duffos_kcore::turns::{Step, Turns};

use crate::arch::cpu;
use crate::drivers::serial::{self, Port};
use crate::gui::console::Console;
use crate::logfile;
use crate::proof;
use crate::sync::{Mutex, MutexGuard, SpinLock};
use crate::task::{self, TaskError};
use crate::time::{self, Deadline};
use crate::util::FixedString;

/// Size of the kernel log ring buffer in bytes.
pub const RING_BYTES: usize = 128 * 1024;

/// Longest log line, including the status tag.
pub const MAX_LINE: usize = 400;

/// Outcome reported by a log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// A step completed successfully.
    Ok,
    /// A step failed.
    Failed,
    /// A step completed with a problem worth noting.
    Warn,
    /// Additional detail.
    Info,
}

impl Level {
    /// The bracketed status tag printed in front of the message.
    pub const fn tag(self) -> &'static str {
        match self {
            Level::Ok => "[  OK  ]",
            Level::Failed => "[FAILED]",
            Level::Warn => "[ WARN ]",
            Level::Info => "[ INFO ]",
        }
    }

    /// Recognizes the status tag at the start of a stored log line.
    pub fn from_line(line: &str) -> Option<Level> {
        [Level::Ok, Level::Failed, Level::Warn, Level::Info]
            .into_iter()
            .find(|level| line.starts_with(level.tag()))
    }
}

/// The lines, and how far they have been shown.
struct Log {
    ring: LogRing<RING_BYTES>,
    /// Before the first line that is not on the serial port and the console
    /// yet. Moved on by the one who shows it, after that.
    shown: Place,
    /// How many lines there were with the last one that is a warning or says
    /// that something failed.
    warned: u64,
    /// How many have been shown, and whose turn it is to show more. The lines
    /// below count as well.
    turns: Turns,
    /// Test builds only: lines for the serial port alone that have not been
    /// shown yet, each with the number of the log line that comes after it.
    #[cfg(feature = "test-mirror")]
    asides: VecDeque<(u64, String)>,
}

static LOG: SpinLock<Log> = SpinLock::new(
    "klog-ring",
    Log {
        ring: LogRing::new(),
        shown: Place::START,
        warned: 0,
        turns: Turns::new(),
        #[cfg(feature = "test-mirror")]
        asides: VecDeque::new(),
    },
);

/// What comes next on the serial port.
enum Next {
    /// A line of the log, which has been copied out.
    Line {
        length: usize,
        /// Lines before it that are gone and were never shown.
        missed: u64,
        /// The place after it.
        next: Place,
    },
    /// A line of the tests.
    #[cfg(feature = "test-mirror")]
    Aside(String),
}

impl Log {
    /// What has to be shown next by somebody who wants the lines up to the one
    /// with the number `mine` to be shown. `None` if nothing is left, or if the
    /// rest is for somebody else to show. A line of the log is copied into
    /// `buffer`; one of the tests is taken out.
    fn next(&mut self, mine: u64, buffer: &mut [u8; MAX_LINE]) -> Option<Next> {
        if !self.turns.goes_on(mine) {
            return None;
        }
        #[cfg(feature = "test-mirror")]
        if self.asides.front().is_some_and(|&(before, _)| before <= self.shown.line()) {
            self.turns.showed(1);
            return self.asides.pop_front().map(|(_, text)| Next::Aside(text));
        }
        let line = self.ring.read(self.shown, buffer)?;
        Some(Next::Line {
            length: line.length,
            missed: line.missed,
            next: line.next,
        })
    }
}

/// Where lines are shown, and the right to do it.
struct Printer {
    port: Port,
    console: Console,
}

static PRINTER: Mutex<Printer> = Mutex::new(
    "log-printer",
    Printer {
        port: Port::new(),
        console: Console::new(),
    },
);

impl Printer {
    /// Shows the lines up to the one with the number `mine`, and goes on with
    /// those after it until nothing is left or somebody waits to do that.
    fn show(&mut self, mine: u64) {
        let mut buffer = [0u8; MAX_LINE];
        loop {
            let next = LOG.lock().next(mine, &mut buffer);
            match next {
                Some(Next::Line { length, missed, next }) => {
                    if missed != 0 {
                        self.port.write_line(missed_note(missed).as_str());
                    }
                    let text = as_text(&buffer[..length]);
                    self.port.write_line(text);
                    self.console.write_line(text);
                    let mut log = LOG.lock();
                    log.shown = next;
                    log.turns.showed(missed + 1);
                }
                #[cfg(feature = "test-mirror")]
                Some(Next::Aside(text)) => self.port.write_line(&text),
                None => return,
            }
        }
    }
}

/// What the serial port gets in place of `missed` lines that newer ones have
/// pushed out of the ring before it was their turn.
pub fn missed_note(missed: u64) -> FixedString<80> {
    let mut note = FixedString::new();
    let _ = write!(note, "({missed} lines of the log were gone before they could be shown here)");
    note
}

/// Has everything shown that has not been shown yet: by the caller, or by
/// somebody else who is doing it or waits for its turn. `mine` is the number of
/// the last line that is the caller's own. If too many lines are left already,
/// the caller waits for its turn to show them up to that one.
fn show(mine: u64) {
    let can_wait = cpu::interrupts_enabled() && task::can_wait();
    loop {
        let step = LOG.lock().turns.step(mine, can_wait);
        let mut printer = match step {
            Step::Nothing => return,
            Step::TakeIfFree => {
                let Some(printer) = PRINTER.try_lock() else {
                    return;
                };
                LOG.lock().turns.begin();
                printer
            }
            Step::Wait => wait_for_printer(),
        };
        printer.show(mine);
        // Once more after the release. A line may have come between the last
        // look and that, and whoever wrote it has found the right taken and gone
        // on.
    }
}

/// Waits for the right to show lines. Whoever has it lets go of it as soon as
/// its own lines are shown, and may leave others to the caller, who has to have
/// them shown, or call [`show`] afterwards.
fn wait_for_printer() -> MutexGuard<'static, Printer> {
    LOG.lock().turns.wait();
    let printer = PRINTER.lock();
    LOG.lock().turns.waited();
    printer
}

/// Shows every line that is in the log by now. If somebody else is showing
/// some, waits for its turn, which takes interrupts: with them masked nobody
/// else can go on, and only what is free to be shown is.
pub fn finish() {
    let mine = LOG.lock().turns.written();
    let printer = if cpu::interrupts_enabled() {
        Some(wait_for_printer())
    } else {
        PRINTER.try_lock()
    };
    if let Some(mut printer) = printer {
        printer.show(mine);
    }
    show(mine);
}

/// Masks interrupts for good, for the end of a shutdown, at a moment when nobody
/// is in the middle of a line. Whoever was would never come to its end, and
/// nothing could be shown any more.
pub fn mask_interrupts_between_lines() {
    let printer = wait_for_printer();
    cpu::disable_interrupts();
    // Nothing may be left to those who wait: they never get their turn.
    LOG.lock().turns.nobody_waits();
    drop(printer);
    show(0);
}

/// Lets `f` work with the console, while no line is being shown.
pub fn with_console<R>(f: impl FnOnce(&mut Console) -> R) -> R {
    let result = f(&mut wait_for_printer().console);
    // Lines that came meanwhile were left to this task.
    show(0);
    result
}

/// Sends everything that has not been shown yet to the serial port, for the
/// panic path: takes no right to do so, waits for nobody and allocates nothing.
/// A line that somebody was in the middle of is sent once more, as a whole.
pub fn show_rest_in_emergency() {
    // If the ring is in use, the panic is about the log itself, or came in the
    // middle of a line being put into it. Nothing can be trusted there.
    let Some(log) = LOG.try_lock() else {
        return;
    };
    if log.turns.left() == 0 {
        return;
    }
    serial::emergency_write("\n");
    let mut buffer = [0u8; MAX_LINE];
    let mut at = log.shown;
    #[cfg(feature = "test-mirror")]
    let mut asides = log.asides.iter().peekable();
    loop {
        #[cfg(feature = "test-mirror")]
        while let Some((_, text)) = asides.next_if(|(before, _)| *before <= at.line()) {
            serial::emergency_write(text);
            serial::emergency_write("\n");
        }
        let Some(line) = log.ring.read(at, &mut buffer) else {
            return;
        };
        if line.missed != 0 {
            serial::emergency_write(missed_note(line.missed).as_str());
            serial::emergency_write("\n");
        }
        serial::emergency_write(as_text(&buffer[..line.length]));
        serial::emergency_write("\n");
        at = line.next;
    }
}

/// Calls `f` for the last lines of the log, oldest first, as many of them as have no
/// more than `bytes` bytes together, for the panic path. `false`, and no line, if
/// the ring is in use, for the reason [`show_rest_in_emergency`] gives.
pub fn last_lines_in_emergency(bytes: usize, mut f: impl FnMut(&str)) -> bool {
    let Some(log) = LOG.try_lock() else {
        return false;
    };
    let mut buffer = [0u8; MAX_LINE];
    let mut at = log.ring.last_bytes(bytes);
    while let Some(line) = log.ring.read(at, &mut buffer) {
        f(as_text(&buffer[..line.length]));
        at = line.next;
    }
    true
}

/// Emits one log line to all sinks. Use the `log_*!` macros instead of calling
/// this directly.
pub fn log(level: Level, message: fmt::Arguments<'_>) {
    let mut line = FixedString::<MAX_LINE>::new();
    line.push_str(level.tag());
    line.push(' ');
    // Formatting into a FixedString cannot fail; overflow is truncated.
    let _ = line.write_fmt(message);
    line.replace_control_characters();

    let is_warning = matches!(level, Level::Warn | Level::Failed);
    let mine = {
        let mut log = LOG.lock();
        log.ring.push_line(line.as_str().as_bytes());
        if is_warning {
            log.warned = log.ring.end().line();
        }
        log.turns.wrote()
    };
    if is_warning {
        logfile::expect_warning();
    }
    show(mine);
    logfile::tell_of_warning();
    proof::makes_a_step();
}

/// How many lines there were with the last one that is a warning or says that
/// something failed. Nothing of that kind comes after the place with that many
/// lines before it.
pub fn last_warning() -> u64 {
    LOG.lock().warned
}

/// The place after the last line there is now.
pub fn end() -> Place {
    LOG.lock().ring.end()
}

/// Copies the first line after `at` that is still there into `buffer`, for
/// somebody who goes through the log line by line. `None` if there is none.
pub fn read(at: Place, buffer: &mut [u8; MAX_LINE]) -> Option<(&str, Line)> {
    let line = LOG.lock().ring.read(at, buffer)?;
    Some((as_text(&buffer[..line.length]), line))
}

/// The text of a line that was copied out of the ring. Lines are stored from
/// `&str`, so they are valid UTF-8 unless a character of several bytes was cut
/// off at the end of the buffer.
fn as_text(bytes: &[u8]) -> &str {
    match core::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => core::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default(),
    }
}

/// Calls `f` for the lines from `at` up to `end`, oldest first. Each of them is
/// copied out by itself, so `f` may take its time, and may log.
fn for_lines(mut at: Place, end: Place, mut f: impl FnMut(&str)) {
    let mut buffer = [0u8; MAX_LINE];
    while at.line() < end.line() {
        let line = LOG.lock().ring.read(at, &mut buffer);
        // If all lines up to the end are gone by now, this is one after it.
        let Some(line) = line.filter(|line| line.next.line() <= end.line()) else {
            return;
        };
        f(as_text(&buffer[..line.length]));
        at = line.next;
    }
}

/// Calls `f` for every line that is in the ring buffer now, oldest first.
pub fn for_each_line(f: impl FnMut(&str)) {
    let (start, end) = {
        let log = LOG.lock();
        (log.ring.start(), log.ring.end())
    };
    for_lines(start, end, f);
}

/// Calls `f` for the last `count` lines that have been shown, oldest first.
/// For the console, which gets the ones after them as they are shown.
pub fn for_last_shown(count: usize, f: impl FnMut(&str)) {
    let (start, end) = {
        let log = LOG.lock();
        (log.ring.back(log.shown, count), log.shown)
    };
    for_lines(start, end, f);
}

/// Number of lines currently held in the ring buffer.
pub fn line_count() -> usize {
    LOG.lock().ring.line_count()
}

/// Number of lines that have been evicted from the ring buffer.
pub fn dropped_lines() -> u64 {
    LOG.lock().ring.dropped_lines()
}

/// Test builds only: sends a line to the serial port, and nowhere else, after
/// what is in the log by now and before what comes later.
#[cfg(feature = "test-mirror")]
pub fn show_aside(text: String) {
    let mine = {
        let mut log = LOG.lock();
        let before = log.ring.end().line();
        log.asides.push_back((before, text));
        log.turns.wrote()
    };
    show(mine);
}

/// Test builds only: a panic while a line is half on the serial port and another
/// one waits behind it. What comes of the two is up to
/// [`show_rest_in_emergency`].
#[cfg(feature = "crash-test")]
pub fn panic_in_a_line() -> ! {
    let _printer = PRINTER.lock();
    log_info!("This line was on its way to the serial port when the kernel panicked");
    log_info!("This one was waiting behind it");
    serial::emergency_write("[ INFO ] This line was on its w");
    panic!("crash requested in the middle of a line of the log");
}

/// Time the task gets that writes a line for [`self_test`].
const SELF_TEST_TIMEOUT_MS: u64 = 2_000;

/// Why [`self_test`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestError {
    /// A task waited until the one that showed lines was done with it.
    Waited,
    /// The line was not in the log when the task had written it.
    NotLogged,
    /// The task that shows lines went on with that of another one, although
    /// somebody waited to do so.
    NotLeft,
    /// The line was not shown when it was to be.
    NotShown,
    /// There is no task that could write a line.
    Spawn(TaskError),
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::Waited => f.write_str("a task that writes a line waits for the one that shows lines"),
            SelfTestError::NotLogged => f.write_str("a line that was written is not in the log"),
            SelfTestError::NotLeft => f.write_str("a task goes on showing the lines of others while somebody waits to do it"),
            SelfTestError::NotShown => f.write_str("a line that was left to somebody else is not shown"),
            SelfTestError::Spawn(error) => write!(f, "cannot create a task: {error}"),
        }
    }
}

/// Proves that a task which logs while another one shows lines goes on without
/// waiting, that its line is not lost, and that it is left to somebody who waits
/// for its turn to show lines.
pub fn self_test() -> Result<(), SelfTestError> {
    let mut printer = PRINTER.lock();
    let before = LOG.lock().turns.written();
    let writer = task::spawn("self-test 5", || {
        log_info!("This line was written by a task while another one had the serial port and the screen");
        // It has gone on, and waits here.
        finish();
    })
    .map_err(SelfTestError::Spawn)?;
    let deadline = Deadline::after_ms(SELF_TEST_TIMEOUT_MS);
    while !LOG.lock().turns.is_awaited() && !deadline.expired() {
        task::sleep_ms(time::MS_PER_TICK);
    }
    let seen = LOG.lock().turns;
    // The line is not one of this task's, and there is somebody who waits.
    printer.show(before);
    let left_alone = LOG.lock().turns.shown() == before;
    // Now it is taken for its own.
    printer.show(seen.written());
    let shown = LOG.lock().turns.shown() >= seen.written();
    drop(printer);
    show(0);
    if !seen.is_awaited() || !task::join(writer, SELF_TEST_TIMEOUT_MS) {
        return Err(SelfTestError::Waited);
    }
    if seen.written() == before {
        return Err(SelfTestError::NotLogged);
    }
    if !left_alone {
        return Err(SelfTestError::NotLeft);
    }
    if !shown {
        return Err(SelfTestError::NotShown);
    }
    Ok(())
}

/// Logs a successfully completed step.
macro_rules! log_ok {
    ($($arg:tt)*) => {
        $crate::klog::log($crate::klog::Level::Ok, format_args!($($arg)*))
    };
}

/// Logs a failed step as `<step> — <reason>`.
macro_rules! log_fail {
    ($($arg:tt)*) => {
        $crate::klog::log($crate::klog::Level::Failed, format_args!($($arg)*))
    };
}

/// Logs a completed step that needs attention as `<step> — <reason>`.
macro_rules! log_warn {
    ($($arg:tt)*) => {
        $crate::klog::log($crate::klog::Level::Warn, format_args!($($arg)*))
    };
}

/// Logs additional detail.
macro_rules! log_info {
    ($($arg:tt)*) => {
        $crate::klog::log($crate::klog::Level::Info, format_args!($($arg)*))
    };
}

/// Test builds only: writes a line to the serial port that tells the test
/// scenarios what a program shows, as `<who>| <text>`. In a normal build
/// nothing is written.
#[cfg(feature = "test-mirror")]
macro_rules! test_line {
    ($who:literal, $($arg:tt)*) => {
        $crate::klog::show_aside(alloc::format!(concat!($who, "| {}"), format_args!($($arg)*)))
    };
}
#[cfg(not(feature = "test-mirror"))]
macro_rules! test_line {
    ($who:literal, $($arg:tt)*) => {{
        let _ = format_args!($($arg)*);
    }};
}

pub(crate) use {log_fail, log_info, log_ok, log_warn, test_line};
