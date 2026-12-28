//! The language the desktop speaks: the texts of the files in
//! `/System/Languages`, for what the kernel shows to a person. The programs
//! read theirs themselves.
//!
//! Which language it is stands in the registry ([`settings`]). It is read
//! before the desktop starts, and by the kernel's own task whenever it has become
//! another one: the desktop itself goes on moving the pointer while a slow
//! disk is asked. A language that is not there is English, which needs no
//! file. The log is in English whatever is chosen.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_bootui::words;
use duffos_fs::{FileSystem, FsError};
use duffos_kcore::settings::Language;
use duffos_lang::{ENGLISH, Loaded, Locale, Moment, files};

use crate::gui::desktop;
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::Mutex;
use crate::{fs, room, settings};

/// A file longer than this is none with texts, and is not read.
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// What the clock shows, for a [`Locale`](duffos_lang::Locale) to write it.
pub fn moment() -> Moment {
    let clock = fs::clock();
    Moment {
        year: clock.year,
        month: clock.month,
        day: clock.day,
        hour: clock.hour,
        minute: clock.minute,
    }
}

/// What the clock shows, as a text.
pub fn date_and_time(locale: &Locale) -> String {
    let now = moment();
    format!("{}, {}", locale.date_long(&now), locale.time(&now))
}

/// Reads a language from the volume of the system before that is mounted, for the few
/// things that are said then ([`Loaded::tr`]). `None` for English, and for a volume that is
/// too damaged for it.
pub fn read_from(volume: &mut dyn FileSystem, language: Language) -> Option<Loaded> {
    if language == Language::ENGLISH {
        return None;
    }
    let read = |path: &str| {
        let size = volume.metadata(path).ok().map(|found| found.size).filter(|size| *size <= MAX_FILE_BYTES)?;
        let mut text = room::zeros(size as usize).ok()?;
        let length = volume.read_at(path, 0, &mut text).ok()?;
        text.truncate(length);
        String::from_utf8(text).ok()
    };
    Loaded::read(language.tag(), &[files::path(language.tag(), files::COMMON)], read)
}

/// The language that was chosen when the files were read last, whether they
/// were there or not. English is in use until then.
static READ: Mutex<Language> = Mutex::new("language", Language::ENGLISH);

fn read_file(path: &str) -> Option<String> {
    let trouble = match fs::metadata(path) {
        Ok(found) if found.size > MAX_FILE_BYTES => format!("it has more than {} KiB", MAX_FILE_BYTES / 1024),
        Ok(found) => match fs::read_first(path, found.size as usize).map(String::from_utf8) {
            Ok(Ok(text)) => return Some(text),
            Ok(Err(_)) => String::from("it is not text in UTF-8"),
            Err(error) => error.to_string(),
        },
        // Whoever has translated a part of the texts may leave out a file.
        Err(FsError::NotFound) => return None,
        Err(error) => error.to_string(),
    };
    log_warn!("Language — {path} is not used: {trouble}");
    None
}

/// Reads the files of a language and speaks it from now on. Returns what is
/// said of it in the log, in words.
fn speak(language: Language) -> String {
    let tag = language.tag();
    let with_texts = [files::path(tag, files::COMMON), files::path(tag, files::SYSTEM)];
    let english = || {
        duffos_lang::set(None, &ENGLISH);
        String::from("English")
    };
    if language == Language::ENGLISH {
        return english();
    }
    let Some(loaded) = Loaded::read(tag, &with_texts, read_file) else {
        log_warn!("Language — {}/{tag} is not there; English is used", files::FOLDER);
        return english();
    };
    for (path, line) in &loaded.bad {
        log_warn!("Language — {path}, {line}; the line is not used");
    }
    if loaded.bad_lines > loaded.bad.len() {
        log_warn!("Language — {} more lines are not used either", loaded.bad_lines - loaded.bad.len());
    }
    let words = format!("{}, {} texts for the desktop", loaded.name(), loaded.texts());
    loaded.use_from_now_on();
    words
}

/// Speaks this language from now on, for what is written on the disk before [`start`].
pub fn before_the_desktop(language: Language) {
    speak(language);
}

/// Speaks this language with the texts that the kernel carries, for a question that is asked
/// before the volume is there with all the others.
pub fn before_the_volume(language: Language) {
    if language == Language::ENGLISH {
        return;
    }
    let tag = language.tag();
    let read = |path: &str| words::carried(path).map(String::from);
    match Loaded::read(tag, &[files::path(tag, files::SYSTEM)], read) {
        Some(loaded) => loaded.use_from_now_on(),
        None => log_info!("Language — the kernel carries no texts for \"{tag}\"; English is used until the disk is open"),
    }
}

/// Speaks the language that is chosen: for the start, before anything is told to the
/// user.
pub fn start() {
    let language = settings::get().language;
    *READ.lock() = language;
    log_ok!("Started languages ({})", speak(language));
}

/// Speaks another language if another one is chosen than was read last, and has
/// the desktop show everything in it. For the kernel's own task.
pub fn refresh() {
    let language = settings::get().language;
    if core::mem::replace(&mut *READ.lock(), language) == language {
        return;
    }
    log_ok!("Changed the language of the desktop ({})", speak(language));
    desktop::language_changed();
    desktop::signs_changed();
}

/// Goes back to English, for the shutdown: the desktop is gone, and what is on
/// the screen from now on is the log.
pub fn stop() {
    duffos_lang::set(None, &ENGLISH);
    log_ok!("Stopped languages");
}
