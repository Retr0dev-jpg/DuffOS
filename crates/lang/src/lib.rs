//! The words people are spoken to in.
//!
//! The English text in the source is the text, and also what its
//! translation is found by. A language is a folder with text files; adding
//! one needs no code, and what a language has no words for is shown in
//! English.
//!
//! ```
//! use duffos_lang::{t, tf, tr};
//!
//! // A text that is shown as it stands.
//! assert_eq!(tr("Close"), "Close");
//!
//! // A text with values: each `{name}` in it is given by its name, so that
//! // a language can put them in another order.
//! let shown = tf!("{name} cannot be opened: {error}.", name = "notes.txt", error = tr("no such file or folder"));
//! assert_eq!(shown, "notes.txt cannot be opened: no such file or folder.");
//!
//! // Texts in a table are marked where they stand, and translated where
//! // they are shown.
//! const LABELS: [&str; 2] = [t!("Open"), t!("Delete")];
//! assert_eq!(LABELS.map(tr), ["Open", "Delete"]);
//! ```
//!
//! * **One English word, two meanings.** A word behind the last `|` of a text
//!   tells it apart from another one and is never shown: `tr("Open|state")`
//!   shows `Open`, and is translated by a line of its own. Whoever needs the
//!   English of a marked text, for the log, takes it with [`english`]. A `|`
//!   with anything but one word behind it is a sign like others, so a
//!   sentence may end with one; a text that ends with `|` and a word and is
//!   meant that way gets one word more: `tr("light|dark|usage")`.
//! * **Log and test lines stay English** in every language, and so do names
//!   of files, commands and keys of the registry: they never go through here.
//! * **One and many** are two texts, each with its translation:
//!   `if files == 1 { tr("1 file").into() } else { tf!("{count} files", count = files) }`.
//!
//! * **An error** is read on the screen and in the log. It says itself through
//!   [`Say`], once: its `Display` is English, and [`shown`] is what a person
//!   reads.
//!
//! Whoever speaks to people carries a copy of this crate and sets the language
//! of that copy ([`Loaded`]), from the files that [`files`] names. How a language
//! writes a date or a number is its [`Locale`].
//!
//! `cargo xtask words`, in the repository of the system and in the one of the
//! programs, reads the marked texts out of the sources and says which of
//! them has no translation (`host`, which is not part of the system).

#![cfg_attr(not(any(test, feature = "std")), no_std)]

extern crate alloc;

mod catalogue;
mod current;
pub mod files;
mod fill;
#[cfg(any(test, feature = "std"))]
pub mod host;
mod lines;
mod load;
mod locale;
mod say;

pub use catalogue::{Catalogue, find, parse};
pub use current::{locale, set};
pub use fill::{fill, fits};
pub use lines::{BadLine, Problem};
pub use load::Loaded;
pub use locale::{ENGLISH, Locale, Moment};
pub use say::{Day, Free, Name, Needed, Plain, Said, Say, Shown, Speaker, Word, shown};

/// What separates a text from the word that tells it apart.
const APART: char = '|';

/// Takes a text apart: what is shown of it, and the word that tells it apart
/// from another one, if it has one. That is a single word, of letters, digits,
/// `-` and `_`: what else follows a `|` is a part of the text, as in "none of
/// these: < > |".
fn parted(text: &str) -> (&str, Option<&str>) {
    let is_word = |word: &str| !word.is_empty() && word.chars().all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_');
    match text.rsplit_once(APART) {
        Some((shown, word)) if is_word(word) => (shown, Some(word)),
        _ => (text, None),
    }
}

/// Marks a text for the translators and is the text itself, for tables of
/// constants. Whoever shows it hands it to [`tr`], which finds it in the
/// language in use.
#[macro_export]
macro_rules! t {
    ($text:literal) => {
        $text
    };
}

/// A text with values, in the language in use: a `String` in which each
/// `{name}` of the text has become the value of that name. `{{` stands for a
/// brace.
///
/// A value is shown as its `Display` shows it: how many digits it has, or
/// whether it is a word that has to be translated itself, is for the caller
/// to settle. A `{name}` without a value and a value nobody asks for do not
/// compile:
///
/// ```compile_fail
/// duffos_lang::tf!("{name} is full.", nam = "Disk");
/// ```
/// ```compile_fail
/// duffos_lang::tf!("The disk is full.", name = "Disk");
/// ```
#[macro_export]
macro_rules! tf {
    ($text:literal $(, $name:ident = $value:expr)+ $(,)?) => {{
        const _: () = assert!(
            $crate::fits($text, &[$(::core::stringify!($name)),+]),
            "every name in braces in the text needs a value, and every value a name in the text"
        );
        $crate::fill($crate::tr($text), &[$((::core::stringify!($name), &$value)),+])
    }};
}

