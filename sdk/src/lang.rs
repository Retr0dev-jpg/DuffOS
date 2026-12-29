//! The language the user is spoken to in, and the texts in it.
//!
//! A program writes its texts in English, marked: `tr("Close")` for one that
//! is shown as it stands, `tf!("{name} is full.", name = ..)` for one with
//! values, `t!("Open")` for one in a table that is shown with `tr` later. The
//! crate [`duffos_lang`] says how. The translations are in files, and which
//! language is used is the user's to say:
//!
//! * `/System/Languages/it/common.txt` has the texts everybody shows, among
//!   them those of this crate;
//! * `/System/Languages/it/clock.txt` has those of the program whose id is
//!   `clock`;
//! * `languages/it.txt` in the folder of a program that is not of the system
//!   has more of them, or others: a program from a package brings its own.
//!
//! A program does nothing for it but mark its texts. The files are read when
//! it starts, and again when the user has chosen another language: a window
//! has everything drawn anew then, and whoever draws asks for each text at
//! that moment. In English no file is read at all.
//!
//! What goes to the log and to the tests stays English, and so does what a
//! program compares: names of files, commands, keys of the registry.

use alloc::string::String;
use core::sync::atomic::{AtomicPtr, Ordering};

use duffos_kcore::settings::Language;
use duffos_lang::Loaded;
pub use duffos_lang::{
    ENGLISH, Free, Locale, Moment, Name, Needed, Plain, Said, Say, Shown, Speaker, Word, english, files, locale, said, say, shown,
    t, tf, tr, tr_name,
};

use crate::{appearance, env, fs};

/// A file longer than this is none with texts, and is not read.
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// The id of this program, as [`crate::program!`] names it: null until the
/// program has started.
static PROGRAM: AtomicPtr<&'static str> = AtomicPtr::new(core::ptr::null_mut());

/// Tells the library the id of the program and has it speak the language of
/// the user. [`crate::program!`] calls this before the program begins.
#[doc(hidden)]
pub fn begin(program: &'static &'static str) {
    PROGRAM.store(core::ptr::from_ref(program).cast_mut(), Ordering::Release);
    appearance::refresh();
}

/// The id of this program, once it has started.
pub(crate) fn program() -> Option<&'static str> {
    // SAFETY: only `begin` stores something here: a reference that is good for
    // as long as the program runs, to something that never changes.
    unsafe { PROGRAM.load(Ordering::Acquire).as_ref() }.copied()
}

fn read(path: &str) -> Option<String> {
    let found = fs::metadata(path).ok()?;
    if found.is_folder || found.size > MAX_FILE_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Speaks this language from now on. For whoever has found that it is another
/// one than before: what is read is kept for good.
pub(crate) fn follow(language: Language) {
    let tag = language.tag();
    let mut with_texts = alloc::vec![files::path(tag, files::COMMON)];
    let own = program().into_iter().flat_map(|id| files::shared(id).into_iter().chain([id]));
    with_texts.extend(own.map(|id| files::path(tag, id)));
    if !env::is_system() {
        let folder = env::path().rsplit_once('/').map_or("", |(folder, _)| folder);
        with_texts.push(alloc::format!("{folder}/{}", files::own(tag)));
    }
    match if language == Language::ENGLISH { None } else { Loaded::read(tag, &with_texts, read) } {
        Some(loaded) => loaded.use_from_now_on(),
        // The system has said in its log that the language is not there.
        None => duffos_lang::set(None, &ENGLISH),
    }
}
