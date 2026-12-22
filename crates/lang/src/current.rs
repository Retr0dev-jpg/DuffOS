//! The language in use.
//!
//! There is one for the kernel and one for each program, and every text that
//! is shown asks for it. It changes while others read, so it is held as two
//! pointers that are changed whole: whoever draws just then may show one text
//! in the language before and the next in the new one, and is told to draw
//! again. Nothing is ever freed: a text that was handed out is good for as
//! long as the program runs, which is what makes `tr` return a `&'static
//! str`. The texts of a language are some ten KB, and whoever tries another
//! one leaves them behind.

use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::catalogue::Catalogue;
use crate::locale::{ENGLISH, Locale};

/// The translations, or null: English.
static TEXTS: AtomicPtr<Catalogue> = AtomicPtr::new(ptr::null_mut());
/// How the language writes dates and numbers, or null: as English does.
static LOCALE: AtomicPtr<Locale> = AtomicPtr::new(ptr::null_mut());

/// The reference that was stored in `place`, if one was.
fn stored<T: Sync>(place: &AtomicPtr<T>) -> Option<&'static T> {
    let pointer = place.load(Ordering::Acquire);
    // SAFETY: only `set` stores something here, and what it stores is null or
    // was a `&'static T`: it stays where it is and is never written to again.
    // The order of the load is that of the store, so what the pointer leads
    // to is seen as it was when it was handed over.
    unsafe { pointer.as_ref() }
}

/// From now on, texts come from `texts`, or are English without it, and dates
/// and numbers are written as `locale` says.
///
/// Both are kept for good, so a language that was read from files is leaked
/// (`Box::leak`).
pub fn set(texts: Option<&'static Catalogue>, locale: &'static Locale) {
    LOCALE.store(ptr::from_ref(locale).cast_mut(), Ordering::Release);
    TEXTS.store(texts.map_or(ptr::null_mut(), |texts| ptr::from_ref(texts).cast_mut()), Ordering::Release);
}

/// The translations in use. `None` for English.
pub(crate) fn catalogue() -> Option<&'static Catalogue> {
    stored(&TEXTS)
}

/// How dates and numbers are written in the language in use.
pub fn locale() -> &'static Locale {
    stored(&LOCALE).unwrap_or(&ENGLISH)
}
