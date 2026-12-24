//! The brightness of the screen.
//!
//! The user changes it with a key, in the settings or with a command, and it is what the
//! registry says from then on (`system/power/brightness`), at the next start as well. As
//! long as nobody has chosen anything it stays as the firmware has made it.

use alloc::string::{String, ToString};
use core::sync::atomic::{AtomicU8, Ordering};

use duffos_aml::{Brightness, Error, Machine, NodeId, Value};
use duffos_registry::system::BRIGHTNESS;
use duffos_registry::{Value as Setting, Who};

use super::KernelHost;
use crate::acpi::interpreter::{Firmware, ask};
use crate::klog::{log_ok, log_warn};
use crate::{registry, settings, task, time};

/// So often a screen is told to be as bright as somebody wants it before it is clear that it
/// does not do so, and how long it has for it each time.
const ATTEMPTS: u8 = 2;
const EFFECT_MS: u64 = 50;
/// How long the brightness has to stay as it is before it is written down: whoever changes
/// it presses the key more than once.
const SETTLE_MS: u64 = 1_000;

/// The brightness that the user has chosen and the registry does not have yet, in per cent.
static TO_KEEP: AtomicU8 = AtomicU8::new(NOTHING);
const NOTHING: u8 = u8::MAX;

pub(super) struct Screen {
    device: NodeId,
    path: String,
    levels: Brightness,
    /// Where it is, if anybody knows.
    level: Option<u32>,
    /// Where it is to be.
    wanted: Option<u32>,
    /// What the registry has said last.
    setting: Option<u8>,
    /// When the brightness is to be written down.
    keep_ms: Option<u64>,
}

/// Asks a screen where it is. `None` if it cannot say so.
fn level(machine: &mut Machine, host: &mut KernelHost, screen: NodeId) -> Option<u32> {
    let level = machine.evaluate_at(host, screen, "_BQC", &[]).ok()??;
    u32::try_from(level.integer()?).ok()
}

impl Screen {
    /// What the tables say about the brightness of `device`. `None` if it cannot be changed.
    pub fn find(machine: &mut Machine, host: &mut KernelHost, device: NodeId) -> Option<Self> {
        let levels = machine.brightness(host, device).ok()??;
        let level = level(machine, host, device).filter(|level| levels.levels().contains(level));
        let path = machine.path(device).to_string();
        Some(Self { device, path, levels, level, wanted: None, setting: None, keep_ms: None })
    }

    pub fn log(&self) {
        let count = self.levels.levels().len();
        match self.percent() {
            Some(percent) => log_ok!("Found the brightness of the screen ({}: {count} levels; at {percent} %)", self.path),
            None => log_ok!("Found the brightness of the screen ({}: {count} levels)", self.path),
        }
    }

    pub fn percent(&self) -> Option<u8> {
        self.level.map(|level| self.levels.percent(level))
    }

    /// The user wants it at so many per cent of the brightest.
    pub fn choose(&mut self, percent: u8) {
        self.want(self.levels.nearest(percent));
    }

    /// The user wants it so many levels brighter, or darker.
    pub fn step(&mut self, steps: i32) {
        for _ in 0..steps.unsigned_abs().min(self.levels.levels().len() as u32) {
            self.want(self.levels.next(self.now(), steps > 0));
        }
    }

    /// The one key that some have: the next level, and the darkest behind the brightest.
    pub fn cycle(&mut self) {
        let next = self.levels.next(self.now(), true);
        let darkest = self.levels.levels().first().copied();
        self.want(if next == self.now() { darkest.unwrap_or(next) } else { next });
    }

    /// Where it is, or will be in a moment. One that does not say so is as bright as it can
    /// be.
    fn now(&self) -> u32 {
        self.wanted.or(self.level).unwrap_or(self.levels.nearest(100))
    }

    fn want(&mut self, level: u32) {
        self.wanted = Some(level);
        self.keep_ms = Some(time::uptime_ms() + SETTLE_MS);
    }

    /// Does what the user wants. Returns `false` if the screen does not follow.
    pub fn look(&mut self) -> bool {
        if let Some(wanted) = self.wanted.take() {
            if self.level != Some(wanted) && !self.set(wanted) {
                return false;
            }
            TO_KEEP.store(self.levels.percent(wanted), Ordering::Release);
        }
        if self.keep_ms.is_some_and(|due| due <= time::uptime_ms()) {
            self.keep_ms = None;
            keep_brightness();
            // What the registry says now is nothing new, whether or not it could be written.
            self.setting = settings::get().brightness;
        }
        true
    }

    pub fn due_ms(&self) -> Option<u64> {
        self.keep_ms
    }

    /// The registry says how bright it is to be. Returns `false` if the screen does not
    /// follow.
    pub fn follow(&mut self, setting: Option<u8>) -> bool {
        if core::mem::replace(&mut self.setting, setting) == setting {
            return true;
        }
        let level = setting.map(|percent| self.levels.nearest(percent));
        level.is_none_or(|level| self.level == Some(level) || self.set(level))
    }

    /// Tells the screen to be at `level`, and looks whether it is.
    fn set(&mut self, level: u32) -> bool {
        let device = self.device;
        let mut attempts = 0;
        let fault = loop {
            let asked = ask(move |Firmware { machine, host, .. }| set_level(machine, host, device, level));
            let fault = match asked {
                Some(Ok(now)) if now.is_none_or(|now| now == level) => {
                    self.level = Some(level);
                    return true;
                }
                Some(Ok(now)) => alloc::format!("it was told to be at level {level} and is at {}", now.unwrap_or(level)),
                Some(Err(error)) => error.to_string(),
                None => String::from("nobody answers"),
            };
            attempts += 1;
            if attempts == ATTEMPTS {
                break fault;
            }
        };
        log_warn!("The brightness of the screen — {fault}; it is not offered any more");
        false
    }
}

/// Tells a screen to be at a level, and asks it afterwards where it is.
fn set_level(machine: &mut Machine, host: &mut KernelHost, screen: NodeId, wanted: u32) -> Result<Option<u32>, Error> {
    machine.evaluate_at(host, screen, "_BCM", &[Value::Integer(wanted.into())])?;
    let now = level(machine, host, screen);
    if now.is_none_or(|now| now == wanted) {
        return Ok(now);
    }
    task::sleep_ms(EFFECT_MS);
    Ok(level(machine, host, screen))
}

/// Writes the brightness down that the user has chosen, if the registry does not have it yet.
/// The task `power` does so a moment after the last change, and the shutdown before it closes
/// the registry.
pub fn keep_brightness() {
    let percent = TO_KEEP.swap(NOTHING, Ordering::AcqRel);
    if percent == NOTHING {
        return;
    }
    // What cannot be written to the disk is in use all the same, and is in the log by then.
    if let Err(error) = registry::write(BRIGHTNESS, Setting::Number(percent.into()), Who::System) {
        log_warn!("The brightness of the screen — it cannot be kept: {error}");
    }
}
