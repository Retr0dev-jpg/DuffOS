//! What says itself in words, as an error does.
//!
//! An error is read in two places: by a person on the screen, in the language
//! in use, and by whoever reads the log, which is English in every language.
//! It has its words in one place all the same, [`Say::say`], and what hears
//! them decides which language they are in: the `Display` of an error is
//! English, and [`shown`] is for the screen.
//!
//! ```
//! use core::fmt;
//!
//! use duffos_lang::{Say, Speaker, Word, say, shown, t, tf};
//!
//! struct Damaged(&'static str);
//!
//! impl Say for Damaged {
//!     fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
//!         say!(to, "the file is damaged ({why})", why = Word(self.0))
//!     }
//! }
//!
//! impl fmt::Display for Damaged {
//!     fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
//!         self.say(&mut Speaker::english(f))
//!     }
//! }
//!
//! let error = Damaged(t!("it ends too early"));
//! assert_eq!(error.to_string(), "the file is damaged (it ends too early)");
//! assert_eq!(tf!("Not opened: {error}.", error = shown(&error)), "Not opened: the file is damaged (it ends too early).");
//! ```

use alloc::string::String;
use core::fmt::{self, Display, Write};

use crate::fill::fill_into;
use crate::{ENGLISH, Locale, Moment, english, locale, tr, tr_name};

/// What can say itself in words.
pub trait Say {
    /// Hands the words to `to`, with [`say!`](crate::say).
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result;
}

impl<T: Say + ?Sized> Say for &T {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        (**self).say(to)
    }
}

/// A word that is translated itself, as the reason in an error is: a text
/// that is marked with `t!` where it stands.
#[derive(Clone, Copy, Debug)]
pub struct Word(pub &'static str);

impl Say for Word {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        to.say(self.0, &[])
    }
}

/// A word that is translated and does not come from the source of whoever says
/// it: a reason another part of the system gave, the name of a program. One
/// that nobody has translated is said as it is.
#[derive(Clone, Copy, Debug)]
pub struct Name<T>(pub T);

impl<T: AsRef<str>> Say for Name<T> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let name = self.0.as_ref();
        to.out.write_str(if to.translates { tr_name(name) } else { name })
    }
}

/// A value that is the same in every language: a number, the name of a file.
#[derive(Clone, Copy, Debug)]
pub struct Plain<T>(pub T);

impl<T: Display> Say for Plain<T> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        write!(to.out, "{}", self.0)
    }
}

/// A day, written the way the language writes one: "6 Dec 2026".
#[derive(Clone, Copy, Debug)]
pub struct Day(pub Moment);

impl Say for Day {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let locale = if to.translates { locale() } else { &ENGLISH };
        to.out.write_str(&locale.date_short(&self.0))
    }
}

/// The bytes that something needs ([`Locale::size_needed`]): "21.7 MB".
#[derive(Clone, Copy, Debug)]
pub struct Needed(pub u64);

impl Say for Needed {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let size = to.locale().size_needed(self.0);
        to.out.write_str(&size)
    }
}

/// The bytes that are free ([`Locale::size_free`]).
#[derive(Clone, Copy, Debug)]
pub struct Free(pub u64);

impl Say for Free {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let size = to.locale().size_free(self.0);
        to.out.write_str(&size)
    }
}

/// Where words go, and the language they are said in.
pub struct Speaker<'a> {
    out: &'a mut dyn Write,
    translates: bool,
}

impl<'a> Speaker<'a> {
    /// Says everything in English, whatever language is in use: for `Display`
    /// and so for the log.
    pub fn english(out: &'a mut dyn Write) -> Self {
        Self { out, translates: false }
    }

    /// Says words that somebody else has put into both languages already.
    pub fn either(&mut self, english: &str, shown: &str) -> fmt::Result {
        self.out.write_str(if self.translates { shown } else { english })
    }

    /// How dates and numbers are written in the language that is spoken here:
    /// for a value that says itself, as the size of a file does.
    pub fn locale(&self) -> &'static Locale {
        if self.translates { locale() } else { &ENGLISH }
    }

    /// Says a text and the values it asks for. [`say!`](crate::say) calls it,
    /// and looks whether they fit each other.
    pub fn say(&mut self, text: &'static str, values: &[(&str, &dyn Say)]) -> fmt::Result {
        let translates = self.translates;
        fill_into(self.out, if translates { tr(text) } else { english(text) }, &mut |out, name| {
            let (_, value) = values.iter().find(|(known, _)| *known == name)?;
            Some(value.say(&mut Speaker { out, translates }))
        })
    }
}

/// Says a text, with values if it asks for some, to the [`Speaker`] of a
/// [`Say::say`]. The speaker is the name of a variable, so that the check of
/// the translations finds the text behind it.
///
/// ```compile_fail
/// fn wrong(to: &mut duffos_lang::Speaker<'_>) -> core::fmt::Result {
///     duffos_lang::say!(to, "{name} is full.")
/// }
/// ```
#[macro_export]
macro_rules! say {
    ($to:ident, $text:literal $(, $name:ident = $value:expr)* $(,)?) => {{
        const _: () = assert!(
            $crate::fits($text, &[$(::core::stringify!($name)),*]),
            "every name in braces in the text needs a value, and every value a name in the text"
        );
        $crate::Speaker::say($to, $text, &[$((::core::stringify!($name), &$value)),*])
    }};
}

/// Words that are kept: why a step failed, for whoever asked for it to show
/// and to log. [`said!`](crate::said) makes one, where the values are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    english: String,
    /// The same in the language that was in use.
    shown: String,
}

impl Said {
    /// Keeps a text and the values it asks for.
    pub fn new(text: &'static str, values: &[(&str, &dyn Say)]) -> Self {
        Self::by(|to| to.say(text, values))
    }

    /// Keeps what something says.
    pub fn of(what: &dyn Say) -> Self {
        Self::by(|to| what.say(to))
    }

    fn by(say: impl Fn(&mut Speaker<'_>) -> fmt::Result) -> Self {
        let mut words = Self { english: String::new(), shown: String::new() };
        // Writing to a `String` does not fail.
        let _ = say(&mut Speaker::english(&mut words.english));
        let _ = say(&mut Speaker { out: &mut words.shown, translates: true });
        words
    }
}

impl Say for Said {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        to.either(&self.english, &self.shown)
    }
}

impl Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.english)
    }
}

/// Keeps a text with its values as a [`Said`]. The values are what
/// [`say!`](crate::say) takes: `Plain`, `Word`, or an error.
#[macro_export]
macro_rules! said {
    ($text:literal $(, $name:ident = $value:expr)* $(,)?) => {{
        const _: () = assert!(
            $crate::fits($text, &[$(::core::stringify!($name)),*]),
            "every name in braces in the text needs a value, and every value a name in the text"
        );
        $crate::Said::new($text, &[$((::core::stringify!($name), &$value)),*])
    }};
}

/// What something says, in the language in use: for the screen. What goes to
/// the log is shown by its own `Display`.
pub fn shown(what: &dyn Say) -> Shown<'_> {
    Shown(what)
}

/// See [`shown`].
#[derive(Clone, Copy)]
pub struct Shown<'a>(&'a dyn Say);

impl Display for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.say(&mut Speaker { out: f, translates: true })
    }
}
