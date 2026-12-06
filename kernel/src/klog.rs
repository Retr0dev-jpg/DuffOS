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

use core::fmt::{self, Write};

use duffos_kcore::logring::LogRing;

use crate::drivers::serial;
use crate::gui::console;
use crate::sync::SpinLock;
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

static RING: SpinLock<LogRing<RING_BYTES>> = SpinLock::new("klog-ring", LogRing::new());

/// Emits one log line to all sinks. Use the `log_*!` macros instead of calling
/// this directly.
pub fn log(level: Level, message: fmt::Arguments<'_>) {
    let mut line = FixedString::<MAX_LINE>::new();
    line.push_str(level.tag());
    line.push(' ');
    // Formatting into a FixedString cannot fail; overflow is truncated.
    let _ = line.write_fmt(message);
    line.replace_control_characters();

    RING.lock().push_line(line.as_str().as_bytes());
    serial::write_line(line.as_str());
    console::write_line(line.as_str());
}

/// Calls `f` for every line in the ring buffer, oldest first, skipping the
/// first `skip` lines. The ring is locked for the duration, so `f` must not
/// log.
pub fn for_each_line(skip: usize, mut f: impl FnMut(&str)) {
    let mut scratch = [0u8; MAX_LINE];
    RING.lock().for_each_line(skip, &mut scratch, |bytes| {
        // Lines are stored from `&str`, so they are valid UTF-8 unless a
        // multi-byte character was cut by the copy into `scratch`.
        match core::str::from_utf8(bytes) {
            Ok(text) => f(text),
            Err(error) => {
                if let Ok(text) = core::str::from_utf8(&bytes[..error.valid_up_to()]) {
                    f(text);
                }
            }
        }
    });
}

/// Number of lines currently held in the ring buffer.
pub fn line_count() -> usize {
    RING.lock().line_count()
}

/// Number of lines that have been evicted from the ring buffer.
pub fn dropped_lines() -> u64 {
    RING.lock().dropped_lines()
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
        $crate::drivers::serial::write_line(&alloc::format!(concat!($who, "| {}"), format_args!($($arg)*)))
    };
}
#[cfg(not(feature = "test-mirror"))]
macro_rules! test_line {
    ($who:literal, $($arg:tt)*) => {{
        let _ = format_args!($($arg)*);
    }};
}

pub(crate) use {log_fail, log_info, log_ok, log_warn, test_line};
