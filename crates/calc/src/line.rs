//! The line that is typed, taken apart far enough to know what a key would do
//! to it: where its values begin and end, and which brackets are open.
//!
//! Nothing is worked out here, and nothing is wrong here either: whatever is on
//! the line, somebody is still typing it.

use alloc::vec::Vec;
use core::ops::Range;

use crate::eval::is_function;
use crate::text;

/// What a part of a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Number,
    /// A number at the end of the line whose power of ten is still to come:
    /// `1.5e`, `1.5e-`.
    Begun,
    /// `pi`, `ans`, and a word nobody knows.
    Name,
    /// A word that a value follows: a function with its bracket, or `not`.
    Function,
    Open,
    Close,
    /// What stands between the two values of a function.
    Separator,
    /// What stands between two values.
    Operator,
    /// A plus or a minus in front of a value.
    Sign,
    /// A percent sign. Behind a value at the end of a line it belongs to that.
    Percent,
    /// Anything else.
    Other,
}

/// A part of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub kind: Kind,
    pub from: usize,
    pub to: usize,
}

/// Takes a line apart. `whole` says that it is one for the calculator of whole
/// numbers, which has other words and other numbers.
pub(crate) fn pieces(line: &str, whole: bool) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at = 0;
    loop {
        let rest = line[at..].trim_start();
        let from = line.len() - rest.len();
        let Some(first) = rest.chars().next() else { return pieces };
        // Whether a value stands in front: what tells a minus from a sign.
        let behind_value =
            pieces.last().is_some_and(|last| matches!(last.kind, Kind::Number | Kind::Name | Kind::Close | Kind::Percent));
        let word = rest.find(|ch: char| !ch.is_alphanumeric()).unwrap_or(rest.len());
        let (kind, length) = match first {
            '0'..='9' | '.' | ',' if !whole => {
                let length = text::read(rest).map_or(1, |(_, length)| length);
                match &rest[length..] {
                    "e" | "E" | "e-" | "E-" | "e+" | "E+" => (Kind::Begun, rest.len()),
                    _ => (Kind::Number, length),
                }
            }
            _ if word > 0 => (kind_of_word(&rest[..word], whole), word),
            '(' => (Kind::Open, 1),
            ')' => (Kind::Close, 1),
            ';' => (Kind::Separator, 1),
            '%' if !whole => (Kind::Percent, 1),
            '+' | '-' | '\u{2212}' if !behind_value => (Kind::Sign, first.len_utf8()),
            '<' | '>' if rest[1..].starts_with(first) => (Kind::Operator, 2),
            '+' | '-' | '*' | '/' | '%' | '^' | '\u{d7}' | '\u{f7}' | '\u{2212}' => (Kind::Operator, first.len_utf8()),
            _ => (Kind::Other, first.len_utf8()),
        };
        at = from + length;
        pieces.push(Piece { kind, from, to: at });
    }
}

fn kind_of_word(word: &str, whole: bool) -> Kind {
    let is = |known: &[&str]| known.iter().any(|known| word.eq_ignore_ascii_case(known));
    match whole {
        _ if is(&["mod"]) => Kind::Operator,
        false if is_function(word) => Kind::Function,
        false => Kind::Name,
        true if is(&["and", "or", "xor"]) => Kind::Operator,
        true if is(&["not"]) => Kind::Function,
        true if is(&["ans"]) => Kind::Name,
        true => Kind::Number,
    }
}

/// The value that these pieces end with, as the places of its first and its last
/// piece: a number, a name, or brackets with the function in front of them, and
/// the percent sign behind it. `None` if they end with something else.
pub(crate) fn last_value(pieces: &[Piece]) -> Option<Range<usize>> {
    let end = pieces.iter().rposition(|piece| piece.kind != Kind::Percent)?;
    let first = match pieces[end].kind {
        Kind::Number | Kind::Begun | Kind::Name => end,
        Kind::Close => {
            let mut open = 0;
            let bracket = pieces[..=end].iter().rposition(|piece| {
                match piece.kind {
                    Kind::Close => open += 1,
                    Kind::Open => open -= 1,
                    _ => {}
                }
                open == 0
            })?;
            match bracket.checked_sub(1) {
                Some(before) if pieces[before].kind == Kind::Function => before,
                _ => bracket,
            }
        }
        _ => return None,
    };
    Some(first..pieces.len())
}

/// How many brackets are open at the end.
pub(crate) fn open_brackets(pieces: &[Piece]) -> usize {
    pieces.iter().fold(0usize, |open, piece| match piece.kind {
        Kind::Open => open + 1,
        Kind::Close => open.saturating_sub(1),
        _ => open,
    })
}

#[cfg(test)]
mod tests {
    use alloc::string::String;

    use super::*;

    fn kinds(line: &str, whole: bool) -> String {
        pieces(line, whole)
            .iter()
            .map(|piece| match piece.kind {
                Kind::Number => 'n',
                Kind::Begun => 'b',
                Kind::Name => 'a',
                Kind::Function => 'f',
                Kind::Open => '(',
                Kind::Close => ')',
                Kind::Separator => ';',
                Kind::Operator => 'o',
                Kind::Sign => 's',
                Kind::Percent => '%',
                Kind::Other => '?',
            })
            .collect()
    }

    #[test]
    fn a_line_is_taken_apart() {
        for (line, expected) in [
            ("", ""),
            ("  ", ""),
            ("1.5e-7+2", "non"),
            ("-3 - -4", "snosn"),
            ("(-3)-4%-1", "(sn)on%on"),
            ("root(27; 3)\u{d7}pi", "f(n;n)oa"),
            ("2 mod 3 what", "nona"),
            ("1..2", "nnn"),
            ("1.5e", "b"),
            ("2-1.5e-", "nob"),
            ("1.5e+(", "nao("),
            ("e", "a"),
            ("5 & \u{20ac}", "n??"),
        ] {
            assert_eq!(kinds(line, false), expected, "{line}");
        }
        for (line, expected) in [
            ("ff and not 3 << 0x1F", "nofnon"),
            ("-1 % -2", "snosn"),
            ("ans mod 7 < 2", "aon?n"),
        ] {
            assert_eq!(kinds(line, true), expected, "{line}");
        }
    }

    #[test]
    fn the_last_value_has_its_function_and_its_percent_sign() {
        let last = |line: &str| {
            let pieces = pieces(line, false);
            last_value(&pieces).map(|value| line[pieces[value.start].from..].to_string())
        };
        for (line, expected) in [
            ("2+16", Some("16")),
            ("2+pi", Some("pi")),
            ("2+sqrt(3+(4))", Some("sqrt(3+(4))")),
            ("2*(3)", Some("(3)")),
            ("200+10%", Some("10%")),
            ("2+", None),
            ("%", None),
            ("", None),
            // A bracket that nobody has opened.
            ("3)", None),
            ("sin(", None),
        ] {
            assert_eq!(last(line).as_deref(), expected, "{line}");
        }
        assert_eq!(open_brackets(&pieces("sin((3) + (", false)), 2);
        assert_eq!(open_brackets(&pieces(")) (", false)), 1);
    }
}
