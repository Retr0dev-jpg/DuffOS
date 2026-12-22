//! The settings of the system: what the kernel itself reads out of the
//! registry.
//!
//! The settings live in the registry, in the branch `system`
//! ([`crate::registry`]). This module is the kernel's view of the values it
//! acts on: the desktop, the taskbar and the boot code ask [`get`] and never
//! look a key up themselves. The view is built again after every change to
//! the branch, whoever made it (the Settings program, a command at the
//! prompt, a file that was changed by hand before the start), and the
//! desktop is told when it differs from the one before.
//!
//! Some of the values say how things are to look: how large, light or dark,
//! with which accent, in which language. Programs draw themselves, so these
//! are for them as much as for the desktop: [`appearance`] is what a program
//! is told when it asks, and the desktop tells the programs with a window
//! when to ask again.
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

use duffos_abi::Appearance;
use duffos_registry::system::{self, Theme};
pub use duffos_registry::system::{SCREEN_SIZE_IN_FILE, Settings};

use crate::gui::desktop;
use crate::klog::log_warn;
use crate::registry;
use crate::sync::{Mutex, SpinLock};

/// The view, and how often what it says about the look of things changed.
struct View {
    settings: Settings,
    looks: u32,
}

static CURRENT: SpinLock<View> = SpinLock::new(
    "settings",
    View {
        settings: Settings::DEFAULT,
        looks: 0,
    },
);
/// What the log was last told about values that cannot be used, so that it
/// is told once and not after every change. Whoever builds the view again
/// holds this lock meanwhile.
static TOLD: Mutex<String> = Mutex::new("settings-told", String::new());

/// The settings as they are now.
pub fn get() -> Settings {
    CURRENT.lock().settings
}

/// How things are to look, in the words of the contract with the programs.
/// `changes` in it is another number after every change of the rest.
pub fn appearance() -> Appearance {
    let current = CURRENT.lock();
    look_of(&current.settings, current.looks)
}

/// What the settings say about the look of things. Where the size of
/// everything is left to the system, it is 100 percent.
fn look_of(settings: &Settings, changes: u32) -> Appearance {
    Appearance {
        changes,
        scale: settings.scale.unwrap_or_default().quarters(),
        dark: (settings.theme == Theme::Dark) as u32,
        accent: settings.accent.place(),
        language: settings.language.to_bytes(),
    }
}

/// Builds the view again from what the registry holds. Called by the
/// registry service after it was read and after every change to the
/// system's branch.
pub fn refresh() {
    // From the first value read to the view that is made of them: of two
    // changes at the same time, the view with the older values could else be
    // the one that stays.
    let mut told = TOLD.lock();
    let (settings, unusable) = system::read(|key| registry::read(key).ok().flatten());
    let changed = {
        let mut current = CURRENT.lock();
        let changed = current.settings != settings;
        if look_of(&current.settings, 0) != look_of(&settings, 0) {
            current.looks = current.looks.wrapping_add(1);
        }
        current.settings = settings;
        changed
    };
    let unusable = unusable.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
    if *told != unusable {
        if !unusable.is_empty() {
            log_warn!("Settings — {unusable}; what holds when nothing is set is in use instead");
        }
        *told = unusable;
    }
    drop(told);
    if changed {
        desktop::settings_changed();
    }
}
