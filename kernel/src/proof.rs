//! Whether this start is a good one, on a disk that DuffOS was installed on.
//!
//! The boot manager counts the starts that do not get to the desktop, and the first
//! start of a new version is the only one it gets. So the kernel tells it, in the boot
//! record, when a start was good. What that means is in [`duffos_boot::proof`]: the
//! desktop has been there for ten seconds and still goes on, or the system is shut down
//! in an orderly way before that, and the desktop ends when it is told to.
//!
//! The first start of a new version, a trial, also has to come to an end if it is no
//! good. Then the computer restarts by itself, and the boot manager goes back to the
//! version before:
//!
//! * after a panic, once the report has been shown for a while and saved
//!   ([`goes_back_to`] is what [`crate::panic`] asks);
//! * if nothing has moved on for three minutes, or there is no volume to run from.
//!   The timer interrupt of each processor looks after that ([`end_failed_trial`]), since
//!   what is wrong may be that no task gets on. It ends the trial with a panic: then the
//!   report has what the kernel was doing.
//!
//! # What counts as moving on
//!
//! The clock begins with the timer of the kernel ([`begin`]), long before there is a volume.
//! From there on these are steps, and nothing else:
//!
//! * a line that the task `kernel` writes into the log. It is the one that starts the
//!   system, and each piece of the start says in a line of its own what came of it;
//! * a request to a disk that this task has made and that the disk has done. With that a
//!   volume that is checked or repaired for an hour moves on, and so does a slow stick. One
//!   that failed is none: whoever tries it again for ever does not get anywhere;
//! * once the start is over, each time that the task goes through what it looks after;
//! * each time that the desktop goes through its loop, which it does four times in a second at
//!   least, if nobody does anything either. For the desktop itself that counts from the moment on
//!   at which there is a volume: it, or the panel for signing in or the guide of the first
//!   start on it, has to come and to go on, and what the user does meanwhile does not
//!   matter. For the task `kernel` it counts while that waits for what somebody says ([`Waits`]),
//!   which may take any time: for the password of the disk, before there is a volume, and for what
//!   is to become of work that is not saved, when the system is shut down or somebody signs out.
//!   That a shutdown was asked for is no step: a task that stands still does not hear of it.
//!
//! The choices of the start need no such thing: the boot manager shows them, before it starts
//! a kernel. What stands still before the kernel has its timer the firmware ends, as long as it
//! has the computer; for the moment between the two there is nobody.
//!
//! A good start that cannot be noted, because the disk takes no more writes for one, is
//! as good as none to the boot manager. It is tried once more at the shutdown, and if it
//! was that of a new version, the user is told that the next start leaves it again.
//!
//! What dies without a panic resets the computer, or somebody does who sees that nothing
//! happens. That comes to the same: before the first line of a kernel is run the record
//! says that its trial has begun.

use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use duffos_boot::next::NextStart;
use duffos_boot::proof::{Failure, Proof, TRIAL_MS, Verdict};
use duffos_boot::record::{Once, Record};
use duffos_boot::{options, update, volume};
use duffos_fs::{FileSystem, FsError};

use crate::boot::origin;
use crate::esp::{self, NoEsp, Place};
use crate::gui::desktop;
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::{InitCell, SpinLock};
use crate::task::{self, TaskId};
use crate::util::FixedString;
use crate::{VERSION, boot, disklock, fs, next_start, time, versions};

/// How often it is looked whether the desktop has come, and later whether it has been
/// there for long enough.
const LOOK_MS: u64 = 500;
/// How long a program that uses the EFI partition is waited for before it is tried again.
const AGAIN_MS: u64 = 5_000;

/// How far the start has got. `None` before there is anything to watch, and after
/// everything has been said.
static PROOF: SpinLock<Option<Watch>> = SpinLock::new("proof", None);

/// How far the start has got, and what is needed to see that it gets further.
struct Watch {
    proof: Proof,
    has_volume: bool,
    /// What [`STEPS`] and the desktop had counted when somebody looked last.
    steps: u32,
    rounds: u32,
}

