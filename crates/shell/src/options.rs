//! What stands behind the name of a command: its options, and the words
//! that are none.
//!
//! An option is a `-` with a letter, as on other systems. Several can share
//! one `-`, what belongs to one stands right behind it or in the next word,
//! and options may stand behind the words too: `sort -rn a`, `sort a -k2`.
//! Behind `--` everything is a word. `--help` shows what `help` knows about
//! the command.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::slice::Iter;

use duffos_fs::FsError;
use duffos_lang::{Name, Plain, Say, said};

use crate::output::Output;

/// A command goes no further, and it has been told why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Told;

/// Says that the command was called the wrong way.
pub(crate) fn wrong(output: &mut Output<'_>, problem: &dyn Say) -> Told {
    output.usage_error(problem);
    Told
}

/// Says that a word is one too many.
pub(crate) fn unexpected(output: &mut Output<'_>, word: &str) -> Told {
    output.unexpected(word);
    Told
}

/// Says that there is no option that is written like this.
pub(crate) fn unknown(output: &mut Output<'_>, option: &str) -> Told {
    wrong(output, &said!("unknown option {option}", option = Plain(option)))
}

/// Says that an option ends where what belongs to it should follow.
pub(crate) fn lacks_a_value(output: &mut Output<'_>, option: &str) -> Told {
    wrong(output, &said!("something has to stand behind {option}", option = Plain(option)))
}

/// Says that something did not work with one of the things it was called with.
pub(crate) fn failed(output: &mut Output<'_>, subject: &str, reason: &dyn Say) -> Told {
    output.error(subject, reason);
    Told
}

/// The same for what the files or a volume have just answered: if somebody else is using it, it
/// says who.
pub(crate) fn refused(output: &mut Output<'_>, subject: &str, error: FsError) -> Told {
    match output.env().who_is_using_it().filter(|_| error == FsError::InUse) {
        Some(program) => failed(output, subject, &said!("{program} is using it", program = Name(&program))),
        None => failed(output, subject, &error),
    }
}

/// What a `-` with a number behind it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Numbers {
    /// An option there is not, like any other.
    Unknown,
    /// An option by itself: `head -5`. It is handed out as [`COUNT`].
    Count,
    /// A word, because the command works with numbers.
    Words,
}

/// The letter that an option which is only a number is handed out with.
pub(crate) const COUNT: char = '#';

pub(crate) struct Options<'a> {
    /// The letters that are known. One with a `:` behind it is followed by
    /// something that belongs to it.
    known: &'static str,
    numbers: Numbers,
    rest: Iter<'a, String>,
    /// The letters that share a `-` with the last one.
    open: &'a str,
    /// There was a `--`.
    only_words: bool,
    /// Behind the first word everything is a word, because it belongs to that.
    only_in_front: bool,
    /// What is no option, in the order it stands there. All of it is there
    /// when the options are over.
    pub words: Vec<&'a str>,
}

impl<'a> Options<'a> {
    pub fn new(arguments: &'a [String], known: &'static str) -> Self {
        Self::with_numbers(arguments, known, Numbers::Unknown)
    }

    pub fn with_numbers(arguments: &'a [String], known: &'static str, numbers: Numbers) -> Self {
        Self {
            known,
            numbers,
            rest: arguments.iter(),
            open: "",
            only_words: false,
            only_in_front: false,
            words: Vec::new(),
        }
    }

    /// The same for a command with another one behind it, which has options of its
    /// own.
    pub fn in_front(arguments: &'a [String], known: &'static str) -> Self {
        Self {
            only_in_front: true,
            ..Self::new(arguments, known)
        }
    }

    /// The next option with what belongs to it.
    pub fn next(&mut self, output: &mut Output<'_>) -> Result<Option<(char, &'a str)>, Told> {
        while self.open.is_empty() {
            let Some(argument) = self.rest.next() else {
                return Ok(None);
            };
            let argument = argument.as_str();
            let behind = argument.strip_prefix('-').unwrap_or_default();
            let is_number = behind.starts_with(|first: char| first.is_ascii_digit() || first == '.');
            if self.only_words || behind.is_empty() || is_number && self.numbers == Numbers::Words {
                self.words.push(argument);
                self.only_words |= self.only_in_front;
            } else if behind == "-" {
                self.only_words = true;
            } else if behind == "-help" {
                output.help();
                return Err(Told);
            } else if behind.starts_with('-') {
                return Err(unknown(output, argument));
            } else if is_number && self.numbers == Numbers::Count {
                return Ok(Some((COUNT, behind)));
            } else {
                self.open = behind;
            }
        }
        let mut letters = self.open.chars();
        let letter = letters.next().unwrap_or(COUNT);
        let behind = letters.as_str();
        let known = self.known.split_once(letter).filter(|_| letter != ':');
        let Some((_, after)) = known else {
            return Err(unknown(output, &format!("-{letter}")));
        };
        if !after.starts_with(':') {
            self.open = behind;
            return Ok(Some((letter, "")));
        }
        self.open = "";
        if !behind.is_empty() {
            return Ok(Some((letter, behind)));
        }
        match self.rest.next() {
            Some(value) => Ok(Some((letter, value))),
            None => Err(lacks_a_value(output, &format!("-{letter}"))),
        }
    }
}

/// Reads a number of things, or of bytes: `20`, `4k`, `1M`.
pub(crate) fn count(text: &str) -> Option<u64> {
    let (digits, unit) = match text.strip_suffix(['k', 'K', 'm', 'M', 'g', 'G']) {
        Some(digits) => (digits, text.as_bytes()[digits.len()].to_ascii_lowercase()),
        None => (text, b' '),
    };
    let shift = match unit {
        b'k' => 10,
        b'm' => 20,
        b'g' => 30,
        _ => 0,
    };
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()?.checked_mul(1 << shift)
}

/// The same for what stands behind an option.
pub(crate) fn count_of(letter: char, text: &str, output: &mut Output<'_>) -> Result<u64, Told> {
    count(text).ok_or_else(|| match letter {
        COUNT => unknown(output, &format!("-{text}")),
        letter => wrong(output, &said!("-{letter}: \"{text}\" is no count", letter = Plain(letter), text = Plain(text))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_read() {
        for (text, number) in [
            ("0", Some(0)),
            ("20", Some(20)),
            ("4k", Some(4096)),
            ("2M", Some(2 << 20)),
            ("1G", Some(1 << 30)),
            ("18446744073709551615", Some(u64::MAX)),
            ("18446744073709551616", None),
            ("99999999999999999G", None),
            ("", None),
            ("k", None),
            ("+5", None),
            ("-5", None),
            ("5 ", None),
            ("5x", None),
        ] {
            assert_eq!(count(text), number, "{text}");
        }
    }
}
