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
//! * [`put_back`] has the settings be those of a new system again, and keeps the files as
//!   they were in a folder of their own.
//! * Whoever depends on a value asks [`read`] for it, or waits for a change
//!   with [`wait_for_change`]. The kernel's own view of the system's branch, and of
//!   what the user has set otherwise, is [`crate::settings`], which is told after every
//!   change to them.
//!
//! # Whose values
//!
//! Some branches are the computer's, and some belong to whoever uses it
//! ([`key::is_personal`]). On a computer without accounts all of them are in the one
//! folder. Each user has a folder of his own for the others, and they are in the
//! registry only while he is signed in: [`load_user`] reads them, [`unload_user`] forgets
//! them. While somebody becomes the first user, or the last one goes, the files move
//! ([`while_moving`]) and the values stay what they are.
//!
//! Who may read and change what is not looked at here: the calls of programs ask
//! [`crate::rights`] first.
//!
//! A branch that holds nothing has no file, and a volume on which nothing
//! was ever set has no folder for the registry.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};
use core::sync::atomic::{AtomicUsize, Ordering};

use duffos_fs::{FsError, Listing, Metadata, WriteMode};
use duffos_guard::firewall::{shown_in_log, tells_where};
use duffos_kcore::keyboard::layout::{Choice, Layout};
use duffos_registry::system::KEYBOARD_LAYOUT;
use duffos_registry::{self as model, Change, Entry, Error, KeyError, Registry, Value, key, old_settings, reset, system};
use zeroize::Zeroize;

use crate::klog::{MAX_LINE, log_ok, log_warn};
use crate::room::{self, NoMemory};
use crate::sync::Mutex;
use crate::user::telling::{self, About};
use crate::util::FixedString;
use crate::{apps, fs, settings, task, time, users};

/// The folder for what belongs to the system itself.
const SYSTEM_FOLDER: &str = "/System";
/// The folder the registry is kept in.
pub const FOLDER: &str = "/System/Registry";
/// The file of the system's own branch. The firmware reads it at boot where there
/// is no copy of what the start has to know: see [`crate::boot::stored_settings`].
pub const SYSTEM_FILE: &str = "/System/Registry/system.txt";
/// The settings file of DuffOS 0.3. A volume has it until a system with a
/// registry has started from it once.
pub const OLD_SETTINGS_FILE: &str = "/System/settings.txt";
/// What the folder is called that gets the files of settings that were put back, beside
/// them. The second time it has a number.
const OLD_FOLDER: &str = "old";
/// The ending of the text of a branch while it is written beside its file.
const UNFINISHED_ENDING: &str = ".new";
/// How long a wait for a change goes on before it looks again whether it is
/// still wanted, in milliseconds.
const WAIT_STEP_MS: u64 = 20;
/// The time limit that is none.
pub const FOREVER: u64 = duffos_abi::FOREVER;

static REGISTRY: Mutex<Registry> = Mutex::new("registry", Registry::new());
/// Where the branches are of whoever uses the computer. Held while the text of a branch goes
/// to the disk, so that of two changes to one branch the later one is written last.
static WRITING: Mutex<Whose> = Mutex::new("registry-file", Whose::Everybody);
/// The branches whose last change is not on the disk.
static UNSAVED: Mutex<Vec<String>> = Mutex::new("registry-unsaved", Vec::new());
/// Counts the changes since boot.
static CHANGES: AtomicUsize = AtomicUsize::new(0);

/// Whose the personal branches are that the registry has.
pub enum Whose {
    /// Of everybody: there are no accounts, and they are beside the others.
    Everybody,
    /// Of nobody: there are users, and none is signed in. There is no place for them.
    Nobody,
    /// Of a user, who has them in this folder.
    User(String),
}