/// Whether the timer interrupts look after this start: it is a trial, and nobody has said yet
/// what has come of it.
static IS_WATCHED: AtomicBool = AtomicBool::new(false);
/// The steps of the task `kernel` in a start that is looked after.
static STEPS: AtomicU32 = AtomicU32::new(0);
/// That task waits for what somebody says who sits at the computer.
static WAITS: AtomicBool = AtomicBool::new(false);
/// The start was a good one, but the disk did not take that. Only the shutdown tries it
/// once more.
static UNSAID: AtomicBool = AtomicBool::new(false);

/// The version the computer goes back to if this trial fails.
static VERSION_BEFORE: InitCell<FixedString<32>> = InitCell::new();
/// Whether this is a trial that is not over yet.
static IS_TRIAL: AtomicBool = AtomicBool::new(false);

/// What the boot record says about other versions than the one that runs.
#[derive(Default)]
pub struct Others {
    /// The one that one can go back to.
    pub before: Option<String>,
    /// The last new one that did not get to the desktop.
    pub failed: Option<String>,
}

/// As of the moment this start was found good.
static OTHERS: InitCell<Others> = InitCell::new();

/// What the boot record says about other versions. `None` as long as it was not read, and
/// where there is none.
pub fn others() -> Option<&'static Others> {
    OTHERS.get()
}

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

/// Starts to look after a trial. Once the timer of the kernel interrupts: from here on a new
/// version that hangs comes to an end by itself.
pub fn begin() {
    let Some(before) = goes_back_to() else {
        return;
    };
    *PROOF.lock() = Some(Watch::new(true));
    IS_WATCHED.store(true, Ordering::Release);
    log_info!(
        "This is the first start of DuffOS {VERSION}; if nothing moves on for {} minutes, the computer goes back to {before}",
        TRIAL_MS / 60_000
    );
}

/// Whether this is the first start of a new version, and its clock runs. The timer of each
/// processor ticks as long as that is so, also if it has nothing to do.
pub fn is_watched() -> bool {
    IS_WATCHED.load(Ordering::Relaxed)
}

/// The task that runs has got a step further: it has written a line into the log, or a disk has
/// done what it was asked for. Whoever is not the task that starts the system is not meant.
pub fn makes_a_step() {
    if is_watched() && task::current() == TaskId::KERNEL {
        STEPS.fetch_add(1, Ordering::Relaxed);
    }
}

/// As long as this is there, the task `kernel` waits for what somebody says who sits at the
/// computer. That may take any time, so the desktop, which shows the question, moves on for it.
/// Only that task has one, and never two of them.
pub struct Waits(());

impl Waits {
    pub fn for_somebody() -> Self {
        WAITS.store(true, Ordering::Release);
        Self(())
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        WAITS.store(false, Ordering::Release);
    }
}

/// It is known by now whether there is a volume to run from: starts to watch how far the start
/// gets, if that is not watched yet. Without the boot manager nobody asks.
pub fn start() {
    let mut proof = PROOF.lock();
    if !origin::start().is_some_and(|start| start.options.manager) {
        end_watch(&mut proof);
        return;
    }
    let is_trial = goes_back_to().is_some();
    if origin::root().is_some() {
        let watch = proof.get_or_insert_with(|| Watch::new(is_trial));
        watch.look(now_ms());
        watch.has_volume = true;
        watch.proof.root_mounted();
    } else if is_trial {
        // The timer ends it.
        proof.get_or_insert_with(|| Watch::new(is_trial)).proof.root_missing();
    } else {
        // It cannot be a good one any more, and nobody is to come of it.
    }
}

/// Nobody looks at this start any more.
fn end_watch(proof: &mut Option<Watch>) -> Option<Watch> {
    IS_WATCHED.store(false, Ordering::Release);
    proof.take()
}

