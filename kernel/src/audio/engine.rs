//! The task that mixes, a step of 10 ms after the other, and hands the steps to the
//! device.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use duffos_audio::mix::Gain;
use duffos_audio::mixer::{Mixer, STEP};
use duffos_audio::RATE;

use super::output::{Fault, Nowhere, Output};
use super::stream::Copy;
use super::{DEVICES, HEARD, IS_HEARD, IS_RUNNING, OUTPUTS, SETTINGS_CHANGED, SIGNAL, STOPPING, is_dispensable};
use crate::klog::{log_info, log_ok, log_warn};
use crate::settings;
use crate::time::{self, Deadline};

/// How far ahead of what is heard it mixes, in steps: 30 ms. So long can the task be kept
/// from its work without anybody hearing it.
pub(super) const STEPS_AHEAD: u64 = 3;
const AHEAD: u64 = STEPS_AHEAD * STEP as u64;
/// So long after the last sound a device goes on, in frames: 5 seconds. It takes a moment
/// to begin again, and some loudspeakers click.
const LINGER: u64 = 5 * RATE as u64;
/// How often it looks while something plays, in milliseconds.
const LOOK_MS: u64 = 10;
/// How often a device is begun again within [`FAULTS_WITHIN_MS`] after something was
/// wrong with it, before it is given up.
const MOST_FAULTS: usize = 3;
const FAULTS_WITHIN_MS: u64 = 60_000;
/// How often the log says that sound was missing, at most.
const TELL_MS: u64 = 60_000;
/// How long the shutdown waits until the last sound has faded out.
const FADE_MS: u64 = 200;

struct Engine {
    /// The devices that can play. The first of them does. If there is none,
    /// `nowhere` takes its place.
    outputs: Vec<Box<dyn Output>>,
    nowhere: Nowhere,
    is_running: bool,
    mixer: Mixer,
    streams: Copy,
    /// What the mixer does for the volume.
    level: Gain,
    /// How many frames have been mixed, how many when the device began, and how many
    /// of them are heard. This is the time that streams are told.
    mixed: u64,
    began: u64,
    heard: u64,
    /// Until when there is something to be heard.
    busy_until: u64,
    /// When something was wrong with the device, in ticks of the clock.
    faults: Vec<u64>,
    dry: Dry,
    /// How many steps with something in them a device has played.
    steps: u64,
}

/// How often the device came to where nothing had been mixed yet.
struct Dry {
    ever: u64,
    /// What the log has said about it, and when it may say something again.
    told: u64,
    tell_again: Option<Deadline>,
}

/// The task.
pub(super) fn run() {
    let mut engine = Box::new(Engine {
        outputs: core::mem::take(&mut *OUTPUTS.lock()),
        nowhere: Nowhere::new(),
        is_running: false,
        mixer: Mixer::new(),
        streams: Copy::new(),
        level: Gain::SILENT,
        mixed: 0,
        began: 0,
        heard: 0,
        busy_until: 0,
        faults: Vec::new(),
        dry: Dry { ever: 0, told: 0, tell_again: None },
        steps: 0,
    });
    HEARD.store(0, Ordering::Release);
    engine.use_first();
    while !STOPPING.load(Ordering::Acquire) {
        if SETTINGS_CHANGED.swap(false, Ordering::AcqRel) {
            engine.set_level();
        }
        let was_running = engine.is_running;
        if let Err(fault) = engine.look() {
            engine.recover(&fault);
            continue;
        }
        match (engine.is_running, was_running) {
            (true, _) => SIGNAL.wait(LOOK_MS),
            // Whoever wrote something meanwhile did not know that it would stop.
            (false, true) => continue,
            (false, false) if engine.outputs.is_empty() && is_dispensable() => return,
            (false, false) => SIGNAL.wait(engine.output().rest_ms()),
        };
    }
    engine.stop();
}

impl Engine {
    fn output(&mut self) -> &mut dyn Output {
        match self.outputs.first_mut() {
            Some(output) => &mut **output,
            None => &mut self.nowhere,
        }
    }

    /// Says to everybody else what the sound comes out of, and to that how loud it is.
    fn use_first(&mut self) {
        self.set_level();
        let mut devices = Vec::new();
        for (at, output) in self.outputs.iter().enumerate() {
            devices.extend(output.devices().into_iter().map(|mut device| {
                device.is_in_use &= at == 0;
                device
            }));
        }
        IS_HEARD.store(!self.outputs.is_empty(), Ordering::Release);
        *DEVICES.lock() = devices;
    }

    fn set_level(&mut self) {
        let settings = settings::get();
        self.level = self.output().set_level(settings.volume, settings.muted);
    }

