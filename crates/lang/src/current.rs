//! The language in use.
//!
//! There is one for the kernel and one for each program, and every text that
//! is shown asks for it. It changes while others read, so it is held as one
//! pointer to all of it: whoever draws just then may show one text in the
//! language before and the next in the new one, and is told to draw again. Of
//! two who set it at the same time one is the last, and it has the texts and
//! the dates of that one. Nothing is ever freed: a text that was handed out is
//! good for as long as the program runs, which is what makes `tr` return a
//! `&'static str`. The texts of a language are some ten KB, and whoever tries
//! another one leaves them behind.

use alloc::boxed::Box;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::catalogue::Catalogue;
use crate::locale::{ENGLISH, Locale};

/// A language that was set.
struct Language {
    /// The translations. `None` for English.
    texts: Option<&'static Catalogue>,
    /// How it writes dates and numbers.
    locale: &'static Locale,
}

/// The language in use, or null: English, as it is in the sources.
static LANGUAGE: AtomicPtr<Language> = AtomicPtr::new(ptr::null_mut());

/// The language that was set, if one was.
fn language() -> Option<&'static Language> {
    let pointer = LANGUAGE.load(Ordering::Acquire);
    // SAFETY: only `set` stores something here, and what it stores is null or
    // was leaked by it: it stays where it is and is never written to again.
    // The order of the load is that of the store, so what the pointer leads
    // to is seen as it was when it was handed over.
    unsafe { pointer.as_ref() }
}

/// From now on, texts come from `texts`, or are English without it, and dates
/// and numbers are written as `locale` says.
///
/// Both are kept for good, so a language that was read from files is leaked
/// (`Box::leak`). Whoever is told that a setting has changed therefore looks
/// first whether it was the language.
pub fn set(texts: Option<&'static Catalogue>, locale: &'static Locale) {
    let language = Box::leak(Box::new(Language { texts, locale }));
    LANGUAGE.store(ptr::from_mut(language), Ordering::Release);
}

/// The translations in use. `None` for English.
pub(crate) fn catalogue() -> Option<&'static Catalogue> {
    language()?.texts
}

/// How dates and numbers are written in the language in use.
pub fn locale() -> &'static Locale {
    language().map_or(&ENGLISH, |language| language.locale)
}
