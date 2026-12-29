//! The task that mixes, a step of 10 ms after the other, and hands the steps to the
//! device.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use duffos_audio::mix::Gain;
use duffos_audio::mixer::{Mixer, STEP};
use duffos_audio::{RATE, device};

use super::output::{Device, Fault, Nowhere, Output};
use super::stream::Copy;
use super::{
    DEVICES, HAS_CHANGED, HEARD, IS_HEARD, IS_RUNNING, OUTPUTS, SETTINGS_CHANGED, SIGNAL, STOPPING, is_dispensable,
};
use crate::gui::desktop;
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
    /// What can play, and which of them does. If there is none, `nowhere` takes its place.
    outputs: Vec<Box<dyn Output>>,
    used: usize,
    nowhere: Nowhere,
    /// What the sound comes out of, and whether that are headphones.
    goes_to: String,
    has_headphones: bool,
    is_running: bool,
    /// The one that is used was asked to begin, and is not ready yet.
    is_waited_for: bool,
    /// The sound is to go to another one, and stays where it is until that one is ready.
    is_turning: bool,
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

/// All that the sound can come out of, with the output it is at and its place there. No two
/// have the same name.
fn devices(outputs: &[Box<dyn Output>], used: usize) -> Vec<(usize, usize, Device)> {
    let mut all = Vec::new();
    for (at, output) in outputs.iter().enumerate() {
        all.extend(output.devices().into_iter().enumerate().map(|(place, mut device)| {
            device.is_in_use &= at == used;
            // Where nobody has chosen, the output that came last plays. It stands first.
            device.is_first_choice &= at == 0;
            (at, place, device)
        }));
    }
    let mut names: Vec<String> = all.iter().map(|(_, _, device)| device.name.clone()).collect();
    device::numbered(&mut names);
    for ((_, _, device), name) in all.iter_mut().zip(names) {
        device.name = name;
    }
    all
}

/// What the sound comes out of.
fn device_in_use(outputs: &[Box<dyn Output>], used: usize) -> Option<Device> {
    devices(outputs, used).into_iter().map(|(_, _, device)| device).find(|device| device.is_in_use)
}

/// Sends the sound where the user wants it, or where it goes by itself if he has chosen
/// nothing, or something that is not there or that nothing is plugged into. Returns which
/// output that is.
fn direct(outputs: &mut [Box<dyn Output>]) -> usize {
    let wanted = settings::get().sound.output;
    let is_wanted = |device: &Device| !device.is_empty && wanted.is_some_and(|wanted| wanted.is_of(&device.name));
    let found = devices(outputs, 0).into_iter().find(|(_, _, device)| is_wanted(device));
    let (used, place) = found.map_or((0, None), |(output, place, _)| (output, Some(place)));
    if let Some(output) = outputs.get_mut(used) {
        output.prefer(place);
    }
    used
}

/// Has the outputs ready before the task begins: what is heard first comes out of the right
/// one, as loud as it should be. Says what that is called, how loud it is, and whether the
/// mixer has to see to that.
pub(super) fn prepare(outputs: &mut [Box<dyn Output>]) -> (String, u8, bool) {
    let used = direct(outputs);
    let device = device_in_use(outputs, used);
    let sound = settings::get().sound;
    let volume = sound.level(device.as_ref().is_some_and(|device| device.is_headphones));
    let is_mixed = outputs[used].set_level(volume, sound.muted) != Gain::FULL;
    (device.map_or_else(|| outputs[used].name(), |device| device.name), volume, is_mixed)
}

