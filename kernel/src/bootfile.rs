//! The copy of the few settings that the next start has to know before it can read the
//! registry: `\DUFFOS\SETTINGS.TXT` on the partition the computer starts from.
//!
//! What is in it and why there is one is in [`duffos_boot::settings`]. The firmware reads
//! it for the kernel ([`boot::stored_settings`]) and for the boot manager. It is written
//! here: a moment after one of these settings has changed in the registry
//! ([`settings_are`]), and at the start if it says something else than the registry
//! ([`start`]), because the power went in between, because another version of the system
//! has run, or because nobody has written it yet. The registry has the word in any case.
//!
//! The partition may be in use by a program, the one that installs DuffOS for one; then
//! it is tried again after a while. If it cannot be written the user is told once,
//! since the next start goes by what was there before.
//!
//! A system that was started from a live medium writes nothing: its registry is gone
//! with the next start as well.

use duffos_boot::settings::StartSettings;
use duffos_boot::volume;
use duffos_desk::notices::Kind;
use duffos_lang::{shown, tf, tr};

use crate::boot::{self, StartCopy};
use crate::esp::{self, NoEsp};
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_info, log_ok, log_warn};
use crate::start::Handoff;
use crate::sync::SpinLock;
use crate::task::{self, TaskId};
use crate::{fs, time};

/// How long after a change it is written: somebody who tries two layouts of the keyboard
/// in turn does not need the partition for each of them.
const DELAY_MS: u64 = 2_000;
/// How long a program that uses the partition is waited for before it is tried again.
const AGAIN_MS: u64 = 5_000;

struct Copy {
    /// What the registry says, as of the last change.
    wanted: StartSettings,
    /// What the copy says. `None` if nobody can use what is there.
    there: Option<StartSettings>,
    /// Whether this system keeps a copy, which is known once the registry was read.
    is_kept: bool,
    /// When it is to be written.
    due_ms: Option<u64>,
    /// The user knows that it cannot be written.
    is_told: bool,
}

static COPY: SpinLock<Option<Copy>> = SpinLock::new("start-settings", None);

impl Copy {
    /// Has it written after a while if it says something else than the registry.
    fn look(&mut self) {
        let is_right = !self.is_kept || self.there == Some(self.wanted);
        self.due_ms = (!is_right).then(|| time::uptime_ms() + DELAY_MS);
    }
}

/// Takes what the registry says from now on. For [`crate::settings`], whoever has made
/// the change; nothing is written before the kernel's own task comes to it.
pub fn settings_are(wanted: StartSettings) {
    {
        let mut copy = COPY.lock();
        match copy.as_mut() {
            Some(copy) if copy.wanted == wanted => return,
            Some(copy) => {
                copy.wanted = wanted;
                copy.look();
            }
            // The first time: the registry was just read, and `start` follows.
            None => *copy = Some(Copy { wanted, there: None, is_kept: false, due_ms: None, is_told: false }),
        }
    }
    task::wake(TaskId::KERNEL);
}

/// Holds the copy that this start was made with against the registry, once that was read.
/// `is_known`: whether the settings in it could be read.
pub fn start(handoff: &Handoff, is_known: bool) {
    if handoff.live_image.is_some() {
        log_info!("Settings for the start: a live medium does not keep any");
        return;
    }
    if !is_known {
        if fs::is_mounted() {
            log_info!("Settings for the start: they stay as they are, because the registry cannot be read");
        }
        return;
    }
    let there = match handoff.stored.copy {
        StartCopy::Read(settings) => Some(settings),
        // That says as much as one in which nothing is chosen.
        StartCopy::Missing => Some(StartSettings::default()),
        StartCopy::Unusable(_) | StartCopy::Unreadable(_) => None,
    };
    let (wanted, is_right) = {
        let mut copy = COPY.lock();
        let Some(copy) = copy.as_mut() else {
            return;
        };
        copy.there = there;
        copy.is_kept = true;
        copy.look();
        (copy.wanted, copy.due_ms.is_none())
    };
    if is_right {
        log_ok!("Settings for the start: as in the registry ({wanted})");
    } else if handoff.stored.settings == wanted {
        log_info!("Settings for the start: as in the registry ({wanted}); they are written to {}", boot::SETTINGS_NAME);
    } else {
        log_info!("Settings for the start: the registry has others ({wanted}); they count from the next start on");
    }
}

/// Writes the copy if it is time to. For the kernel's own task; the result is in how many
/// milliseconds it is to come again, if at all.
pub fn tick() -> Option<u64> {
    let left = COPY.lock().as_ref()?.due_ms?.saturating_sub(time::uptime_ms());
    if left > 0 {
        return Some(left);
    }
    write();
    // Another change may have come meanwhile, or a program uses the partition.
    COPY.lock().as_ref()?.due_ms.map(|due| due.saturating_sub(time::uptime_ms()))
}

/// Writes what is still to be written. For the shutdown, when the programs have ended and
/// the disks still run.
pub fn stop() {
    if COPY.lock().as_ref().is_some_and(|copy| copy.due_ms.is_some()) {
        write();
    }
}

fn write() {
    let Some(settings) = COPY.lock().as_ref().map(|copy| copy.wanted) else {
        return;
    };
    let written = esp::with_esp(|volume, place| volume::write_settings(volume, &settings).map(|()| place));
    let is_news = {
        let mut copy = COPY.lock();
        let Some(copy) = copy.as_mut() else {
            return;
        };
        match &written {
            Ok(_) => {
                copy.there = Some(settings);
                copy.look();
                false
            }
            Err(NoEsp::InUse) => {
                copy.due_ms = Some(time::uptime_ms() + AGAIN_MS);
                return;
            }
            Err(_) => {
                // The next change tries it again, and the next start.
                (copy.there, copy.due_ms) = (None, None);
                !core::mem::replace(&mut copy.is_told, true)
            }
        }
    };
    match written {
        Ok(place) => log_ok!("Wrote the settings for the start ({} on {place}: {settings})", boot::SETTINGS_NAME),
        Err(error) => {
            log_warn!("Settings for the start — {error}; the next start goes by those that were there before");
            if is_news {
                tell(&error);
            }
        }
    }
}

/// Tells the user what they would else find out at the next start.
fn tell(error: &NoEsp) {
    desktop::notify_as(Kind::Warning, Notification {
        title: tr("The next start does not know all settings"),
        text: &tf!(
            "The size of the screen, the language, the keyboard and the number of processors are read from the partition the \
             computer starts from, and it cannot be written: {error}.",
            error = shown(error)
        ),
    });
}
