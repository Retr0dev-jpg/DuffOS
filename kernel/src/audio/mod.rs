//! Sound: what several programs play at once becomes one sound, and that goes to
//! the device.
//!
//! * `stream` has what the programs have open, and what they ask of it,
//! * `engine` is the task `sound`, which mixes and keeps the device going,
//! * `output` says what the engine needs of a device. The drivers are in
//!   [`crate::drivers`]: [`hda`], and one for USB.
//!
//! What can be said without a device is in the crate `duffos-audio`: the mixer, the
//! levels, and what is heard when a program is late.
//!
//! **Who waits for whom.** A program puts its frames into the queue of its stream
//! and waits, if at all, for room there. The task takes 10 ms at a time out of every
//! queue and waits for no program: what is not there is silent. It is ahead of what
//! is heard by a few hundredths of a second. For no device either: one that is asked
//! over a cable has a task of its own that waits for the answer. It runs before everything else,
//! does little, and looks at the clock and the device 100 times a second while something
//! plays, and not at all while nothing does.
//!
//! **What it comes out of** is up to the user, if he has chosen something and it is there
//! (`system/sound/output`); else to the driver, which knows what is plugged in. The desktop
//! shows it, and how loud it is, in the taskbar.
//!
//! **When something is wrong with the device** the engine begins it again, three times in
//! a minute at the most, and then goes on without it, or with the next one. No program
//! notices.
//!
//! **What is plugged in** while the system runs ([`add`]) gets the sound from then on, unless
//! the user has chosen something else that is there: whoever does that wants to hear with
//! it. What plays goes on where it is until the new device can begin, however long that takes. When
//! it is pulled out the sound goes back to where it was; a few hundredths of a second are lost.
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

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_abi::Error;
use duffos_audio::mix::Gain;
use duffos_audio::tone::{Note, Shape, Side};
use duffos_audio::{RATE, level};

pub use self::output::{Device, Fault, Output};
pub use self::stream::{Stream, all, close, close_all, find, open, play_notes, players};
use crate::drivers::{hda, usb};
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::{Mutex, Signal};
use crate::task::{self, Level, TaskId};
use crate::{boot, settings};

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
/// The devices that were found, on their way to the task. If there is one the task may not
/// end, so this is also looked at with [`KEEPER`] held.
static OUTPUTS: Mutex<Vec<Box<dyn Output>>> = Mutex::new("sound-devices", Vec::new());
/// Something is in [`OUTPUTS`] that was plugged in while the system runs, or was pulled out.
/// The first is said with the lock of these held.
static HAS_CHANGED: AtomicBool = AtomicBool::new(false);
/// [`start`] is over: from here on the task takes what is plugged in.
static IS_STARTED: AtomicBool = AtomicBool::new(false);
/// What the sound can come out of.
static DEVICES: Mutex<Vec<Device>> = Mutex::new("sound-device-list", Vec::new());
static IS_HEARD: AtomicBool = AtomicBool::new(false);

/// Looks for devices that play, and has the one that is used ready.
pub fn start() {
    if boot::safe_mode() {
        log_info!("Sound: not started (safe mode)");
        return;
    }
    let built_in = hda::find();
    usb::start_sound();
    let mut outputs = core::mem::take(&mut *OUTPUTS.lock());
    // The one that was found last comes first, as if they were plugged in one by one, and
    // what is built in after all of them.
    outputs.reverse();
    outputs.extend(built_in);
    IS_STARTED.store(true, Ordering::Release);
    if outputs.is_empty() {
        log_info!("No sound device found; what programs play is not heard");
        return;
    }
    let (name, volume, is_mixed) = engine::prepare(&mut outputs);
    let words = alloc::format!(
        "{name}, {RATE} Hz, 16 bits; volume {volume} %{} by {}; {} ms ahead",
        if settings::get().sound.muted { ", muted," } else { "" },
        if is_mixed { "the mixer" } else { "the device" },
        engine::STEPS_AHEAD * 10
    );
    *OUTPUTS.lock() = outputs;
    match look_after() {
        Ok(()) => log_ok!("Started sound ({words})"),
        Err(_) => log_warn!("Sound — its task cannot be started; what programs play is not heard"),
    }
}

/// What the mixer has to do for a volume if the device can do nothing.
pub fn software_level(percent: u8, is_muted: bool) -> Gain {
    if is_muted { Gain::SILENT } else { level::gain(percent) }
}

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

/// Whether the task may end, because no program has a stream open and nothing was plugged
/// in. Whoever opens one from here on starts another.
fn is_dispensable() -> bool {
    let mut keeper = KEEPER.lock();
    keeper.is_over = stream::is_none_open() && OUTPUTS.lock().is_empty();
    keeper.is_over
}

/// Called by a driver: something was plugged in that can play.
pub fn add(output: Box<dyn Output>) {
    if STOPPING.load(Ordering::Acquire) {
        return;
    }
    let is_started = {
        let mut outputs = OUTPUTS.lock();
        outputs.push(output);
        let is_started = IS_STARTED.load(Ordering::Acquire);
        HAS_CHANGED.fetch_or(is_started, Ordering::Release);
        is_started
    };
    if is_started && look_after().is_err() {
        log_warn!("Sound — its task cannot be started; what was plugged in is not used");
    }
}

/// Called by a driver: something that it has handed over was pulled out.
pub fn remove_gone() {
    HAS_CHANGED.store(true, Ordering::Release);
    SIGNAL.raise();
}

/// Whether what is played is heard: there is a device for it.
pub fn is_heard() -> bool {
    IS_HEARD.load(Ordering::Acquire)
}

/// What the sound can come out of.
pub fn devices() -> Vec<Device> {
    DEVICES.lock().clone()
}

/// Called by a driver, also in an interrupt: something has happened to its device.
pub fn look_again() {
    SIGNAL.raise();
}

/// Lets the user hear how loud it is, after he has changed that: with a short sound, unless
/// there is something to be heard already.
pub fn try_volume() {
    const TICK: Note = Note {
        pitch: 88_000,
        ms: 60,
        loudness: Gain::new(1 << 14),
        shape: Shape::Struck,
        side: Side::Both,
    };
    if is_heard() {
        play_notes(&[TICK]);
    }
}

/// How far the sound is heard, in the time of the mixer.
pub fn heard() -> u64 {
    HEARD.load(Ordering::Acquire)
}

/// Called after every change to the settings.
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