/// The task.
pub(super) fn run() {
    let mut outputs = Vec::new();
    {
        // Those that were there when the system started. What was plugged in has its turn
        // below, all of it together.
        let mut found = OUTPUTS.lock();
        if !HAS_CHANGED.load(Ordering::Acquire) {
            outputs = core::mem::take(&mut *found);
        }
    }
    let used = direct(&mut outputs);
    let mut engine = Box::new(Engine {
        // The log has said it already.
        goes_to: device_in_use(&outputs, used).map(|device| device.name).unwrap_or_default(),
        outputs,
        used,
        nowhere: Nowhere::new(),
        has_headphones: false,
        is_running: false,
        is_waited_for: false,
        is_turning: false,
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
    engine.direct();
    while !STOPPING.load(Ordering::Acquire) {
        if HAS_CHANGED.swap(false, Ordering::AcqRel) {
            engine.come_and_go();
        }
        if SETTINGS_CHANGED.swap(false, Ordering::AcqRel) {
            engine.direct();
        }
        let was_running = engine.is_running;
        if let Err(fault) = engine.look() {
            let used = engine.used;
            engine.recover(used, &fault);
            continue;
        }
        match (engine.is_running, was_running) {
            (true, _) => SIGNAL.wait(LOOK_MS),
            // Whoever wrote something meanwhile did not know that it would stop.
            (false, true) => continue,
            (false, false) if engine.outputs.is_empty() && is_dispensable() => return,
            (false, false) => SIGNAL.wait(engine.rest_ms()),
        };
    }
    engine.stop();
}

impl Engine {
    fn output(&mut self) -> &mut dyn Output {
        match self.outputs.get_mut(self.used) {
            Some(output) => &mut **output,
            None => &mut self.nowhere,
        }
    }

    /// Takes over what was plugged in, and lets go of what was pulled out. The sound goes to
    /// the one that came last, unless the user has chosen another one.
    fn come_and_go(&mut self) {
        let mut new = core::mem::take(&mut *OUTPUTS.lock());
        new.retain(|output| !output.is_gone());
        if !new.is_empty() {
            self.faults.clear();
        }
        let is_lost = self.output().is_gone();
        if is_lost {
            self.end();
            self.faults.clear();
            // None of them, until it is said below which.
            self.used = self.outputs.len();
        }
        for at in (0..self.outputs.len()).rev() {
            if self.outputs[at].is_gone() {
                self.outputs.remove(at);
                self.used -= usize::from(at < self.used);
            }
        }
        new.reverse();
        self.used += new.len();
        self.outputs.splice(0..0, new);
        self.direct();
        if is_lost {
            self.say_if_none_is_left();
        }
    }

    fn say_if_none_is_left(&self) {
        if self.outputs.is_empty() {
            log_info!("What programs play is not heard from here on");
        }
    }

    /// Has the sound go where it should go now, as loud as it should be, and says to everybody
    /// else what it comes out of.
    fn direct(&mut self) {
        let wanted = direct(&mut self.outputs);
        let result = self.turn_to(wanted);
        // One of them may have been getting ready for nothing.
        for (at, output) in self.outputs.iter_mut().enumerate() {
            if at != self.used && !(self.is_turning && at == wanted) {
                output.end();
            }
        }
        if let Err(fault) = result {
            // Which comes back here.
            self.recover(wanted, &fault);
            return;
        }
        let devices: Vec<Device> = devices(&self.outputs, self.used).into_iter().map(|(_, _, device)| device).collect();
        let in_use = devices.iter().find(|device| device.is_in_use);
        self.has_headphones = in_use.is_some_and(|device| device.is_headphones);
        if let Some(device) = in_use
            && device.name != self.goes_to
        {
            log_info!("Sound goes to {} now", device.name);
            self.goes_to = device.name.clone();
        }
        self.set_level();
        IS_HEARD.store(!self.outputs.is_empty(), Ordering::Release);
        *DEVICES.lock() = devices;
        desktop::signs_changed();
    }

    /// Has the sound go to the output `wanted`. What plays goes on where it is until that one is
    /// ready to begin: a device can take seconds for that.
    fn turn_to(&mut self, wanted: usize) -> Result<(), Fault> {
        self.is_turning = false;
        if wanted == self.used {
            return Ok(());
        }
        let mut is_ready = false;
        if self.is_running && wanted < self.outputs.len() {
            // Before it begins: what is heard first is as loud as it should be.
            let device = device_in_use(&self.outputs, wanted);
            self.tell_level(wanted, device.is_some_and(|device| device.is_headphones));
            match self.outputs[wanted].begin() {
                Ok(true) => is_ready = true,
                Ok(false) => {
                    self.is_turning = true;
                    return Ok(());
                }
                // What plays may be in its way: it takes a part of the bus, and both can belong to the
                // same device. Before it is given up it is tried once more while nothing else plays.
                Err(fault) if fault.has_no_room => {}
                Err(fault) => return Err(fault),
            }
        }
        self.end();
        self.used = wanted;
        // The one before may have had the same name.
        self.goes_to.clear();
        if is_ready {
            self.has_begun();
        } else {
            // It may have been getting ready already. The next look sees whether it is wanted.
            self.is_waited_for = true;
        }
        Ok(())
    }

    fn set_level(&mut self) {
        self.level = self.tell_level(self.used, self.has_headphones);
    }

    /// Tells the output `at` how loud it should be. Returns what the mixer has to do for that.
    fn tell_level(&mut self, at: usize, has_headphones: bool) -> Gain {
        let sound = settings::get().sound;
        // At the shutdown it stays quiet, whatever a device has to say.
        let is_muted = sound.muted || STOPPING.load(Ordering::Acquire);
        let output = self.outputs.get_mut(at).map_or(&mut self.nowhere as &mut dyn Output, |output| &mut **output);
        output.set_level(sound.level(has_headphones), is_muted)
    }

    /// Looks whether anything was plugged in or pulled out, also where the sound does not
    /// come out now: it may be what the user has chosen. An output that does not work any
    /// more is not kept for the time when it would be needed.
    fn look_at_sockets(&mut self) -> Result<(), Fault> {
        let mut has_changed = self.output().look_after()?;
        for at in (0..self.outputs.len()).rev() {
            if at == self.used {
                continue;
            }
            match self.outputs[at].look_after() {
                Ok(changed) => has_changed |= changed,
                Err(fault) => {
                    log_warn!("Sound — {}: {fault}; it is not used any more", self.outputs[at].name());
                    self.outputs.remove(at);
                    self.used -= usize::from(at < self.used);
                    has_changed = true;
                }
            }
        }
        if has_changed {
            self.direct();
        }
        Ok(())
    }

    /// How long nobody has to look at the outputs while nothing plays.
    fn rest_ms(&self) -> u64 {
        self.outputs.iter().map(|output| output.rest_ms()).min().unwrap_or_else(|| self.nowhere.rest_ms())
    }

    /// Sees how far the device is and mixes what it needs next.
    fn look(&mut self) -> Result<(), Fault> {
        self.look_at_sockets()?;
        self.streams.refresh();
        let is_busy = self.streams.streams.iter().any(|stream| stream.sound.lock().is_active());
        if is_busy {
            self.busy_until = self.mixed + STEP as u64;
            if !self.is_running {
                self.is_waited_for = true;
                if self.output().begin()? {
                    self.has_begun();
                }
            }
        } else if core::mem::take(&mut self.is_waited_for) {
            self.output().end();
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
            if self.is_turning {
                self.direct();
            }
        }
        self.dry.tell();
        Ok(())
    }

    /// The output that is used now has begun to play.
    fn has_begun(&mut self) {
        self.is_waited_for = false;
        self.is_running = true;
        IS_RUNNING.store(true, Ordering::SeqCst);
        // It has begun with silence, and is on its way: what is mixed first comes a step
        // later.
        self.began = self.mixed;
        self.mixed += STEP as u64;
    }

    fn mix(&mut self) {
        for stream in &self.streams.streams {
            self.mixer.add(&mut stream.sound.lock(), self.mixed);
        }
        let at = self.mixed - self.began;
        let frames = self.mixer.finish(self.level);
        match self.outputs.get_mut(self.used) {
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

    /// Something is wrong with the output `at`, which plays or was to begin. It is begun again,
    /// if that has not helped too often already. The streams go on either way.
    fn recover(&mut self, at: usize, fault: &Fault) {
        let Some(output) = self.outputs.get_mut(at) else {
            return;
        };
        if output.is_gone() {
            HAS_CHANGED.store(true, Ordering::Release);
            return;
        }
        let name = output.name();
        let is_used = at == self.used;
        if is_used {
            self.end();
        }
        let now = time::ticks();
        self.faults.retain(|&then| time::ms_of(now - then) < FAULTS_WITHIN_MS);
        self.faults.push(now);
        if !fault.is_final && self.faults.len() <= MOST_FAULTS {
            log_warn!("Sound — {name}: {fault}; it begins again");
            if !is_used {
                self.direct();
            }
            return;
        }
        log_warn!("Sound — {name}: {fault}; it is not used any more");
        self.outputs.remove(at);
        if is_used {
            // None of them, until it is said below which.
            self.used = self.outputs.len();
        } else {
            self.used -= usize::from(at < self.used);
        }
        self.faults.clear();
        self.direct();
        self.say_if_none_is_left();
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
