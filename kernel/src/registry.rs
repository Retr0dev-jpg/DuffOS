//! The registry service: the settings of the system and of the programs, in
//! memory and on the disk.
//!
//! What a key is, what it can hold and how a branch is written as text is
//! decided in the `duffos-registry` crate, which knows nothing about the
//! kernel and is tested on the build machine. This module keeps the one
//! registry of the running system and connects it to the volume:
//!
//! * [`load`] reads every branch from its file under [`FOLDER`] once the
//!   file system is there. Before that it clears what a change that was cut
//!   short has left behind, and takes over the settings file of DuffOS 0.3
//!   if the volume has one and no registry yet.
//! * [`write`] and [`remove`] change a value. The change counts at once;
//!   then the text of the branch is written beside its file and takes the
//!   file's place in one step, so that the file is whole at every moment, and
//!   the volume is synced, so that a power cut does not take the change back.
//!   An error from the disk leaves the change in use and says so.
//! * Whoever depends on a value asks [`read`] for it, or waits for a change
//!   with [`wait_for_change`]. The kernel's own view of the system's branch
//!   is [`crate::settings`], which is told after every change to it.
//!
//! A branch that holds nothing has no file, and a volume on which nothing
//! was ever set has no folder for the registry.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};
use core::sync::atomic::{AtomicUsize, Ordering};

use duffos_fs::{FsError, Metadata, WriteMode};
use duffos_registry::{self as model, Change, Entry, Error, KeyError, Registry, Value, Who, key, old_settings};

use crate::klog::{MAX_LINE, log_ok, log_warn};
use crate::room::{self, NoMemory};
use crate::sync::Mutex;
use crate::util::FixedString;
use crate::{apps, fs, settings, task, time};

/// The folder for what belongs to the system itself.
const SYSTEM_FOLDER: &str = "/System";
/// The folder the registry is kept in.
pub const FOLDER: &str = "/System/Registry";
/// The file of the system's own branch. The firmware reads it at boot, for
/// the size of the screen: see [`crate::boot::stored_settings`].
pub const SYSTEM_FILE: &str = "/System/Registry/system.txt";
/// The settings file of DuffOS 0.3. A volume has it until a system with a
/// registry has started from it once.
pub const OLD_SETTINGS_FILE: &str = "/System/settings.txt";
/// The ending of the text of a branch while it is written beside its file.
const UNFINISHED_ENDING: &str = ".new";
/// How long a wait for a change goes on before it looks again whether it is
/// still wanted, in milliseconds.
const WAIT_STEP_MS: u64 = 20;
/// The time limit that is none.
pub const FOREVER: u64 = duffos_abi::FOREVER;

static REGISTRY: Mutex<Registry> = Mutex::new("registry", Registry::new());
/// Held while the text of a branch goes to the disk, so that of two changes
/// to one branch the later one is written last.
static WRITING: Mutex<()> = Mutex::new("registry-file", ());
/// The branches whose last change is not on the disk.
static UNSAVED: Mutex<Vec<String>> = Mutex::new("registry-unsaved", Vec::new());
/// Counts the changes since boot.
static CHANGES: AtomicUsize = AtomicUsize::new(0);

/// The file a branch is stored in.
fn file_of(branch: &str) -> String {
    format!("{FOLDER}/{}", key::file_of_branch(branch))
}

/// Where the text of a branch is written before it takes the place of the
/// file.
fn unfinished_of(branch: &str) -> String {
    format!("{FOLDER}/{branch}{UNFINISHED_ENDING}")
}

