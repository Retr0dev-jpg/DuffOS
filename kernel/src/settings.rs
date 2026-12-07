//! The settings of the system: what the kernel itself reads out of the
//! registry.
//!
//! The settings live in the registry, in the branch `system`
//! ([`crate::registry`]). This module is the kernel's view of the five
//! values it acts on: the desktop, the taskbar and the boot code ask
//! [`get`] and never look a key up themselves. The view is built again
//! after every change to the branch, whoever made it (the Settings program,
//! a command at the prompt, a file that was changed by hand before the
//! start), and the desktop is told when it differs from the one before.
//!
//! Which keys those are and how their values are read is in
//! `duffos_registry::system`, which the Settings program uses as well: it
//! is a program like any other, and changes a setting by writing to the
//! registry.
//!
//! A value the kernel cannot use (a colour that does not exist, a text
//! where yes or no belongs) stays in the registry as it is; the log says
//! so, and the value that holds when nothing is set is in use. The size of
//! the screen is the one setting that only counts at the next start: see
//! [`crate::boot::stored_screen_size`].

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_registry::system;
pub use duffos_registry::system::{SCREEN_SIZE_IN_FILE, Settings};

use crate::gui::desktop;
use crate::klog::log_warn;
use crate::registry;
use crate::sync::{Mutex, SpinLock};

static CURRENT: SpinLock<Settings> = SpinLock::new("settings", Settings::DEFAULT);
/// What the log was last told about values that cannot be used, so that it
/// is told once and not after every change.
static TOLD: Mutex<String> = Mutex::new("settings-told", String::new());

/// The settings as they are now.
pub fn get() -> Settings {
    *CURRENT.lock()
}

/// Builds the view again from what the registry holds. Called by the
/// registry service after it was read and after every change to the
/// system's branch.
pub fn refresh() {
    let (settings, unusable) = system::read(|key| registry::read(key).ok().flatten());
    let changed = {
        let mut current = CURRENT.lock();
        let changed = *current != settings;
        *current = settings;
        changed
    };
    let unusable = unusable.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
    {
        let mut told = TOLD.lock();
        if *told != unusable {
            if !unusable.is_empty() {
                log_warn!("Settings — {unusable}; what holds when nothing is set is in use instead");
            }
            *told = unusable;
        }
    }
    if changed {
        desktop::settings_changed();
    }
}
