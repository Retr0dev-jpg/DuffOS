//! Sound: what several programs play at once becomes one sound, and that goes to
//! the device.
//!
//! * `stream` has what the programs have open, and what they ask of it,
//! * `engine` is the task `sound`, which mixes and keeps the device going,
//! * `output` says what the engine needs of a device.
//!
//! What can be said without a device is in the crate `duffos-audio`: the mixer, the
//! levels, and what is heard when a program is late.
//!
//! **Who waits for whom.** A program puts its frames into the queue of its stream
//! and waits, if at all, for room there. The task takes 10 ms at a time out of every
//! queue and waits for no program: what is not there is silent. It is ahead of what
//! is heard by a few hundredths of a second. It runs before everything else, does
//! little, and looks at the clock and the device 100 times a second while something
//! plays, and not at all while nothing does.
//!
//! **Without a device** nothing is heard, and everything else is the same: the
//! streams go on by the clock, so that a player that waits until its sound has been
//! played goes on as well. There is no task then as long as no program has a stream
//! open.
//!
//! **What a program can take** are eight streams of 64 KiB, and all of them together
//! [`MOST_STREAMS`]. When it ends, whatever way, its streams fade out within 10 ms and
//! are gone. Only what it has closed itself is played to its end, a third of a second
//! at the most.

mod engine;
mod output;
mod stream;

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_abi::Error;

pub use self::stream::{Stream, all, close, close_all, find, open};
use crate::klog::log_warn;
use crate::sync::{Mutex, Signal};
use crate::task::{self, Level, TaskId};

/// The most streams that all programs together can have open.
const MOST_STREAMS: usize = 32;
/// How long the shutdown waits for the task to end.
const STOP_WAIT_MS: u64 = 2000;

/// The task, for those who need one.
struct Keeper {
    task: Option<TaskId>,
    /// It has found nothing to do and is ending.
    is_over: bool,
}

static KEEPER: Mutex<Keeper> = Mutex::new("sound-task", Keeper { task: None, is_over: false });
/// Something has changed that the task should look at.
static SIGNAL: Signal = Signal::new();
static SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);
static STOPPING: AtomicBool = AtomicBool::new(false);
/// Something plays, and the task looks 100 times a second. Otherwise it sleeps.
static IS_RUNNING: AtomicBool = AtomicBool::new(false);
/// How far the sound is heard, in the time of the mixer.
static HEARD: AtomicU64 = AtomicU64::new(0);

/// Has the task running, and has it look at what has changed.
fn look_after() -> Result<(), Error> {
    let mut keeper = KEEPER.lock();
    if keeper.is_over
        && let Some(task) = keeper.task.take()
        && !task::join(task, STOP_WAIT_MS)
    {
        log_warn!("Sound — its last task did not end in {STOP_WAIT_MS} ms");
    }
    if keeper.task.is_none() {
        if STOPPING.load(Ordering::Relaxed) {
            return Err(Error::Interrupted);
        }
        keeper.is_over = false;
        keeper.task = Some(task::spawn_at("sound", Level::Urgent, engine::run).map_err(|_| Error::NoMemory)?);
    }
    drop(keeper);
    SIGNAL.raise();
    Ok(())
}

/// Called when a program has done something to a stream: has the task play it, if it
/// sleeps.
pub fn wake() {
    // The program has changed the stream before. The task says first that it sleeps, and
    // looks at the streams once more before it does.
    if !IS_RUNNING.load(Ordering::SeqCst) {
        SIGNAL.raise();
    }
}

/// Whether the task may end, because no program has a stream open. Whoever opens one
/// from here on starts another.
fn is_dispensable() -> bool {
    let mut keeper = KEEPER.lock();
    keeper.is_over = stream::is_none_open();
    keeper.is_over
}

/// Whether what is played is heard: there is a device for it.
pub fn is_heard() -> bool {
    false
}

/// How far the sound is heard, in the time of the mixer.
pub fn heard() -> u64 {
    HEARD.load(Ordering::Acquire)
}

/// Called after every change to the branch `system` of the registry.
pub fn settings_changed() {
    SETTINGS_CHANGED.store(true, Ordering::Release);
    SIGNAL.raise();
}

/// Part of a shutdown, when the programs are over: the last sound fades out, and the
/// device is silent before the disk is written for the last time.
pub fn stop() {
    STOPPING.store(true, Ordering::Release);
    let Some(task) = KEEPER.lock().task.take() else {
        return;
    };
    SIGNAL.raise();
    if !task::join(task, STOP_WAIT_MS) {
        log_warn!("Sound — its task did not end in {STOP_WAIT_MS} ms");
    }
}
