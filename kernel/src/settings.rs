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
//! the screen and the number of processors only count at the next start: see
//! [`crate::boot::stored_settings`]. In safe mode nothing that was chosen about the look
//! of things counts, whenever it is chosen.
//!
//! The layout of the keyboard can be changed with a key as well
//! ([`change_layout`]), and the next letter that is typed is one of the new
//! layout. The registry, which waits for the disk, follows ([`keep_layout`]).
//!
//! It is the same with the sound, which is changed in the taskbar and with keys
//! ([`change_sound`]): it is louder at once, and the registry is told once when the user
//! has found what he was looking for ([`keep_sound`]).

use alloc::string::String;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_abi::Appearance;
use duffos_boot::settings::StartSettings;
use duffos_kcore::keyboard::layout::{self, Choice, Layout, Others};
use duffos_registry::Value;
use duffos_registry::system::{self, KEYBOARD_LAYOUT, OTHER_LAYOUTS, Sound, Theme, other_layouts, security};
pub use duffos_registry::system::{PowerAction, SCREEN_SIZE_IN_FILE, Settings};

use crate::acpi::devices;
use crate::audio;
use crate::gui::desktop;
use crate::klog::{log_ok, log_warn};
use crate::room::{self, Joined};
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskId};
use crate::{bluetooth, boot, bootfile, economy, registry, time, touchpad};

/// How long nobody has to change the sound before the registry is told.
const SOUND_RESTS_MS: u64 = 500;

struct View {
    /// What the registry says.
    settings: Settings,
    /// How often what the settings say about the look of things changed.
    looks: u32,
    /// The layouts of the keyboard after a change with a key, until the registry
    /// has them. They count before what the settings say.
    layouts: Option<Choice>,
    /// The same for the sound, and when it was changed last.
    sound: Option<(Sound, u64)>,
    /// What of it is on its way to the registry.
    sound_on_its_way: Option<Sound>,
    /// Nobody can say yet what was chosen: the registry is on a disk that is locked.
    is_early: bool,
}

impl View {
    fn sound(&self) -> Sound {
        self.sound.map_or(self.settings.sound, |(sound, _)| sound)
    }
}

static CURRENT: SpinLock<View> = SpinLock::new(
    "settings",
    View {
        settings: Settings::DEFAULT,
        looks: 0,
        layouts: None,
        sound: None,
        sound_on_its_way: None,
        is_early: false,
    },
);
/// What the log was last told about values that cannot be used, so that it
/// is told once and not after every change. Whoever builds the view again
/// holds this lock meanwhile.
static TOLD: Mutex<String> = Mutex::new("settings-told", String::new());

/// After how many minutes without a key or the mouse the screen locks; 0 for never.
static LOCK_AFTER: AtomicU32 = AtomicU32::new(0);

/// After how many minutes in which nobody has touched the keyboard or the mouse the screen is
/// to be locked, if somebody is signed in who has a password; 0 for never.
pub fn lock_after_minutes() -> u32 {
    LOCK_AFTER.load(Ordering::Relaxed)
}