impl Watch {
    fn new(is_trial: bool) -> Self {
        Self {
            proof: Proof::new(is_trial, now_ms()),
            has_volume: false,
            steps: STEPS.load(Ordering::Relaxed),
            rounds: desktop::rounds(),
        }
    }

    /// Sees who has moved on since the last time, and says what that comes to.
    fn look(&mut self, now: u64) -> Verdict {
        let (steps, rounds) = (STEPS.load(Ordering::Relaxed), desktop::rounds());
        let has_gone_round = rounds != self.rounds;
        if steps != self.steps || has_gone_round && WAITS.load(Ordering::Acquire) {
            self.proof.start_moves(now);
        }
        // Before there is a volume that is only the panel for the password of the disk.
        if has_gone_round && self.has_volume {
            self.proof.desktop_moves(now);
        }
        (self.steps, self.rounds) = (steps, rounds);
        self.proof.verdict(now)
    }
}

/// Ends the trial if it has failed. For the timer interrupt, which waits for nobody: if
/// somebody else is looking, there is the next one.
pub fn end_failed_trial() {
    if !is_watched() {
        return;
    }
    let verdict = PROOF.try_lock().and_then(|mut proof| proof.as_mut().map(|watch| watch.look(now_ms())));
    let Some(Verdict::Failed(failure)) = verdict else {
        return;
    };
    let minutes = TRIAL_MS / 60_000;
    match failure {
        Failure::NoVolume => panic!("DuffOS {VERSION} did not find the volume of the system"),
        Failure::StartStands if desktop::is_showing() => {
            panic!("DuffOS {VERSION} did not get further than to the desktop: nothing has moved on for {minutes} minutes")
        }
        Failure::StartStands => {
            panic!("DuffOS {VERSION} did not get to the desktop: its start has not moved on for {minutes} minutes")
        }
        Failure::NoDesktop => panic!("DuffOS {VERSION} did not get to the desktop within {minutes} minutes after its start"),
        Failure::DesktopStands => panic!("the desktop of DuffOS {VERSION} has not moved on for {minutes} minutes"),
    }
}

/// Looks how far the start has got, and has a good one written into the boot record.
/// Called by the kernel's own task; the result is in how many milliseconds it is to
/// come again, if at all.
pub fn tick() -> Option<u64> {
    if UNSAID.load(Ordering::Relaxed) {
        return None;
    }
    // The lock is let go of before the disk is asked for anything.
    let verdict = {
        let (mut proof, now) = (PROOF.lock(), now_ms());
        let watch = proof.as_mut()?;
        // The start is over, or this task would not come here.
        watch.proof.start_moves(now);
        watch.proof.desktop_is_due(now);
        watch.look(now)
    };
    if verdict != Verdict::Good {
        return Some(LOOK_MS);
    }
    match esp::with_esp(note) {
        Ok(record) => {
            end_watch(&mut PROOF.lock());
            if let Some(record) = record {
                versions::put_in_order(&record);
            }
            None
        }
        Err(NoEsp::InUse) => Some(AGAIN_MS),
        Err(error) => {
            // The version works, so nobody ends it.
            IS_WATCHED.store(false, Ordering::Release);
            UNSAID.store(true, Ordering::Relaxed);
            log_failure(&error);
            if let Some(before) = goes_back_to() {
                versions::tell_that_nobody_knows(&error, before);
            }
            None
        }
    }
}

/// The system is shut down in an orderly way, which makes a good start of one that has
/// shown the desktop, unless that stands still. For when the programs and the desktop have ended,
/// and the disks still run.
pub fn stop() {
    let Some(watch) = end_watch(&mut PROOF.lock()) else {
        return;
    };
    let has_ended = !desktop::is_showing();
    if watch.proof.is_good_at_shutdown(has_ended) {
        if let Err(error) = esp::with_esp(note) {
            log_failure(&error);
        }
    } else if !has_ended {
        log_warn!("Boot record — the desktop has not ended when it was told to; this start does not count as a good one");
    }
}

