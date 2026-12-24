//! The task that mixes, a step of 10 ms after the other, and hands the steps to the
//! device.

use alloc::boxed::Box;
use core::sync::atomic::Ordering;

use duffos_audio::mix::Gain;
use duffos_audio::mixer::{Mixer, STEP};
use duffos_audio::{RATE, level};

use super::output::{Nowhere, Output};
use super::stream::Copy;
use super::{HEARD, IS_RUNNING, SETTINGS_CHANGED, SIGNAL, STOPPING, is_dispensable};
use crate::settings;

/// How far ahead of what is heard it mixes: 30 ms. So long can the task be kept from
/// its work without anybody hearing it.
const AHEAD: u64 = 3 * STEP as u64;
/// So long after the last sound the device goes on, in frames: 5 seconds. It takes a
/// moment to begin again, and some loudspeakers click.
const LINGER: u64 = 5 * RATE as u64;
/// How often it looks while something plays, in milliseconds.
const LOOK_MS: u64 = 10;
/// How long it sleeps while nothing does. Whoever wants something wakes it.
const SLEEP_MS: u64 = 60_000;

struct Engine {
    output: Box<dyn Output>,
    is_running: bool,
    mixer: Mixer,
    streams: Copy,
    /// How loud everything is.
    level: Gain,
    /// How many frames have been mixed, how many when the device began, and how many
    /// of them are heard. This is the time that streams are told.
    mixed: u64,
    began: u64,
    heard: u64,
    /// Until when there is something to be heard.
    busy_until: u64,
}

/// The task.
pub(super) fn run() {
    let mut engine = Box::new(Engine {
        output: Box::new(Nowhere::new()),
        is_running: false,
        mixer: Mixer::new(),
        streams: Copy::new(),
        level: Gain::SILENT,
        mixed: 0,
        began: 0,
        heard: 0,
        busy_until: 0,
    });
    HEARD.store(0, Ordering::Release);
    engine.read_settings();
    while !STOPPING.load(Ordering::Acquire) {
        if SETTINGS_CHANGED.swap(false, Ordering::AcqRel) {
            engine.read_settings();
        }
        let was_running = engine.is_running;
        engine.look();
        match (engine.is_running, was_running) {
            (true, _) => SIGNAL.wait(LOOK_MS),
            // Whoever wrote something meanwhile did not know that it would stop.
            (false, true) => continue,
            (false, false) if is_dispensable() => return,
            (false, false) => SIGNAL.wait(SLEEP_MS),
        };
    }
    engine.end();
}

impl Engine {
    fn read_settings(&mut self) {
        let settings = settings::get();
        self.level = if settings.muted { Gain::SILENT } else { level::gain(settings.volume) };
    }

    /// Sees how far the device is and mixes what it needs next.
    fn look(&mut self) {
        self.streams.refresh();
        let is_busy = self.streams.streams.iter().any(|stream| stream.sound.lock().is_active());
        if is_busy {
            self.busy_until = self.mixed + STEP as u64;
            if !self.is_running {
                self.output.begin();
                self.is_running = true;
                self.began = self.mixed;
                IS_RUNNING.store(true, Ordering::SeqCst);
            }
        }
        if self.is_running {
            self.heard = self.began + self.output.played();
            // If the task was late, silence was heard in place of what comes now.
            self.mixed = self.mixed.max(self.heard);
            while self.mixed < self.heard + AHEAD {
                self.mix();
            }
        }
        HEARD.store(self.heard, Ordering::Release);
        self.streams.look_after();
        if self.is_running && self.heard >= self.busy_until + self.linger() {
            self.end();
        }
    }

    /// How long the device goes on when nothing plays any more. Without one, there is
    /// nothing that could click.
    fn linger(&self) -> u64 {
        if super::is_heard() { LINGER } else { AHEAD }
    }

    fn mix(&mut self) {
        for stream in &self.streams.streams {
            self.mixer.add(&mut stream.sound.lock(), self.mixed);
        }
        let frames = self.mixer.finish(self.level);
        self.output.put(self.mixed - self.began, frames);
        self.mixed += STEP as u64;
    }

    fn end(&mut self) {
        if self.is_running {
            self.output.end();
            self.is_running = false;
            IS_RUNNING.store(false, Ordering::SeqCst);
            // Nothing is left that could still be heard.
            self.heard = self.mixed;
            HEARD.store(self.heard, Ordering::Release);
        }
    }
}