/// The settings as they are now.
pub fn get() -> Settings {
    let current = CURRENT.lock();
    Settings { sound: current.sound(), ..current.settings }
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

/// The layout that the keyboards have, and those to change to.
pub fn layouts() -> Choice {
    let current = CURRENT.lock();
    current.layouts.unwrap_or(current.settings.keyboard)
}

/// Has `layout` hold until the registry can be read, for what is asked before. The start knows
/// of this one and not of the others, so there are all of them to change to, one after the
/// other.
pub fn before_the_volume(layout: &'static Layout) {
    let mut current = CURRENT.lock();
    current.is_early = true;
    current.settings.keyboard = Choice { layout, others: Others::NONE };
    layout::use_layout(layout);
}

/// Gives the keyboards the next of the layouts that the user has chosen, from
/// the next key on. Returns whether there is one.
pub fn change_layout() -> bool {
    {
        let mut current = CURRENT.lock();
        if current.is_early {
            let next = layout::after(current.settings.keyboard.layout);
            current.settings.keyboard.layout = next;
            layout::use_layout(next);
            return true;
        }
        let Some(next) = current.layouts.unwrap_or(current.settings.keyboard).changed_over() else {
            return false;
        };
        current.layouts = Some(next);
        layout::use_layout(next.layout);
    }
    task::wake(TaskId::KERNEL);
    true
}

/// Writes the layouts down after a change with a key. For the kernel's own task,
/// which may wait for the disk.
///
/// In safe mode it does nothing: there is a layout to change to that the user has not
/// chosen, and it is not to be in the registry afterwards.
pub fn keep_layout() {
    if boot::safe_mode() {
        return;
    }
    // Another change may come while this one is written.
    while let Some(choice) = { CURRENT.lock().layouts } {
        let values = [
            (KEYBOARD_LAYOUT, Value::from(choice.layout.id)),
            (OTHER_LAYOUTS, other_layouts(&choice.others)),
        ];
        let written = registry::write_together(&values);
        {
            let mut current = CURRENT.lock();
            if current.layouts == Some(choice) {
                current.layouts = None;
                layout::use_layout(current.settings.keyboard.layout);
            }
        }
        if let Err(error) = written {
            log_warn!("Settings — the layout of the keyboard cannot be kept: {error}");
            // It is the one again that the registry has.
            desktop::signs_changed();
        }
    }
}

/// Changes how loud it is, or where the sound goes. It is so at once, and every sign and
/// panel says it. Returns whether anything is different now.
pub fn change_sound(change: impl FnOnce(&mut Sound)) -> bool {
    {
        let mut current = CURRENT.lock();
        let before = current.sound();
        let mut sound = before;
        change(&mut sound);
        if sound == before {
            return false;
        }
        current.sound = Some((sound, time::uptime_ms()));
    }
    audio::settings_changed();
    desktop::signs_changed();
    task::wake(TaskId::KERNEL);
    true
}

/// Writes down what [`change_sound`] has changed, once it has been left alone for a moment,
/// or `at_once`. For the kernel's own task, which may wait for the disk. Returns in how many
/// milliseconds it wants to be called again.
pub fn keep_sound(at_once: bool) -> Option<u64> {
    let (before, sound) = {
        let mut current = CURRENT.lock();
        let (sound, changed) = current.sound?;
        let rest = (changed + SOUND_RESTS_MS).saturating_sub(time::uptime_ms());
        if rest > 0 && !at_once {
            return Some(rest);
        }
        current.sound_on_its_way = Some(sound);
        (current.settings.sound, sound)
    };
    let written = registry::write_together(&system::sound_changes(before, sound));
    let is_over = {
        let mut current = CURRENT.lock();
        current.sound_on_its_way = None;
        // It may have been changed again meanwhile. That has its own time.
        let is_over = current.sound.is_some_and(|(last, _)| last == sound);
        if is_over {
            current.sound = None;
        }
        is_over
    };
    if let Err(error) = written {
        log_warn!("Settings — how loud it is cannot be kept: {error}");
        // It is what the registry has again.
        audio::settings_changed();
        desktop::signs_changed();
    }
    (!is_over).then_some(SOUND_RESTS_MS)
}

/// Builds the view again from what the registry holds. Called by the
/// registry service after it was read and after every change to the
/// system's branch and to what the user has set for himself.
pub fn refresh() {
    // From the first value read to the view that is made of them: of two
    // changes at the same time, the view with the older values could else be
    // the one that stays.
    let mut told = TOLD.lock();
    let (mut settings, unusable) = system::read(|key| registry::read(key).ok().flatten());
    LOCK_AFTER.store(security::lock_after(registry::read(security::LOCK_AFTER).ok().flatten().as_ref()), Ordering::Relaxed);
    // What was chosen, whatever counts of it in safe mode; and for the computer, for nobody
    // is signed in when the next start asks.
    let of_the_computer = |key: &str| if system::common(key).is_some() { None } else { registry::read(key).ok().flatten() };
    bootfile::settings_are(StartSettings::of(&system::read(of_the_computer).0));
    if boot::safe_mode() {
        settings = settings.in_safe_mode();
    }
    touchpad::prefer(&settings.touchpad);
    let layout = settings.keyboard.layout;
    let (changed, other_layout) = {
        let mut current = CURRENT.lock();
        let changed = current.settings != settings;
        let other_layout = current.settings.keyboard.layout != layout;
        if look_of(&current.settings, 0) != look_of(&settings, 0) {
            current.looks = current.looks.wrapping_add(1);
        }
        if boot::safe_mode() && current.settings.keyboard != settings.keyboard {
            // What was changed with a key is not in the registry, and another choice counts now.
            current.layouts = None;
        }
        if current.settings.sound != settings.sound
            && current.sound_on_its_way != Some(settings.sound)
            && let Some((sound, changed)) = current.sound
        {
            // Settings has another volume now, or somebody at the prompt: that is the last word
            // on what they have changed. The rest of what is not written down yet still holds.
            current.sound = Some((sound.joined(current.settings.sound, settings.sound), changed));
        }
        current.settings = settings;
        current.is_early = false;
        if current.layouts.is_none() {
            layout::use_layout(layout);
        }
        (changed, other_layout)
    };
    if other_layout {
        log_ok!("Set keyboard layout ({})", layout.name);
    }
    // Without memory for the text it is the same as before.
    if let Ok(unusable) = room::text(|text| write!(text, "{}", Joined("; ", || unusable.iter())))
        && *told != unusable
    {
        if !unusable.is_empty() {
            log_warn!("Settings — {unusable}; what holds when nothing is set is in use instead");
        }
        *told = unusable;
    }
    drop(told);
    if changed {
        desktop::settings_changed();
        devices::settings_changed();
        economy::settings_changed();
        audio::settings_changed();
        bluetooth::settings_changed();
    }
}
