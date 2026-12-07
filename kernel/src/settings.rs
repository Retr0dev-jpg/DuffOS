//! The settings service: what the user has set, in memory and on the disk.
//!
//! The settings are read once, when the file system is mounted, and written
//! whenever one of them changes. Everything that depends on a setting asks
//! [`get`] for it; the desktop is told when something changes and draws
//! itself again. The size of the screen is the one setting that only counts
//! at the next start: see [`crate::boot::stored_screen_size`].
//!
//! The file is only made when a setting is first changed, so a volume the
//! user never changed anything on has no settings file and no folder for
//! it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_fs::{FsError, WriteMode};
use duffos_kcore::settings::{self, AUTOMATIC};
pub use duffos_kcore::settings::Settings;

use crate::fs;
use crate::gui::desktop;
use crate::klog::{log_ok, log_warn};
use crate::sync::SpinLock;

/// The folder for what belongs to the system itself.
pub const FOLDER: &str = "/System";
/// The file the settings are kept in.
pub const PATH: &str = "/System/settings.txt";
/// A settings file that is larger than this is not one.
const MAX_BYTES: u64 = 2048;

static CURRENT: SpinLock<Settings> = SpinLock::new("settings", Settings::DEFAULT);
/// Counts the changes since boot.
static CHANGES: AtomicUsize = AtomicUsize::new(0);
/// The last change could not be written to the disk.
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// The settings as they are now.
pub fn get() -> Settings {
    *CURRENT.lock()
}

fn read_file() -> Result<Option<settings::Parsed>, FsError> {
    let found = match fs::metadata(PATH) {
        Ok(found) => found,
        Err(FsError::NotFound) => return Ok(None),
        Err(error) => return Err(error),
    };
    if found.is_dir {
        return Err(FsError::IsAFolder);
    }
    if found.size > MAX_BYTES {
        return Err(FsError::FileTooLarge);
    }
    let mut bytes = alloc::vec![0u8; found.size as usize];
    let length = fs::read_at(PATH, 0, &mut bytes)?;
    // A file that is not text says nothing.
    Ok(Some(settings::parse(core::str::from_utf8(&bytes[..length]).unwrap_or(""))))
}

/// Reads the stored settings. Called once at boot, after the file system
/// service has started; without a file system the defaults stay in use.
pub fn load() {
    match read_file() {
        Ok(Some(parsed)) => {
            *CURRENT.lock() = parsed.settings;
            let values = if parsed.understood == 1 { "value" } else { "values" };
            if parsed.ignored == 0 {
                log_ok!("Started settings service ({PATH}, {} {values})", parsed.understood);
            } else {
                let passed_over =
                    if parsed.ignored == 1 { "line that says nothing was" } else { "lines that say nothing were" };
                log_ok!(
                    "Started settings service ({PATH}, {} {values}; {} {passed_over} passed over)",
                    parsed.understood,
                    parsed.ignored
                );
            }
        }
        Ok(None) => log_ok!("Started settings service (nothing is stored yet; the defaults are in use)"),
        Err(error) => log_warn!("Settings — {PATH} cannot be read ({error}); the defaults are in use"),
    }
}

/// Names what differs between two sets of settings, as the file would.
fn difference(before: &Settings, after: &Settings) -> String {
    let yes_no = |flag: bool| if flag { "yes" } else { "no" };
    let mut parts: Vec<String> = Vec::new();
    if before.screen != after.screen {
        parts.push(match after.screen {
            Some(size) => format!("screen size = {size}"),
            None => format!("screen size = {AUTOMATIC}"),
        });
    }
    if before.group_windows != after.group_windows {
        parts.push(format!("group windows = {}", yes_no(after.group_windows)));
    }
    if before.show_date != after.show_date {
        parts.push(format!("date on taskbar = {}", yes_no(after.show_date)));
    }
    if before.desktop_icons != after.desktop_icons {
        parts.push(format!("desktop icons = {}", yes_no(after.desktop_icons)));
    }
    if before.backdrop != after.backdrop {
        parts.push(format!("desktop colour = {}", after.backdrop.name()));
    }
    parts.join(", ")
}

fn save(settings: &Settings) -> Result<(), FsError> {
    match fs::metadata(FOLDER) {
        Ok(found) if found.is_dir => {}
        Ok(_) => return Err(FsError::NotAFolder),
        Err(FsError::NotFound) => fs::create_dir(FOLDER)?,
        Err(error) => return Err(error),
    }
    let mut text = String::new();
    // Writing into a string does not fail.
    let _ = settings.write(&mut text);
    fs::write(PATH, text.as_bytes(), WriteMode::Replace)
}

/// Changes the settings. The change counts at once, the desktop is told,
/// and the settings are written to the disk; an error says that the last
/// part did not work, so the change is gone at the next start.
pub fn change(apply: impl FnOnce(&mut Settings)) -> Result<(), FsError> {
    let (before, after) = {
        let mut current = CURRENT.lock();
        let before = *current;
        apply(&mut current);
        (before, *current)
    };
    if before == after {
        return Ok(());
    }
    CHANGES.fetch_add(1, Ordering::Relaxed);
    desktop::settings_changed();
    let what = difference(&before, &after);
    let result = save(&after);
    match &result {
        Ok(()) => {
            UNSAVED.store(false, Ordering::Release);
            log_ok!("Changed settings ({what}; saved to {PATH})");
        }
        Err(error) => {
            UNSAVED.store(true, Ordering::Release);
            log_warn!("Settings — {what} is in use, but {PATH} cannot be written ({error})");
        }
    }
    result
}

/// For the shutdown log: says what the service did while the system ran.
pub fn stop() {
    let changes = CHANGES.load(Ordering::Relaxed);
    let changed = match changes {
        0 => String::from("nothing was changed since boot"),
        1 => String::from("1 change since boot"),
        _ => format!("{changes} changes since boot"),
    };
    if UNSAVED.load(Ordering::Acquire) {
        log_warn!("Stopped settings service — {changed}, and the last one is not on the disk");
    } else {
        log_ok!("Stopped settings service ({changed})");
    }
}
