//! Whether this start is a good one, on a disk that DuffOS was installed on.
//!
//! The boot manager counts the starts that do not get to the desktop, and the first
//! start of a new version is the only one it gets. So the kernel tells it, in the boot
//! record, when a start was good. What that means is in [`duffos_boot::proof`]: the
//! desktop has been there for ten seconds, or the system is shut down in an orderly way
//! before that.
//!
//! The first start of a new version, a trial, also has to come to an end if it is no
//! good. Then the computer restarts by itself, and the boot manager goes back to the
//! version before:
//!
//! * after a panic, once the report has been shown for a while and saved
//!   ([`goes_back_to`] is what [`crate::panic`] asks);
//! * if the desktop does not come for three minutes, or there is no volume to run from.
//!   The timer interrupt of each processor looks after that ([`end_failed_trial`]), since
//!   what is wrong may be that no task gets on. It ends the trial with a panic: then the
//!   report has what the kernel was doing.
//!
//! What dies without a panic resets the computer, or somebody does who sees that nothing
//! happens. That comes to the same: before the first line of a kernel is run the record
//! says that its trial has begun.

use core::sync::atomic::{AtomicBool, Ordering};

use duffos_boot::options;
use duffos_boot::proof::{Proof, TRIAL_MS, Verdict};
use duffos_boot::volume;
use duffos_fs::{FileSystem, FsError};

use crate::boot::origin;
use crate::esp::{self, NoEsp, Place};
use crate::gui::desktop;
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::{InitCell, SpinLock};
use crate::util::FixedString;
use crate::{VERSION, boot, time};

/// How often it is looked whether the desktop has come, and later whether it has been
/// there for long enough.
const LOOK_MS: u64 = 500;
/// How long a program that uses the EFI partition is waited for before it is tried again.
const AGAIN_MS: u64 = 5_000;

/// How far the start has got. `None` before there is anything to watch, and after
/// everything has been said.
static PROOF: SpinLock<Option<Proof>> = SpinLock::new("proof", None);

/// The version the computer goes back to if this trial fails.
static VERSION_BEFORE: InitCell<FixedString<32>> = InitCell::new();
/// Whether this is a trial that is not over yet.
static IS_TRIAL: AtomicBool = AtomicBool::new(false);

/// Finds out whether this start is a trial, from what the kernel was started with.
/// Takes no heap: from here on a panic leads back to the version before.
pub fn prepare(load_options: &[u8]) {
    options::trial_in_load_options(load_options, |before| {
        if VERSION_BEFORE.set(before.into()).is_ok() {
            IS_TRIAL.store(true, Ordering::Release);
        }
    });
}

/// The version the computer goes back to if this start fails, as long as that is so.
pub fn goes_back_to() -> Option<&'static str> {
    IS_TRIAL.load(Ordering::Acquire).then(|| VERSION_BEFORE.get().map(FixedString::as_str)).flatten()
}

/// Milliseconds since some moment before the start. They go by without the timer of the
/// first processor.
fn now_ms() -> u64 {
    time::microseconds(time::stamp()) / 1000
}

/// Starts to watch how far the start gets, once it is known whether there is a volume to
/// run from. The time of a trial begins here. Without the boot manager nobody asks.
pub fn start() {
    if !origin::start().is_some_and(|start| start.options.manager) {
        return;
    }
    let is_trial = goes_back_to().is_some();
    let mut proof = Proof::new(is_trial);
    if origin::root().is_some() {
        proof.root_mounted(now_ms());
        if is_trial {
            log_info!(
                "This is the first start of DuffOS {VERSION}; it has {} minutes to get to the desktop",
                TRIAL_MS / 60_000
            );
        }
    } else if is_trial {
        proof.root_missing();
    } else {
        // It cannot be a good one any more, and nobody is to come of it.
        return;
    }
    *PROOF.lock() = Some(proof);
}

fn look(proof: &mut Proof) -> Verdict {
    let now = now_ms();
    // The panel for signing in is a part of the desktop as well.
    if desktop::is_showing() {
        proof.desktop_shown(now);
    }
    proof.verdict(now)
}

/// Ends the trial if it has failed. For the timer interrupt, which waits for nobody: if
/// somebody else is looking, there is the next one.
pub fn end_failed_trial() {
    if !IS_TRIAL.load(Ordering::Relaxed) {
        return;
    }
    let verdict = PROOF.try_lock().and_then(|mut proof| proof.as_mut().map(look));
    if verdict == Some(Verdict::Failed) {
        match origin::root() {
            Some(_) => panic!("DuffOS {VERSION} did not get to the desktop within {} minutes", TRIAL_MS / 60_000),
            None => panic!("DuffOS {VERSION} did not find the volume of the system"),
        }
    }
}

/// Looks how far the start has got, and has a good one written into the boot record.
/// Called by the kernel's own task; the result is in how many milliseconds it is to
/// come again, if at all.
pub fn tick() -> Option<u64> {
    // The lock is let go of before the disk is asked for anything.
    let verdict = look(PROOF.lock().as_mut()?);
    if verdict != Verdict::Good {
        return Some(LOOK_MS);
    }
    match esp::with_esp(note) {
        Ok(()) => {}
        Err(NoEsp::InUse) => return Some(AGAIN_MS),
        Err(error) => log_failure(&error),
    }
    *PROOF.lock() = None;
    None
}

/// The system is shut down in an orderly way, which makes a good start of one that has
/// shown the desktop. For when the programs have ended, and the disks still run.
pub fn stop() {
    let proof = PROOF.lock().take();
    if proof.is_some_and(|proof| proof.is_good_at_shutdown())
        && let Err(error) = esp::with_esp(note)
    {
        log_failure(&error);
    }
}

fn log_failure(error: &NoEsp) {
    log_warn!("Boot record — {error}; the next start does not know that this one was good");
}

/// Writes into the boot record that this start was a good one.
fn note(volume: &mut dyn FileSystem, place: Place) -> Result<(), FsError> {
    let mut record = match volume::read_record(volume) {
        Ok(record) => record,
        // The next start asks what is to be done, and makes a new one.
        Err(error) => {
            log_warn!("Boot record ({place}) — {error}; it is left as it is");
            return Ok(());
        }
    };
    let is_safe = boot::safe_mode();
    let is_usual = !is_safe && record.current().is_some_and(|current| current.eq_ignore_ascii_case(VERSION));
    if !record.started_well(VERSION, is_safe) {
        if is_usual {
            log_ok!("This start counts as good (nothing to write into the boot record on {place})");
        } else {
            log_info!("The boot record ({place}) stays as it is: this start says nothing about the usual one");
        }
        return Ok(());
    }
    volume::write_record(volume, &record)?;
    log_ok!("This start counts as good (boot record on {place})");
    if let Some(before) = goes_back_to() {
        IS_TRIAL.store(false, Ordering::Release);
        log_ok!("DuffOS {VERSION} has proved itself and is used from now on; {before} stays for going back");
    }
    Ok(())
}