    /// Sees how far the device is and mixes what it needs next.
    fn look(&mut self) -> Result<(), Fault> {
        if self.output().look_after()? {
            self.use_first();
            log_info!("Sound goes to {} now", self.output().name());
        }
        self.streams.refresh();
        let is_busy = self.streams.streams.iter().any(|stream| stream.sound.lock().is_active());
        if is_busy {
            self.busy_until = self.mixed + STEP as u64;
            if !self.is_running {
                self.begin()?;
            }
        }
        if self.is_running {
            self.heard = self.began + self.output().played()?;
            if self.heard > self.mixed {
                // The task was late, and silence was heard in place of what comes now.
                self.mixed = self.heard;
                self.dry.ever += u64::from(is_busy && !self.outputs.is_empty());
            }
            while self.mixed < self.heard + AHEAD {
                self.mix();
                self.steps += u64::from(is_busy && !self.outputs.is_empty());
            }
        }
        HEARD.store(self.heard, Ordering::Release);
        self.streams.look_after();
        // Without a device there is nothing that could click.
        let linger = if self.outputs.is_empty() { AHEAD } else { LINGER };
        if self.is_running && self.heard >= self.busy_until + linger {
            self.end();
        }
        self.dry.tell();
        Ok(())
    }

    fn begin(&mut self) -> Result<(), Fault> {
        self.output().begin()?;
        self.is_running = true;
        IS_RUNNING.store(true, Ordering::SeqCst);
        // It has begun with silence, and is on its way: what is mixed first comes a step
        // later.
        self.began = self.mixed;
        self.mixed += STEP as u64;
        Ok(())
    }

    fn mix(&mut self) {
        for stream in &self.streams.streams {
            self.mixer.add(&mut stream.sound.lock(), self.mixed);
        }
        let at = self.mixed - self.began;
        let frames = self.mixer.finish(self.level);
        match self.outputs.first_mut() {
            Some(output) => output.put(at, frames),
            None => self.nowhere.put(at, frames),
        }
        self.mixed += STEP as u64;
    }

    fn end(&mut self) {
        if self.is_running {
            self.output().end();
            self.is_running = false;
            IS_RUNNING.store(false, Ordering::SeqCst);
            // Nothing is left that could still be heard.
            self.heard = self.mixed;
            HEARD.store(self.heard, Ordering::Release);
        }
    }

    /// Something is wrong with the device. It is begun again, if that has not helped too
    /// often already. The streams go on either way.
    fn recover(&mut self, fault: &Fault) {
        self.end();
        let now = time::ticks();
        self.faults.retain(|&then| time::ms_of(now - then) < FAULTS_WITHIN_MS);
        self.faults.push(now);
        let name = self.output().name();
        if !fault.is_final && self.faults.len() <= MOST_FAULTS {
            log_warn!("Sound — {name}: {fault}; it begins again");
            return;
        }
        log_warn!("Sound — {name}: {fault}; it is not used any more");
        if !self.outputs.is_empty() {
            self.outputs.remove(0);
        }
        self.faults.clear();
        self.use_first();
        match self.outputs.is_empty() {
            true => log_info!("What programs play is not heard from here on"),
            false => log_info!("Sound goes to {} now", self.output().name()),
        }
    }

    /// The system shuts down: what is still heard fades out, and the devices rest.
    fn stop(&mut self) {
        let deadline = Deadline::after_ms(FADE_MS);
        self.level = Gain::SILENT;
        let faded = self.mixed + STEP as u64;
        while self.is_running && self.heard < faded && !deadline.expired() && self.look().is_ok() {
            SIGNAL.wait(LOOK_MS);
        }
        self.end();
        if !self.outputs.is_empty() {
            self.outputs.clear();
            IS_HEARD.store(false, Ordering::Release);
            log_ok!("Stopped sound ({} played, ran dry {})", in_words(self.steps / 100), times(self.dry.ever));
        }
    }
}

impl Dry {
    /// Says in the log that something was missing, but not again and again.
    fn tell(&mut self) {
        if self.ever > self.told && self.tell_again.is_none_or(|deadline| deadline.expired()) {
            log_warn!(
                "Sound ran dry {}: the mixer was kept from its work for more than {} ms",
                times(self.ever - self.told),
                STEPS_AHEAD * 10
            );
            self.told = self.ever;
            self.tell_again = Some(Deadline::after_ms(TELL_MS));
        }
    }
}

fn in_words(seconds: u64) -> String {
    match seconds {
        0..60 => alloc::format!("{seconds} s"),
        _ => alloc::format!("{} min {} s", seconds / 60, seconds % 60),
    }
}

fn times(number: u64) -> String {
    match number {
        1 => String::from("once"),
        _ => alloc::format!("{number} times"),
    }
}
