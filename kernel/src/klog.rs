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
//! So a line may not have been shown yet when [`log`] returns. Before the
//! processor is stopped, or something is done that could stop it, everything has
//! to be ([`finish`], which `serial::flush` begins with). A panic does not wait
//! for anybody; it shows itself what is left ([`show_rest_in_emergency`]).

#[cfg(feature = "test-mirror")]
use alloc::collections::VecDeque;
#[cfg(feature = "test-mirror")]
use alloc::string::String;
use core::fmt::{self, Write};

use duffos_kcore::logring::{LogRing, Place};

use crate::arch::cpu;
use crate::drivers::serial::{self, Port};
use crate::gui::console::Console;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskError};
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
    /// Test builds only: lines for the serial port alone that wait for their
    /// turn, each with the number of the log line that comes after it.
    #[cfg(feature = "test-mirror")]
    asides: VecDeque<(u64, String)>,
}

static LOG: SpinLock<Log> = SpinLock::new(
    "klog-ring",
    Log {
        ring: LogRing::new(),
        shown: Place::START,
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
    /// Whether everything has been shown.
    fn is_shown(&self) -> bool {
        #[cfg(feature = "test-mirror")]
        if !self.asides.is_empty() {
            return false;
        }
        self.shown == self.ring.end()
    }

    /// What has to be shown next, if anything. A line of the log is copied into
    /// `buffer`; one of the tests is taken out.
    fn next(&mut self, buffer: &mut [u8; MAX_LINE]) -> Option<Next> {
        #[cfg(feature = "test-mirror")]
        if self.asides.front().is_some_and(|&(before, _)| before <= self.shown.line()) {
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
    /// Shows everything that has not been shown yet.
    fn show_all(&mut self) {
        let mut buffer = [0u8; MAX_LINE];
        loop {
            let next = LOG.lock().next(&mut buffer);
            match next {
                Some(Next::Line { length, missed, next }) => {
                    if missed != 0 {
                        self.port.write_line(missed_note(missed).as_str());
                    }
                    let text = as_text(&buffer[..length]);
                    self.port.write_line(text);
                    self.console.write_line(text);
                    LOG.lock().shown = next;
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
fn missed_note(missed: u64) -> FixedString<80> {
    let mut note = FixedString::new();
    let _ = write!(note, "({missed} lines of the log were gone before they could be shown here)");
    note
}

/// Shows what has not been shown yet, unless somebody else is doing it. Then
/// that one does it: comes back at once.
fn show() {
    loop {
        let Some(mut printer) = PRINTER.try_lock() else {
            return;
        };
        printer.show_all();
        drop(printer);
        // A line may have come between the last look and the release. Whoever
        // wrote it has found the right taken and gone on.
        if LOG.lock().is_shown() {
            return;
        }
    }
}

/// Shows every line that is in the log by now. If somebody else is in the
/// middle of one, waits for that one to come to its end, which takes interrupts:
/// with them masked nobody else can go on, and only what is free to be shown is.
pub fn finish() {
    if cpu::interrupts_enabled() {
        PRINTER.lock().show_all();
    }
    show();
}

/// Masks interrupts for good, for the end of a shutdown, at a moment when nobody
/// is in the middle of a line. Whoever was would never come to its end, and
/// nothing could be shown any more.
pub fn mask_interrupts_between_lines() {
    let printer = PRINTER.lock();
    cpu::disable_interrupts();
    drop(printer);
    show();
}

/// Lets `f` work with the console, while no line is being shown.
pub fn with_console<R>(f: impl FnOnce(&mut Console) -> R) -> R {
    let result = f(&mut PRINTER.lock().console);
    // Lines that came meanwhile were left to this task.
    show();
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
    if log.is_shown() {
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

/// Emits one log line to all sinks. Use the `log_*!` macros instead of calling
/// this directly.
pub fn log(level: Level, message: fmt::Arguments<'_>) {
    let mut line = FixedString::<MAX_LINE>::new();
    line.push_str(level.tag());
    line.push(' ');
    // Formatting into a FixedString cannot fail; overflow is truncated.
    let _ = line.write_fmt(message);
    line.replace_control_characters();

    LOG.lock().ring.push_line(line.as_str().as_bytes());
    show();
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
        let Some(line) = line else {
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
    /// Lines that may wait before whoever adds one waits as well. They take
    /// memory of the heap, which a program that writes many of them must not
    /// use up while the serial port is slow.
    const MAX_WAITING: usize = 64;
    while LOG.lock().asides.len() >= MAX_WAITING && cpu::interrupts_enabled() && task::can_wait() {
        show();
        task::yield_now();
    }
    {
        let mut log = LOG.lock();
        let before = log.ring.end().line();
        log.asides.push_back((before, text));
    }
    show();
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
    /// The line was shown although somebody else had the right to do it, or was
    /// not shown afterwards.
    NotShown,
    /// There is no task that could write a line.
    Spawn(TaskError),
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::Waited => f.write_str("a task that writes a line waits for the one that shows lines"),
            SelfTestError::NotLogged => f.write_str("a line that was written is not in the log"),
            SelfTestError::NotShown => f.write_str("a line that was left to somebody else is not shown when it should be"),
            SelfTestError::Spawn(error) => write!(f, "cannot create a task: {error}"),
        }
    }
}

/// Proves that a task which logs while another one shows lines goes on without
/// waiting, and that its line is not lost. Must be called when no other task
/// logs.
pub fn self_test() -> Result<(), SelfTestError> {
    let printer = PRINTER.lock();
    let before = LOG.lock().ring.end();
    let writer = task::spawn("self-test 5", || {
        log_info!("This line was written by a task while another one had the serial port and the screen");
    })
    .map_err(SelfTestError::Spawn)?;
    let over = task::join(writer, SELF_TEST_TIMEOUT_MS);
    let (after, shown) = {
        let log = LOG.lock();
        (log.ring.end(), log.shown)
    };
    drop(printer);
    show();
    if !over {
        return Err(SelfTestError::Waited);
    }
    if after.line() != before.line() + 1 {
        return Err(SelfTestError::NotLogged);
    }
    if shown != before || LOG.lock().shown != after {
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