impl Whose {
    /// The folder with the file of a branch.
    fn folder_of(&self, branch: &str) -> Option<&str> {
        match self {
            Whose::User(folder) if key::is_personal(branch) => Some(folder),
            Whose::Nobody if key::is_personal(branch) => None,
            _ => Some(FOLDER),
        }
    }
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

/// Writes the text of a branch to the disk as the registry holds it now. `path` is told
/// which file that is.
fn save(branch: &str, path: &mut String) -> Result<(), FsError> {
    save_for(&WRITING.lock(), branch, path)
}

fn save_for(whose: &Whose, branch: &str, path: &mut String) -> Result<(), FsError> {
    let folder = whose.folder_of(branch).ok_or(FsError::NotFound)?;
    *path = format!("{folder}/{}", key::file_of_branch(branch));
    let (mut text, values) = {
        let registry = REGISTRY.lock();
        // In one piece, for it is wiped below if there are keys in it.
        (room::text_in_one_piece(|text| registry.write_branch(branch, text))?, registry.count_in(branch))
    };
    if values == 0 {
        remove_if_there(path)?;
        return fs::sync(path);
    }
    // That of a user is there from the moment in which he was made one.
    if folder == FOLDER {
        make_folder(SYSTEM_FOLDER)?;
        make_folder(FOLDER)?;
    }
    if branch.starts_with(key::APPS) {
        make_folder(&format!("{folder}/{}", key::APPS))?;
    }
    // Beside the file first, whole; then in its place. Whenever the power
    // goes there is the old text, or the new one, or both.
    let unfinished = format!("{folder}/{branch}{UNFINISHED_ENDING}");
    let written = fs::write(&unfinished, text.as_bytes(), WriteMode::Replace);
    if branch == key::SECRET {
        text.zeroize();
    }
    written?;
    fs::replace(&unfinished, path)?;
    fs::sync(path)
}

/// After a change to `branch`: counts it, writes the branch, says what
/// happened, and tells those in the kernel who follow the branch. `what`
/// names the change for the log.
fn changed(branch: &str, what: &str) -> Result<(), FsError> {
    CHANGES.fetch_add(1, Ordering::Relaxed);
    if [key::SYSTEM, key::USER].contains(&branch) {
        // What was said about the programs and the network is in both. The disk can take its time, and whom the user has
        // forbidden something is not to go on until then.
        crate::net::firewall::rules_changed();
    }
    let mut path = String::new();
    let stored = save(branch, &mut path);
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
        // Every program can change what it keeps for itself, however full the disk is.
        Err(error) => telling::caller_tells(About::Files, || {
            log_warn!("Registry — {what} is in use, but {path} cannot be written ({error})");
        }),
    }
    if [key::SYSTEM, key::USER].contains(&branch) {
        settings::refresh();
    }
    if branch == key::SYSTEM {
        // The programs of the Menu are named in the same branch.
        apps::registry_changed();
        // So are the settings of the network.
        crate::net::settings_changed();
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

/// Everything at or below `prefix` that whoever asks `may_read`, as a text with a line for each value.
pub fn lines(prefix: &str, may_read: &dyn Fn(&str) -> bool) -> Result<Result<String, NoMemory>, KeyError> {
    let registry = REGISTRY.lock();
    let mut found = registry.list(prefix)?.filter(|entry| may_read(&entry.key));
    Ok(room::text(|text| found.try_for_each(|entry| writeln!(text, "{} = {}", entry.key, entry.value))))
}

/// Adds to a line of the log that `value` was stored at `key`, a normalized one. The log is there
/// for whoever sits before the computer: what a user has set, what is secret, and where programs go on the
/// network is not told in it. What is too long for a line is left out.
fn tell(line: &mut FixedString<MAX_LINE>, key: &str, value: &Value) {
    let _ = match key::place(key) {
        Ok((branch, _)) if [key::USER, key::SECRET].contains(&branch.as_str()) || tells_where(key) => line.write_str(shown_in_log(key)),
        _ => write!(line, "{key} = {value}"),
    };
}

/// Stores `value` at `key`.
pub fn write(key: &str, value: Value) -> Result<Written, Error> {
    let key = key::normalize(key)?;
    let mut what = FixedString::<MAX_LINE>::new();
    tell(&mut what, &key, &value);
    let (change, branch) = REGISTRY.lock().set(&key, value)?;
    let stored = match change {
        Change::Unchanged => Ok(()),
        Change::Added | Change::Replaced => changed(&branch, what.as_str()),
    };
    Ok(Written { change, stored })
}

/// Stores settings that belong together, by their keys for the whole computer: as those of
/// the user, if there is one ([`key_to_write`]), else as those of the computer. They come
/// into use and go to the disk as one change, and no power cut leaves one of them without
/// the others.
pub fn write_together(values: &[(&str, Value)]) -> Result<(), Error> {
    let mut what = FixedString::<MAX_LINE>::new();
    let mut new = None;
    for (key, value) in values {
        let key = key_to_write(key);
        if !what.as_str().is_empty() {
            let _ = what.write_str(", ");
        }
        tell(&mut what, &key, value);
        let (change, branch) = REGISTRY.lock().set(&key, value.clone())?;
        if change != Change::Unchanged {
            new = Some(branch);
        }
    }
    if let Some(branch) = new {
        // What cannot be written to the disk is in use all the same, and the log
        // has said so.
        let _ = changed(&branch, what.as_str());
    }
    Ok(())
}

/// Stores values that belong together, all of them in one branch, and takes others out of it, as one
/// change that the log calls `what`. An error says that there is no room for all of them; then everything is
/// as it was.
pub fn replace_together(values: Vec<(String, Value)>, gone: &[String], what: &str) -> Result<(), Error> {
    let branch = REGISTRY.lock().set_together(values, gone)?;
    if let Some(branch) = branch {
        // As above: what does not get to the disk is in use, and the log says so.
        let _ = changed(&branch, what);
    }
    Ok(())
}

/// How many changes there were, also of what was read from the disk. While it stays the same,
/// every value does.
pub fn generation() -> u64 {
    REGISTRY.lock().generation()
}

/// Where a setting is to be written that has this key for the whole computer: to what the
/// user has for himself, if somebody is signed in and it is a matter of taste.
pub fn key_to_write(key: &str) -> String {
    let is_of_a_user = matches!(*WRITING.lock(), Whose::User(_));
    system::personal(key).filter(|_| is_of_a_user).unwrap_or_else(|| String::from(key))
}

/// Takes the value at `key` away. `Ok(None)` if there was none; otherwise whether the
/// change is on the disk.
pub fn remove(key: &str) -> Result<Option<Result<(), FsError>>, Error> {
    let key = key::normalize(key)?;
    let removed = REGISTRY.lock().remove(&key)?;
    Ok(removed.map(|branch| changed(&branch, &format!("{} removed", shown_in_log(&key)))))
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
/// the files of the registry, in this folder.
fn clear_unfinished(folder: &str) {
    let Ok(entries) = fs::list(folder) else {
        return;
    };
    for entry in entries.iter().filter(|entry| !entry.is_dir) {
        let cut = entry.name.len().saturating_sub(UNFINISHED_ENDING.len());
        let (name, ending) = (entry.name.get(..cut).unwrap_or(""), entry.name.get(cut..).unwrap_or(""));
        if name.is_empty() || !ending.eq_ignore_ascii_case(UNFINISHED_ENDING) {
            continue;
        }
        let unfinished = format!("{folder}/{}", entry.name);
        let file = format!("{folder}/{name}{}", key::FILE_ENDING);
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
    match save(key::SYSTEM, &mut String::new()) {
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

/// Reads one branch from its file in this folder. Returns how many lines were passed over,
/// which are none if the branch has no file, or `None` if the file cannot be read.
fn load_branch(folder: &str, branch: &str) -> Option<usize> {
    let path = format!("{folder}/{}", key::file_of_branch(branch));
    match read_text(&path) {
        Ok(Some(mut text)) => {
            let ignored = REGISTRY.lock().load_branch(branch, &text).ignored;
            if branch == key::SECRET {
                text.zeroize();
            }
            Some(ignored)
        }
        Ok(None) => Some(0),
        Err(error) => {
            log_warn!("Registry — {path} cannot be read ({error}); what it holds is not in use");
            None
        }
    }
}

/// Reads the branches of whoever uses the computer from this folder. Returns how many lines
/// were passed over.
fn load_personal(folder: &str) -> usize {
    let mut ignored = [key::TYPES, key::USER].iter().filter_map(|branch| load_branch(folder, branch)).sum();
    let programs = format!("{folder}/{}", key::APPS);
    let found = match fs::list_readable(&programs) {
        Ok(Listing { entries, missing }) => {
            if let Some(why) = missing {
                log_warn!("Registry — {programs}: settings of programs may be missing ({why})");
            }
            entries
        }
        Err(_) => Vec::new(),
    };
    for entry in found {
        let branch = key::branch_of_file(&format!("{}/{}", key::APPS, entry.name));
        if let Some(branch) = branch.filter(|_| !entry.is_dir) {
            ignored += load_branch(folder, &branch).unwrap_or(0);
        }
    }
    ignored
}

/// What the registry holds now, in words for the log.
fn contents(folder: &str, ignored: usize) -> String {
    let (branches, values) = {
        let registry = REGISTRY.lock();
        (registry.branches().len(), registry.len())
    };
    let passed_over = match ignored {
        0 => String::new(),
        1 => String::from("; 1 line that says nothing was passed over"),
        ignored => format!("; {ignored} lines that say nothing were passed over"),
    };
    format!(
        "{folder}: {branches} {}, {values} {}{passed_over}",
        if branches == 1 { "branch" } else { "branches" },
        if values == 1 { "value" } else { "values" }
    )
}

/// Reads the registry from the volume. Called once at boot, after the file
/// system service has started; without a file system nothing is stored, and
/// everybody gets the values that hold when nothing is set, but for the layout of the
/// keyboard: `layout` is the one the start knows of, and somebody has to type what puts
/// things right. On a computer with accounts those of a user are read when he signs in.
/// Returns whether what is in use is what the system's branch holds on the volume.
pub fn load(layout: &'static Layout) -> bool {
    if let Err(error) = found(SYSTEM_FOLDER) {
        log_warn!("Registry — {FOLDER} cannot be read ({error}); nothing is stored, and the defaults are in use");
        if layout != Choice::DEFAULT.layout {
            // It is a value like any other, and the key for it is one.
            let _ = REGISTRY.lock().set(KEYBOARD_LAYOUT, Value::from(layout.id));
        }
        settings::refresh();
        return false;
    }
    clear_unfinished(FOLDER);
    take_over_old_settings();
    let system = load_branch(FOLDER, key::SYSTEM);
    let mut ignored = system.unwrap_or(0) + load_branch(FOLDER, key::SECRET).unwrap_or(0);
    if users::has_accounts() {
        *WRITING.lock() = Whose::Nobody;
    } else {
        clear_unfinished(&format!("{FOLDER}/{}", key::APPS));
        ignored += load_personal(FOLDER);
    }
    if REGISTRY.lock().is_empty() && ignored == 0 {
        log_ok!("Started registry (nothing is stored yet; the defaults are in use)");
    } else {
        log_ok!("Started registry ({})", contents(FOLDER, ignored));
    }
    if !users::has_accounts() {
        settle();
    }
    settings::refresh();
    system.is_some()
}

/// Reads what is in the registry for a user, who has it in `folder`. He signs in.
pub fn load_user(folder: &str) {
    clear_unfinished(folder);
    clear_unfinished(&format!("{folder}/{}", key::APPS));
    let ignored = {
        let mut whose = WRITING.lock();
        // Something that was still at work when the one before him signed out may have written
        // to a branch after it was forgotten.
        forget_personal();
        *whose = Whose::User(String::from(folder));
        load_personal(folder)
    };
    log_ok!("Read the settings of the user ({})", contents(folder, ignored));
    settings::refresh();
}

/// Takes the branches of whoever uses the computer out of the registry. For whoever holds
/// [`WRITING`].
fn forget_personal() {
    let branches = REGISTRY.lock().branches();
    for branch in branches.iter().filter(|branch| key::is_personal(branch)) {
        REGISTRY.lock().remove_branch(branch);
    }
    UNSAVED.lock().retain(|branch| !key::is_personal(branch));
}

/// Forgets what the registry has of a user. He has signed out.
pub fn unload_user() {
    {
        let mut whose = WRITING.lock();
        save_what_is_not(&whose);
        forget_personal();
        *whose = Whose::Nobody;
    }
    settings::refresh();
}

/// Lets `f` move the files of the personal branches, with nobody who writes one meanwhile. It
/// is told whose they are, and says whose they are afterwards. The values stay as they are.
pub fn while_moving<T>(f: impl FnOnce(Whose) -> (T, Whose)) -> T {
    let mut whose = WRITING.lock();
    save_what_is_not(&whose);
    let before = core::mem::replace(&mut *whose, Whose::Nobody);
    let (result, after) = f(before);
    *whose = after;
    result
}

/// Tries once more to write the personal branches that could not be written.
fn save_what_is_not(whose: &Whose) {
    let unsaved = UNSAVED.lock().clone();
    for branch in unsaved.iter().filter(|branch| key::is_personal(branch)) {
        if save_for(whose, branch, &mut String::new()).is_ok() {
            UNSAVED.lock().retain(|other| other != branch);
        }
    }
}

/// Without accounts there is one user, and what he has set is what holds for the computer. So
/// what the last user had for himself becomes that: programs look for the settings there, and
/// a value for nobody would hide what they change.
pub fn settle() {
    let of_the_user = list(key::USER).unwrap_or_default();
    let mut settled = false;
    for Entry { key, value } in of_the_user {
        if let Some(common) = system::common(&key) {
            let mut registry = REGISTRY.lock();
            if registry.set(&common, value).is_ok() && registry.remove(&key).is_ok() {
                settled = true;
            }
        }
    }
    if settled {
        // First where they are to be, then where they were.
        for branch in [key::SYSTEM, key::USER] {
            let _ = changed(branch, "the settings of the last user are those of the computer now");
        }
    }
}

/// Puts the settings back to what a new system has: those of the computer, and those of
/// whoever uses it. What stays all the same is in [`reset`]. Nothing is deleted: the files
/// as they were go into a folder beside them, also one that nobody can read. Returns these
/// folders.
///
/// Each branch by itself changes in one step, whenever the power goes: its new text is
/// written beside the file, the file goes away, and the text takes its place, which the
/// next start does if this one could not ([`clear_unfinished`]). The branch of the system
/// comes first, for that is the one a start hangs on.
pub fn put_back() -> Result<Vec<String>, FsError> {
    let mut olds = Vec::new();
    let result = {
        let whose = WRITING.lock();
        let mut old = None;
        let result = put_branch_back(FOLDER, key::SYSTEM, &mut old).and_then(|()| {
            let Some(own) = whose.folder_of(key::USER) else {
                return Ok(());
            };
            // Without accounts these files are beside that of the system, and what they were
            // goes into the same folder.
            if own != FOLDER {
                olds.extend(old.take());
            }
            for branch in [key::TYPES, key::USER] {
                put_branch_back(own, branch, &mut old)?;
            }
            let entries = match fs::list(&format!("{own}/{}", key::APPS)) {
                Err(FsError::NotFound | FsError::NotAFolder) => Vec::new(),
                // What a disk does not say is not that there is nothing.
                entries => entries?,
            };
            let files = entries.iter().filter(|entry| !entry.is_dir);
            files
                .filter_map(|entry| key::branch_of_file(&format!("{}/{}", key::APPS, entry.name)))
                .try_for_each(|branch| put_branch_back(own, &branch, &mut old))
        });
        olds.extend(old);
        result
    };
    CHANGES.fetch_add(1, Ordering::Relaxed);
    match &result {
        Ok(()) if olds.is_empty() => log_ok!("Put the settings back (none were stored)"),
        Ok(()) => log_ok!("Put the settings back (the files as they were are in {})", olds.join(" and ")),
        Err(error) => log_warn!("Registry — not all settings were put back ({error}); those that were are in {}", olds.join(" and ")),
    }
    // Whatever was done is in use.
    settings::refresh();
    apps::registry_changed();
    crate::net::settings_changed();
    crate::net::firewall::rules_changed();
    result.map(|()| olds)
}

/// Moves the file of one branch away and has what stays of it take its place. `old`: the
/// folder that has got those before it, in the same folder. It is made for the first one.
fn put_branch_back(folder: &str, branch: &str, old: &mut Option<String>) -> Result<(), FsError> {
    let file = key::file_of_branch(branch);
    let path = format!("{folder}/{file}");
    let kept = reset::kept_of(&REGISTRY.lock(), branch);
    if found(&path)?.is_some() {
        let old = match old {
            Some(old) => old,
            None => old.insert(new_old_folder(folder)?),
        };
        if branch.starts_with(key::APPS) {
            make_folder(&format!("{old}/{}", key::APPS))?;
        }
        let unfinished = format!("{folder}/{branch}{UNFINISHED_ENDING}");
        if let Some(text) = &kept {
            let written = fs::write(&unfinished, text.as_bytes(), WriteMode::Replace);
            users::changed(written.and_then(|()| fs::sync(&unfinished)), format_args!("wrote {unfinished}"))?;
        }
        let moved = fs::rename(&path, &format!("{old}/{file}"));
        // From here on the next start finds the new text where the power goes now.
        users::changed(moved.and_then(|()| fs::sync(&path)), format_args!("moved {path}"))?;
        if kept.is_some() {
            let put = fs::rename(&unfinished, &path);
            users::changed(put.and_then(|()| fs::sync(&path)), format_args!("put {unfinished} in its place"))?;
        }
    }
    {
        // Not `kept`: a program can have been installed while the disk was written. Whoever
        // has written that to the registry waits for its file, and stores the branch then.
        let mut registry = REGISTRY.lock();
        let kept = reset::kept_of(&registry, branch);
        registry.load_branch(branch, kept.as_deref().unwrap_or_default());
    }
    UNSAVED.lock().retain(|other| other != branch);
    Ok(())
}

/// Makes the folder for files as they were: one that is not there yet, so that nothing of
/// an earlier time is written over. One that the power has left empty is taken again.
fn new_old_folder(folder: &str) -> Result<String, FsError> {
    let mut number = 1;
    loop {
        let old = match number {
            1 => format!("{folder}/{OLD_FOLDER}"),
            _ => format!("{folder}/{OLD_FOLDER} {number}"),
        };
        match fs::list(&old) {
            Ok(files) if files.is_empty() => return Ok(old),
            Ok(_) | Err(FsError::NotAFolder) => {}
            Err(FsError::NotFound) => return fs::create_dir(&old).map(|()| old),
            Err(error) => return Err(error),
        }
        number += 1;
    }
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
