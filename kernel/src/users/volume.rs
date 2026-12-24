//! The root volume, as whoever moves the files of users has it.

use alloc::vec::Vec;
use core::fmt;

use duffos_fs::{FsError, Metadata, WriteMode};
use duffos_guard::homes::Volume;

use crate::fs;

/// The root volume for whoever moves the files of users ([`duffos_guard::homes`]). Each
/// step is a call of its own: a home folder that is deleted keeps nobody else from the
/// volume for as long as that takes.
pub struct StepByStep;

/// Something was changed, which `what` names. In a test the power can go here.
#[cfg(feature = "crash-test")]
fn changed(result: Result<(), FsError>, what: fmt::Arguments<'_>) -> Result<(), FsError> {
    result.inspect(|()| test_hooks::changed(what))
}
#[cfg(not(feature = "crash-test"))]
fn changed(result: Result<(), FsError>, _what: fmt::Arguments<'_>) -> Result<(), FsError> {
    result
}

impl Volume for StepByStep {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        fs::list(path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        fs::metadata(path)
    }

    fn read(&mut self, path: &str, buffer: &mut [u8]) -> Result<usize, FsError> {
        fs::read_at(path, 0, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8]) -> Result<(), FsError> {
        changed(fs::write(path, data, WriteMode::Replace), format_args!("wrote {path}"))
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        changed(fs::create_dir(path), format_args!("made {path}"))
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        changed(fs::remove(path), format_args!("removed {path}"))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        changed(fs::rename(from, to), format_args!("moved {from} to {to}"))
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        changed(fs::replace(from, to), format_args!("put {from} in the place of {to}"))
    }

    fn sync(&mut self) -> Result<(), FsError> {
        fs::sync()
    }
}

/// Test builds only: the power fails in the middle of a change.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use core::fmt;
    use core::sync::atomic::{AtomicU64, Ordering};

    use crate::klog::log_warn;
    use crate::power;

    /// How many changes are still made. Zero: nothing is to happen.
    static CHANGES_LEFT: AtomicU64 = AtomicU64::new(0);

    /// The power is to fail after so many changes.
    pub fn cut_after(changes: u64) {
        CHANGES_LEFT.store(changes, Ordering::Relaxed);
    }

    /// One of them was made.
    pub(super) fn changed(what: fmt::Arguments<'_>) {
        if CHANGES_LEFT.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(1)) == Ok(1) {
            log_warn!("The power fails, for a test, right after this: {what}");
            power::test_hooks::cut();
        }
    }
}