fn found(path: &str) -> Result<Option<Metadata>, FsError> {
    match fs::metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(FsError::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Why a file of the registry was not read.
enum Unread {
    Disk(FsError),
    /// The file has this many bytes, which is more than the registry reads.
    TooLarge(u64),
}

impl From<FsError> for Unread {
    fn from(error: FsError) -> Self {
        Unread::Disk(error)
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unread::Disk(error) => write!(f, "{error}"),
            Unread::TooLarge(bytes) => write!(
                f,
                "it has {} KiB, and a file of the registry has {} KiB at most",
                bytes.div_ceil(1024),
                model::MAX_FILE_BYTES / 1024
            ),
        }
    }
}

/// Reads a file of the registry whole. `Ok(None)` if there is none.
fn read_text(path: &str) -> Result<Option<String>, Unread> {
    let Some(found) = found(path)? else {
        return Ok(None);
    };
    if found.is_dir {
        return Err(Unread::Disk(FsError::IsAFolder));
    }
    if found.size > model::MAX_FILE_BYTES as u64 {
        return Err(Unread::TooLarge(found.size));
    }
    let mut bytes = room::zeros(found.size as usize).map_err(FsError::from)?;
    let mut length = 0;
    while length < bytes.len() {
        match fs::read_at(path, length as u64, &mut bytes[length..])? {
            0 => break,
            count => length += count,
        }
    }
    bytes.truncate(length);
    // Bytes that are not text say nothing; the lines around them do.
    Ok(Some(room::text_of(bytes).map_err(FsError::from)?))
}

fn make_folder(path: &str) -> Result<(), FsError> {
    match found(path)? {
        Some(found) if found.is_dir => Ok(()),
        Some(_) => Err(FsError::NotAFolder),
        None => fs::create_dir(path),
    }
}

fn remove_if_there(path: &str) -> Result<(), FsError> {
    match fs::remove(path) {
        Ok(()) | Err(FsError::NotFound) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Writes the text of a branch to the disk as the registry holds it now.
fn save(branch: &str) -> Result<(), FsError> {
    let _writing = WRITING.lock();
    let (text, values) = {
        let registry = REGISTRY.lock();
        (room::text(|text| registry.write_branch(branch, text))?, registry.count_in(branch))
    };
    let path = file_of(branch);
    if values == 0 {
        remove_if_there(&path)?;
        return fs::sync();
    }
    make_folder(SYSTEM_FOLDER)?;
    make_folder(FOLDER)?;
    if branch.starts_with(key::APPS) {
        make_folder(&format!("{FOLDER}/{}", key::APPS))?;
    }
    // Beside the file first, whole; then in its place. Whenever the power
    // goes there is the old text, or the new one, or both.
    let unfinished = unfinished_of(branch);
    fs::write(&unfinished, text.as_bytes(), WriteMode::Replace)?;
    fs::replace(&unfinished, &path)?;
    fs::sync()
}

/// After a change to `branch`: counts it, writes the branch, says what
/// happened, and tells those in the kernel who follow the branch. `what`
/// names the change for the log.
fn changed(branch: &str, what: &str) -> Result<(), FsError> {
    CHANGES.fetch_add(1, Ordering::Relaxed);
    let stored = save(branch);
    let path = file_of(branch);
    {
        let mut unsaved = UNSAVED.lock();
        unsaved.retain(|other| other != branch);
        if stored.is_err() {
            unsaved.push(String::from(branch));
        }
    }
    // What a program keeps for itself may change often, and is nothing the
    // log of the system has to tell.
    let of_the_system = !branch.starts_with(key::APPS);
    match &stored {
        Ok(()) if of_the_system => log_ok!("Changed registry ({what}; saved to {path})"),
        Ok(()) => {}
        Err(error) => log_warn!("Registry — {what} is in use, but {path} cannot be written ({error})"),
    }
    if branch == key::SYSTEM {
        settings::refresh();
        // The programs of the Menu are named in the same branch.
        apps::registry_changed();
        // So are the settings of the network.
        crate::net::settings_changed();
        crate::audio::settings_changed();
    }
    stored
}

/// What became of a change.
pub struct Written {
    pub change: Change,
    /// Whether the change is on the disk. It is in use either way; an
    /// error says that it is gone at the next start.
    pub stored: Result<(), FsError>,
}

/// The value at `key`.
pub fn read(key: &str) -> Result<Option<Value>, KeyError> {
    Ok(REGISTRY.lock().get(key)?.map(|entry| entry.value.clone()))
}

/// Everything at or below a key, in the order of the keys. `None` if there is no memory for
/// it.
pub fn list(key: &str) -> Option<Vec<Entry>> {
    let registry = REGISTRY.lock();
    let found = registry.list(key).ok()?;
    let mut list = room::list(found.clone().count()).ok()?;
    list.extend(found.cloned());
    Some(list)
}

/// Everything at or below `prefix` as a text, with a line for each value.
pub fn lines(prefix: &str) -> Result<Result<String, NoMemory>, KeyError> {
    let registry = REGISTRY.lock();
    let mut found = registry.list(prefix)?;
    Ok(room::text(|text| found.try_for_each(|entry| writeln!(text, "{} = {}", entry.key, entry.value))))
}

/// Stores `value` at `key` for `who`.
pub fn write(key: &str, value: Value, who: Who<'_>) -> Result<Written, Error> {
    let key = key::normalize(key)?;
    key::place(&key)?;
    if !model::may_write(&key, who) {
        return Err(Error::NotAllowed);
    }
    let mut what = FixedString::<MAX_LINE>::new();
    // What is too long for a line of the log is left out.
    let _ = write!(what, "{key} = {value}");
    let (change, branch) = REGISTRY.lock().set(&key, value)?;
    let stored = match change {
        Change::Unchanged => Ok(()),
        Change::Added | Change::Replaced => changed(&branch, what.as_str()),
    };
    Ok(Written { change, stored })
}

/// Stores values that belong together, all in the branch of the system: they
/// come into use and go to the disk as one change, and no power cut leaves one
/// of them without the others. `what` names the change for the log.
pub fn write_together(values: &[(&str, Value)]) -> Result<(), Error> {
    let mut what = FixedString::<MAX_LINE>::new();
    for (index, (key, value)) in values.iter().enumerate() {
        let _ = write!(what, "{}{key} = {value}", if index == 0 { "" } else { ", " });
    }
    let mut new = false;
    {
        let mut registry = REGISTRY.lock();
        for (key, value) in values {
            let (change, _) = registry.set(key, value.clone())?;
            new |= change != Change::Unchanged;
        }
    }
    if new {
        // What cannot be written to the disk is in use all the same, and the log
        // has said so.
        let _ = changed(key::SYSTEM, what.as_str());
    }
    Ok(())
}

/// Takes the value at `key` away for `who`. `Ok(None)` if there was none;
/// otherwise whether the change is on the disk.
pub fn remove(key: &str, who: Who<'_>) -> Result<Option<Result<(), FsError>>, Error> {
    let key = key::normalize(key)?;
    key::place(&key)?;
    if !model::may_write(&key, who) {
        return Err(Error::NotAllowed);
    }
    let removed = REGISTRY.lock().remove(&key)?;
    Ok(removed.map(|branch| changed(&branch, &format!("{key} removed"))))
}

/// Why a wait for a change ended without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoChange {
    TimedOut,
    /// `stop` said that the wait is no longer wanted.
    Stopped,
}

/// Waits until something at or below `prefix` has changed after the change
/// with the count `since`, for `timeout_ms` at most ([`FOREVER`]: without a
/// limit), or until `stop` says that the wait is no longer wanted. Returns
/// the count to wait from the next time.
///
/// Whoever wants to follow a part of the registry asks once with `since`
/// zero and no time: the answer is the count to go on from, or
/// [`NoChange::TimedOut`] if nothing there has changed since the start, in
/// which case zero stays the count. Then it reads the values, and then it
/// waits; a change in between is not lost that way.
pub fn wait_for_change(prefix: &str, since: u64, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Result<u64, NoChange>, KeyError> {
    let prefix = key::normalize_prefix(prefix)?;
    let started = time::ticks();
    let ticks = timeout_ms.div_ceil(time::MS_PER_TICK);
    loop {
        {
            let registry = REGISTRY.lock();
            if registry.changed_since(&prefix, since) {
                return Ok(Ok(registry.generation()));
            }
        }
        if stop() {
            return Ok(Err(NoChange::Stopped));
        }
        if timeout_ms != FOREVER && time::ticks().saturating_sub(started) >= ticks {
            return Ok(Err(NoChange::TimedOut));
        }
        task::wait_timeout(WAIT_STEP_MS);
    }
}

/// Deals with the texts that changes which were cut short have left beside
/// the files of the registry, in one folder of it. `inside` is the path of
/// the folder below [`FOLDER`], with a `/` at its end, or nothing.
fn clear_unfinished(inside: &str) {
    let folder = format!("{FOLDER}/{inside}");
    let Ok(entries) = fs::list(folder.trim_end_matches('/')) else {
        return;
    };
    for entry in entries.iter().filter(|entry| !entry.is_dir) {
        let cut = entry.name.len().saturating_sub(UNFINISHED_ENDING.len());
        let (name, ending) = (entry.name.get(..cut).unwrap_or(""), entry.name.get(cut..).unwrap_or(""));
        if name.is_empty() || !ending.eq_ignore_ascii_case(UNFINISHED_ENDING) {
            continue;
        }
        let unfinished = format!("{folder}{}", entry.name);
        let file = format!("{folder}{name}{}", key::FILE_ENDING);
        // The file it was to replace is still there: the old text counts,
        // because nobody knows how far the new one got.
        let whole = match found(&file) {
            Ok(Some(_)) => false,
            Ok(None) => matches!(read_text(&unfinished), Ok(Some(text)) if model::is_complete(&text)),
            Err(_) => continue,
        };
        if whole {
            match fs::rename(&unfinished, &file) {
                Ok(()) => log_warn!(
                    "Registry — a change to {file} was cut short after its text was written; the text is in its place now"
                ),
                Err(error) => log_warn!("Registry — {unfinished} cannot take the place of {file} ({error})"),
            }
        } else {
            match fs::remove(&unfinished) {
                Ok(()) => log_warn!(
                    "Registry — a change to {file} was cut short; what it left behind ({unfinished}) is removed, and the registry is as it was before the change"
                ),
                Err(error) => log_warn!("Registry — {unfinished} is left over from a change and cannot be removed ({error})"),
            }
        }
    }
}

/// Takes the settings of DuffOS 0.3 over into the registry, if the volume
/// has that file and no file of the system's branch.
fn take_over_old_settings() {
    if !matches!(found(SYSTEM_FILE), Ok(None)) {
        return;
    }
    let text = match read_text(OLD_SETTINGS_FILE) {
        Ok(Some(text)) => text,
        Ok(None) => return,
        Err(error) => {
            log_warn!("Registry — {OLD_SETTINGS_FILE} of an earlier DuffOS cannot be read ({error}); it stays as it is");
            return;
        }
    };
    let taken = old_settings::read(&text);
    let mut values = 0;
    {
        let mut registry = REGISTRY.lock();
        for (key, value) in taken.values {
            if matches!(registry.set(key, value), Ok((Change::Added, _))) {
                values += 1;
            }
        }
    }
    if values == 0 {
        log_warn!("Registry — {OLD_SETTINGS_FILE} of an earlier DuffOS says nothing that can be taken over; it stays as it is");
        return;
    }
    let passed_over = match taken.ignored {
        0 => String::new(),
        1 => String::from("; 1 line that says nothing was passed over"),
        ignored => format!("; {ignored} lines that say nothing were passed over"),
    };
    let values_word = if values == 1 { "value" } else { "values" };
    match save(key::SYSTEM) {
        Ok(()) => match fs::remove(OLD_SETTINGS_FILE) {
            Ok(()) => log_ok!(
                "Took over the settings of DuffOS 0.3 ({OLD_SETTINGS_FILE}: {values} {values_word} are in {SYSTEM_FILE} now{passed_over}; the old file is removed)"
            ),
            Err(error) => log_warn!(
                "Registry — the settings of DuffOS 0.3 are in {SYSTEM_FILE} now ({values} {values_word}{passed_over}), but {OLD_SETTINGS_FILE} cannot be removed ({error})"
            ),
        },
        Err(error) => log_warn!(
            "Registry — the settings of DuffOS 0.3 in {OLD_SETTINGS_FILE} are in use ({values} {values_word}{passed_over}), but {SYSTEM_FILE} cannot be written ({error}); the old file stays"
        ),
    }
}

/// Reads one branch from its file. Returns the lines that were passed
/// over, or `None` if the branch has no file.
fn load_branch(branch: &str) -> Option<usize> {
    let path = file_of(branch);
    match read_text(&path) {
        Ok(Some(text)) => Some(REGISTRY.lock().load_branch(branch, &text).ignored),
        Ok(None) => None,
        Err(error) => {
            log_warn!("Registry — {path} cannot be read ({error}); what it holds is not in use");
            None
        }
    }
}

/// Reads the registry from the volume. Called once at boot, after the file
/// system service has started; without a file system nothing is stored, and
/// everybody gets the values that hold when nothing is set.
pub fn load() {
    if let Err(error) = found(SYSTEM_FOLDER) {
        log_warn!("Registry — {FOLDER} cannot be read ({error}); nothing is stored, and the defaults are in use");
        settings::refresh();
        return;
    }
    let apps = format!("{}/", key::APPS);
    clear_unfinished("");
    clear_unfinished(&apps);
    take_over_old_settings();

    let mut ignored = 0;
    for branch in [key::SYSTEM, key::TYPES] {
        ignored += load_branch(branch).unwrap_or(0);
    }
    if let Ok(entries) = fs::list(&format!("{FOLDER}/{}", key::APPS)) {
        for entry in entries.iter().filter(|entry| !entry.is_dir) {
            if let Some(branch) = key::branch_of_file(&format!("{apps}{}", entry.name)) {
                ignored += load_branch(&branch).unwrap_or(0);
            }
        }
    }

    let (branches, values) = {
        let registry = REGISTRY.lock();
        (registry.branches().len(), registry.len())
    };
    if values == 0 && ignored == 0 {
        log_ok!("Started registry (nothing is stored yet; the defaults are in use)");
    } else {
        let passed_over = match ignored {
            0 => String::new(),
            1 => String::from("; 1 line that says nothing was passed over"),
            ignored => format!("; {ignored} lines that say nothing were passed over"),
        };
        log_ok!(
            "Started registry ({FOLDER}: {branches} {}, {values} {}{passed_over})",
            if branches == 1 { "branch" } else { "branches" },
            if values == 1 { "value" } else { "values" }
        );
    }
    settings::refresh();
}

/// For the shutdown log: says what the service did while the system ran.
pub fn stop() {
    let changes = CHANGES.load(Ordering::Relaxed);
    let changed = match changes {
        0 => String::from("nothing was changed since boot"),
        1 => String::from("1 change since boot"),
        _ => format!("{changes} changes since boot"),
    };
    let unsaved = UNSAVED.lock();
    if unsaved.is_empty() {
        log_ok!("Stopped registry ({changed})");
    } else {
        log_warn!(
            "Stopped registry — {changed}, and what changed in {} is not on the disk",
            unsaved.join(", ")
        );
    }
}