/// The text in the language in use: its translation, or the English text
/// where there is none. While no language is set this costs hardly more than
/// the text itself.
pub fn tr(text: &'static str) -> &'static str {
    match current::catalogue().and_then(|texts| texts.get(text)) {
        Some(translated) => translated,
        None => english(text),
    }
}

/// The same for a text that is not in the source but comes from elsewhere,
/// as the name of a program does. A name nobody has translated stays as it
/// is, whatever is in it.
pub fn tr_name(text: &str) -> &str {
    current::catalogue().and_then(|texts| texts.get(text)).unwrap_or(text)
}

/// The English of a text as it is in the source: without what tells it apart
/// from another one.
pub fn english(text: &str) -> &str {
    parted(text).0
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;
    use alloc::string::ToString;

    use super::*;

    const ITALIAN: &str = include_str!("../../../languages/it/language.txt");

    #[test]
    fn what_tells_a_text_apart_is_not_shown() {
        assert_eq!(english("Open"), "Open");
        assert_eq!(english("Open|state"), "Open");
        // Only what follows the last one.
        assert_eq!(english("yes|no|question"), "yes|no");
        assert_eq!(english(""), "");
        // Texts with a `|` in them that is meant.
        for text in ["None of these:  < > |", "[on|off]", "a | b", "|", "||"] {
            assert_eq!((english(text), tr(text)), (text, text));
        }
    }

    /// A name nobody may touch, a word that has a translation, and another
    /// thing that says itself.
    struct Refused(&'static str, Option<&'static Refused>);

    impl Say for Refused {
        fn say(&self, to: &mut Speaker<'_>) -> core::fmt::Result {
            match self.1 {
                Some(other) => {
                    say!(to, "{name} was refused ({why}): {other}", name = Plain("{why}"), why = Word(self.0), other = other)
                }
                None => say!(to, "it is open"),
            }
        }
    }

    impl core::fmt::Display for Refused {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            self.say(&mut Speaker::english(f))
        }
    }

    /// Everything that sets the language, in one test: the language is one
    /// for the whole program, and tests run side by side.
    #[test]
    fn a_language_is_set_and_taken_back() {
        const STATE: &str = t!("Open|state");
        let elsewhere = alloc::string::String::from("Clock");

        // The very text of the source, not a copy.
        let text = "Cancel";
        assert!(core::ptr::eq(tr(text), text));
        assert_eq!(tr(STATE), "Open");
        assert_eq!(tr_name("a|b"), "a|b");
        assert_eq!(locale().name(), "English");
        let removed = || tf!("{count} files removed from {folder}.", count = 3, folder = "/tmp");
        assert_eq!(removed(), "3 files removed from /tmp.");
        let refused = Refused(t!("full|disk"), Some(&Refused("", None)));
        let english = "{why} was refused (full): it is open";
        assert_eq!((refused.to_string().as_str(), shown(&refused).to_string().as_str()), (english, english));
        let day = Day(Moment { year: 2026, month: 5, day: 6, hour: 12, minute: 50 });
        assert_eq!(shown(&day).to_string(), "6 May 2026");

        let (texts, bad) = parse(
            r#"
            "Cancel" = "Annulla"
            "Open" = "Apri"
            "Open|state" = "Aperto"
            "Clock" = "Orologio"
            "{count} files removed from {folder}." = "Da {folder} sono stati tolti {count} file."
            "full|disk" = "pieno"
            "it is open" = "è aperto"
            "{name} was refused ({why}): {other}" = "{other}: {name} rifiutato, {why}, {perché}"
            "#,
        );
        assert_eq!(bad, []);
        let (italian, bad) = Locale::parse(ITALIAN);
        assert_eq!(bad, []);
        set(Some(Box::leak(Box::new(Catalogue::new(texts)))), Box::leak(Box::new(italian)));

        assert_eq!(tr(text), "Annulla");
        assert_eq!((tr("Open"), tr(STATE)), ("Apri", "Aperto"));
        assert_eq!(removed(), "Da /tmp sono stati tolti 3 file.");
        assert_eq!(tr_name(&elsewhere), "Orologio");
        assert_eq!((shown(&Name(&elsewhere)).to_string().as_str(), Said::of(&Name("Clock")).to_string().as_str()), ("Orologio", "Clock"));
        assert_eq!(locale().name(), "Italiano");
        // On the screen, and in the log.
        assert_eq!(shown(&refused).to_string(), "è aperto: {why} rifiutato, pieno, {perché}");
        assert_eq!(refused.to_string(), english);
        assert_eq!((shown(&day).to_string().as_str(), Said::of(&day).to_string().as_str()), ("6 mag 2026", "6 May 2026"));
        // And kept, with both.
        let kept = said!("full|disk");
        assert_eq!(kept, Said::of(&kept));
        let kept = said!("{name} was refused ({why}): {other}", name = Plain(1), why = kept, other = refused);
        assert_eq!(kept.to_string(), "1 was refused (full): {why} was refused (full): it is open");
        assert_eq!(shown(&kept).to_string(), "è aperto: {why} rifiutato, pieno, {perché}: 1 rifiutato, pieno, {perché}");
        // What the language has no words for.
        assert_eq!(tr("Delete"), "Delete");
        assert_eq!(tr("Close|gap"), "Close");
        assert_eq!(tr_name("Peek"), "Peek");

        set(None, &ENGLISH);
        assert!(core::ptr::eq(tr(text), text));
        assert_eq!(locale().name(), "English");
    }
}
