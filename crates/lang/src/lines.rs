//! The lines of the files of a language, and what can be wrong with one.
//!
//! A wrong line costs itself and nothing else: the file is there for people
//! to edit, and the rest of it goes on being used.

use alloc::string::String;
use core::fmt;

/// What is wrong with a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// There is no `=` where one has to be.
    NoEqualsSign,
    /// A text does not begin with a quote.
    NoQuote,
    /// A quote was opened and never closed.
    Unfinished,
    /// A `\` in quotes is followed by something it cannot stand for.
    BadEscape,
    /// Something follows the end of the line's last text.
    Trailing,
    /// The text or its translation is empty.
    Empty,
    /// `language.txt` knows no such name.
    UnknownName,
    /// There are not as many words as there are days or months.
    WordCount,
    /// A date asks for something that dates do not have.
    UnknownPart,
    /// The first day of the week is not a number from 1 to 7.
    NotADay,
    /// Nothing is wrong with it, but the computer has no memory left for it.
    NoMemory,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Problem::NoEqualsSign => "there is no \"=\" between the text and what it becomes",
            Problem::NoQuote => "a text has to stand in quotes",
            Problem::Unfinished => "the closing quote is missing",
            Problem::BadEscape => "in quotes, a backslash can only stand before \", \\, n or t",
            Problem::Trailing => "something follows the closing quote",
            Problem::Empty => "there is nothing in the quotes",
            Problem::UnknownName => "nothing in a language is called that",
            Problem::WordCount => "a year has 12 months and a week 7 days, with blanks between them",
            Problem::UnknownPart => "a date has a {day}, a {month}, a {year} and a {weekday}, and nothing else in braces",
            Problem::NotADay => "the first day of the week is a number from 1 (Monday) to 7",
            Problem::NoMemory => "there is not enough memory for it",
        })
    }
}

/// A line that was passed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadLine {
    /// Its number, from 1.
    pub line: usize,
    pub problem: Problem,
}

impl fmt::Display for BadLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.problem)
    }
}

/// The lines of a file that say something, each with its number: without the
/// empty ones, those that begin with `#`, and the blanks around the others.
/// The mark some editors put in front of a text is no part of it.
pub fn said(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    text.lines()
        .enumerate()
        .map(|(index, line)| (index + 1, line.trim()))
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
}

/// Reads the text in quotes that `line` begins with, and returns it with what
/// follows it. In quotes, `\"` stands for a quote, `\\` for a backslash, `\n`
/// for a line break and `\t` for a tab, as in the registry.
pub fn quoted(line: &str) -> Result<(String, &str), Problem> {
    let inside = line.strip_prefix('"').ok_or(Problem::NoQuote)?;
    let mut text = String::new();
    let mut chars = inside.char_indices();
    while let Some((index, ch)) = chars.next() {
        // A file that is something else may be one line from its beginning to its end.
        text.try_reserve(ch.len_utf8()).map_err(|_| Problem::NoMemory)?;
        match ch {
            '"' => return Ok((text, &inside[index + 1..])),
            '\\' => text.push(match chars.next() {
                Some((_, '"')) => '"',
                Some((_, '\\')) => '\\',
                Some((_, 'n')) => '\n',
                Some((_, 't')) => '\t',
                Some(_) => return Err(Problem::BadEscape),
                None => return Err(Problem::Unfinished),
            }),
            other => text.push(other),
        }
    }
    Err(Problem::Unfinished)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn lines_that_say_nothing_are_counted_and_passed_over() {
        let text = "\u{FEFF}# a remark\r\n\r\n  one = 1  \r\n\t# another\n\ntwo";
        assert_eq!(said(text).collect::<Vec<_>>(), [(3, "one = 1"), (6, "two")]);
        assert_eq!(said("").count(), 0);
    }

    #[test]
    fn quotes_are_read_as_the_registry_reads_them() {
        assert_eq!(quoted(r#""a \"b\" \\ \n\t" = c"#), Ok(("a \"b\" \\ \n\t".into(), " = c")));
        assert_eq!(quoted(r#""è = ù""#), Ok(("è = ù".into(), "")));
        assert_eq!(quoted("a"), Err(Problem::NoQuote));
        assert_eq!(quoted(""), Err(Problem::NoQuote));
        assert_eq!(quoted("\"a"), Err(Problem::Unfinished));
        assert_eq!(quoted("\"a\\"), Err(Problem::Unfinished));
        assert_eq!(quoted(r#""a\x""#), Err(Problem::BadEscape));
    }
}