/// The system is shut down while it asks for the password of the disk. That is no start that has
/// failed: the boot manager does not count it, and tries a new version once more. A computer that
/// is switched off by its button meanwhile tells nobody, and that start counts.
pub fn stop_at_the_lock() {
    if !origin::start().is_some_and(|start| start.options.manager) {
        return;
    }
    let taken_back = esp::with_esp(|volume, place| {
        let mut record = match volume::read_record(volume) {
            Ok(record) => record,
            Err(error) => {
                log_warn!("Boot record ({place}) — {error}; it is left as it is");
                return Ok(());
            }
        };
        if record.stopped_at_the_lock(VERSION, boot::safe_mode()) {
            volume::write_record(volume, &record)?;
            log_ok!("This start does not count: nobody has unlocked the disk (boot record on {place})");
        }
        Ok(())
    });
    if let Err(error) = taken_back {
        log_warn!("Boot record — {error}; the next start takes this one for one that has failed");
    }
}

fn log_failure(error: &NoEsp) {
    log_warn!("Boot record — {error}; the next start does not know that this one was good");
}

/// Writes into the boot record that this start was a good one. The result is the record,
/// if this version is the one that is used every day.
fn note(volume: &mut dyn FileSystem, place: Place) -> Result<Option<Record>, FsError> {
    let mut record = match volume::read_record(volume) {
        Ok(record) => record,
        // The next start asks what is to be done, and makes a new one.
        Err(error) => {
            log_warn!("Boot record ({place}) — {error}; it is left as it is");
            return Ok(None);
        }
    };
    let is_safe = boot::safe_mode();
    let trial = goes_back_to();
    let mut is_changed = record.started_well(VERSION, is_safe, trial);
    let is_usual = !is_safe && record.current().is_some_and(|current| current.eq_ignore_ascii_case(VERSION));
    if is_usual && let Some(oldest) = fs::kind().and_then(|kind| update::oldest_reader(kind, disklock::is_root_encrypted(), VERSION)) {
        // A record that was lost does not know it any more, so it is said every time.
        is_changed |= record.root_needs(oldest);
    }
    // What was asked for this start is still there if the boot manager could not write the
    // record. Nobody waits for it any more.
    let left_over = record.once().filter(|_| next_start::is_unasked());
    if let Some(once) = left_over {
        record.ask_once(None);
        // An older boot manager does it all the same.
        if is_usual && matches!(once, Once::Safe | Once::Recovery | Once::Previous) {
            next_start::tell_that_it_was_not_done();
        }
    }
    if is_changed || left_over.is_some() {
        #[cfg(feature = "fails-at-start")]
        crate::start::failure::answer_to_the_note()?;
        volume::write_record(volume, &record)?;
    }
    if let Some(once) = left_over {
        log_ok!("Took out what this start was asked for: {} (boot record on {place})", NextStart::from_once(once));
    }
    if is_changed {
        log_ok!("This start counts as good (boot record on {place})");
    } else if is_usual {
        log_ok!("This start counts as good (nothing to write into the boot record on {place})");
    } else if left_over.is_none() {
        log_info!("The boot record ({place}) stays as it is: this start says nothing about the usual one");
    }
    // Nothing but what is said about it depends on the folder.
    let kernels = volume::kernels(volume).unwrap_or_default();
    // It may be this one that was started for once.
    let before = record.version_before(&kernels).filter(|before| !before.eq_ignore_ascii_case(VERSION)).map(String::from);
    if is_usual && trial.is_some() {
        IS_TRIAL.store(false, Ordering::Release);
        match &before {
            Some(before) => log_ok!("DuffOS {VERSION} has proved itself and is used from now on; {before} stays for going back"),
            None => log_ok!("DuffOS {VERSION} has proved itself and is used from now on; there is none to go back to"),
        }
        versions::tell_of_the_update(before.as_deref());
    }
    // At the shutdown it may have been said already.
    let _ = OTHERS.set(Others { before, failed: record.failed().map(String::from) });
    Ok(is_usual.then_some(record))
}
