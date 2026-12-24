//! Patterns: `*`, `?` and `[a-z]`, for the names of files, for `case` and
//! for `${name%pattern}`.
//!
//! In a pattern a `\` takes the meaning from the character behind it. That
//! is how text that was in quotes gets into one ([`escape_into`]).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::mem;

use duffos_lang::{Plain, Say, Speaker, say};

/// Characters that mean something in a pattern, some only inside of `[ ]`.
const WITH_MEANING: [char; 8] = ['*', '?', '[', ']', '!', '^', '-', '\\'];
/// The most signs a pattern can have. How long it takes to compare a text
/// with a pattern grows with the length of both.
const MAX_SIGNS: usize = 1024;

/// What can stand between `[:` and `:]`, for the letters of English.
const CLASSES: [(&str, &[(char, char)]); 9] = [
    ("alnum", &[('0', '9'), ('A', 'Z'), ('a', 'z')]),
    ("alpha", &[('A', 'Z'), ('a', 'z')]),
    ("blank", &[(' ', ' '), ('\t', '\t')]),
    ("digit", &[('0', '9')]),
    ("lower", &[('a', 'z')]),
    ("punct", &[('!', '/'), (':', '@'), ('[', '`'), ('{', '~')]),
    ("space", &[(' ', ' '), ('\t', '\r')]),
    ("upper", &[('A', 'Z')]),
    ("xdigit", &[('0', '9'), ('A', 'F'), ('a', 'f')]),
];

/// Whether text that is not in quotes makes a pattern of a word.
pub(crate) fn makes_a_pattern(text: &str) -> bool {
    text.contains(['*', '?', '['])
}

/// Adds text to a pattern so that it stands for itself there.
pub(crate) fn escape_into(pattern: &mut String, text: &str) {
    for ch in text.chars() {
        if WITH_MEANING.contains(&ch) {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
}

/// How the letters of a pattern and of a text are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Letters {
    Exact,
    /// Capital and small ones are the same, as in the names of files.
    Any,
}

/// The small letter of a letter that has one. A few have two characters in
/// its place; they stand for themselves here.
pub(crate) fn small(ch: char) -> char {
    let mut small = ch.to_lowercase();
    match (small.next(), small.next()) {
        (Some(small), None) => small,
        _ => ch,
    }
}

/// One place in a pattern.
#[derive(Debug, PartialEq)]
enum Sign {
    /// This character.
    One(char),
    /// `?`: any character.
    Anything,
    /// `*`: any number of characters.
    Many,
    /// `[...]`: a character between two of these, or with `not` any other.
    Set { not: bool, ranges: Vec<(char, char)> },
}

/// A pattern has more signs than are followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TooManySigns;

impl Say for TooManySigns {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        say!(to, "the pattern is too long (more than {count} characters)", count = Plain(MAX_SIGNS))
    }
}

/// A pattern, taken apart.
#[derive(Debug, PartialEq)]
pub(crate) struct Pattern {
    /// The one text it describes, if nothing in it has a meaning. That can be
    /// as long as a variable, and would take many times as much as signs.
    fixed: String,
    /// All of it, if something has: there are never many.
    signs: Vec<Sign>,
    letters: Letters,
}

/// Reads what stands behind a `[`. Returns the set and what is left behind
/// the `]`; `None` if there is none, and the `[` stands for itself. A set
/// that is too long is `Some` as well: whoever asks looks at that.
fn read_set(text: &str) -> Option<(Sign, &str)> {
    let mut chars = text.chars();
    let not = matches!(chars.clone().next(), Some('!' | '^'));
    if not {
        chars.next();
    }
    let mut ranges = Vec::new();
    // A `]` that comes first belongs to the set.
    let mut first = true;
    loop {
        if let Some(class) = chars.as_str().strip_prefix("[:")
            && let Some((name, rest)) = class.split_once(":]")
            && let Some((_, class)) = CLASSES.iter().find(|(known, _)| *known == name)
        {
            ranges.extend_from_slice(class);
            chars = rest.chars();
            first = false;
            continue;
        }
        if ranges.len() > MAX_SIGNS {
            return Some((Sign::Set { not, ranges }, ""));
        }
        let from = match chars.next()? {
            ']' if !first => return Some((Sign::Set { not, ranges }, chars.as_str())),
            '\\' => chars.next()?,
            ch => ch,
        };
        first = false;
        let mut to = from;
        let mut ahead = chars.clone();
        if ahead.next() == Some('-') && ahead.clone().next().is_some_and(|ch| ch != ']') {
            chars = ahead;
            to = match chars.next()? {
                '\\' => chars.next()?,
                ch => ch,
            };
        }
        ranges.push((from, to));
    }
}

impl Pattern {
    pub fn new(text: &str, letters: Letters) -> Result<Self, TooManySigns> {
        let mut fixed = String::new();
        let mut signs = Vec::new();
        let mut rest = text;
        // Behind the last `]` no `[` has to look for its own.
        let sets_end = text.rfind(']').unwrap_or(0);
        while let Some(ch) = rest.chars().next() {
            rest = &rest[ch.len_utf8()..];
            let sign = match ch {
                '?' => Sign::Anything,
                '*' => Sign::Many,
                '[' if text.len() - rest.len() <= sets_end => match read_set(rest) {
                    Some((Sign::Set { ranges, .. }, _)) if ranges.len() > MAX_SIGNS => return Err(TooManySigns),
                    Some((set, behind)) => {
                        rest = behind;
                        set
                    }
                    None => Sign::One(ch),
                },
                '\\' => {
                    let ch = rest.chars().next().unwrap_or(ch);
                    rest = rest.get(ch.len_utf8()..).unwrap_or("");
                    Sign::One(ch)
                }
                ch => Sign::One(ch),
            };
            if signs.is_empty() {
                if let Sign::One(ch) = sign {
                    fixed.push(ch);
                    continue;
                }
                // It is a pattern after all.
                signs.extend(fixed.chars().take(MAX_SIGNS + 1).map(Sign::One));
                fixed.clear();
            }
            // Two `*` are one.
            if sign != Sign::Many || signs.last() != Some(&Sign::Many) {
                signs.push(sign);
            }
            if signs.len() > MAX_SIGNS {
                return Err(TooManySigns);
            }
        }
        Ok(Self { fixed, signs, letters })
    }

    /// The one text the pattern describes, if nothing in it has a meaning,
    /// with the letters it was written with.
    pub fn fixed(&self) -> Option<&str> {
        self.signs.is_empty().then_some(&*self.fixed)
    }

    /// Whether the pattern begins with this very character.
    pub fn begins_with(&self, ch: char) -> bool {
        match self.fixed() {
            Some(fixed) => fixed.starts_with(ch),
            None => self.signs.first() == Some(&Sign::One(ch)),
        }
    }

    fn is_the_same(&self, wanted: char, ch: char) -> bool {
        wanted == ch || self.letters == Letters::Any && small(wanted) == small(ch)
    }

    fn fits(&self, sign: &Sign, ch: char) -> bool {
        let any = self.letters == Letters::Any;
        match sign {
            Sign::One(wanted) => self.is_the_same(*wanted, ch),
            Sign::Anything | Sign::Many => true,
            Sign::Set { not, ranges } => {
                let within = |ch: char| ranges.iter().any(|&(from, to)| (from..=to).contains(&ch));
                let found =
                    within(ch) || any && (ch.to_lowercase().any(within) || ch.to_uppercase().any(within));
                found != *not
            }
        }
    }

    /// Follows the characters through the pattern, all ways at once, and
    /// says each time the pattern is at its end how many were taken. Goes
    /// on as long as `at_end` says so.
    fn follow(
        &self,
        chars: impl Iterator<Item = char>,
        backwards: bool,
        mut at_end: impl FnMut(usize) -> bool,
    ) {
        let count = self.signs.len();
        let sign = |place: usize| &self.signs[if backwards { count - 1 - place } else { place }];
        // The places in the pattern that can be reached with what was taken
        // so far. A `*` can be passed over without taking anything.
        let mut here = alloc::vec![false; count + 1];
        let mut next = here.clone();
        here[0] = true;
        let pass_over = |places: &mut Vec<bool>| {
            for place in 0..count {
                if places[place] && *sign(place) == Sign::Many {
                    places[place + 1] = true;
                }
            }
        };
        pass_over(&mut here);
        if here[count] && !at_end(0) {
            return;
        }
        let mut chars = chars.enumerate();
        while here.contains(&true)
            && let Some((index, ch)) = chars.next()
        {
            next.fill(false);
            for place in (0..count).filter(|&place| here[place]) {
                if self.fits(sign(place), ch) {
                    next[if *sign(place) == Sign::Many { place } else { place + 1 }] = true;
                }
            }
            pass_over(&mut next);
            mem::swap(&mut here, &mut next);
            if here[count] && !at_end(index + 1) {
                return;
            }
        }
    }

    /// Whether the pattern describes the whole text.
    pub fn matches(&self, text: &str) -> bool {
        if let Some(fixed) = self.fixed() {
            let mut chars = text.chars();
            let fit = fixed.chars().all(|wanted| chars.next().is_some_and(|ch| self.is_the_same(wanted, ch)));
            return fit && chars.next().is_none();
        }
        let length = text.chars().count();
        let mut taken = None;
        self.follow(text.chars(), false, |count| {
            taken = Some(count);
            true
        });
        taken == Some(length)
    }

    /// The text without the piece at its beginning, or with `end` at its
    /// end, that the pattern describes: the shortest such piece, or the
    /// longest. The whole text if there is none.
    pub fn cut<'a>(&self, text: &'a str, end: bool, longest: bool) -> &'a str {
        if let (Some(fixed), Letters::Exact) = (self.fixed(), self.letters) {
            let left = if end { text.strip_suffix(fixed) } else { text.strip_prefix(fixed) };
            return left.unwrap_or(text);
        }
        let mut taken = 0;
        let at_end = |count| {
            taken = count;
            longest
        };
        if end {
            self.follow(text.chars().rev(), true, at_end);
            let cut = text.char_indices().rev().take(taken).last().map_or(text.len(), |(at, _)| at);
            &text[..cut]
        } else {
            self.follow(text.chars(), false, at_end);
            let cut = text.char_indices().nth(taken).map_or(text.len(), |(at, _)| at);
            &text[cut..]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, text: &str) -> bool {
        Pattern::new(pattern, Letters::Exact).unwrap().matches(text)
    }

    #[test]
    fn stars_and_question_marks() {
        for (pattern, yes, no) in [
            ("", &[""][..], &["a"][..]),
            ("*", &["", "a", "a.txt"], &[]),
            ("a*", &["a", "ab", "a*"], &["", "ba"]),
            ("*.txt", &[".txt", "a.txt", "a.txt.txt"], &["a.txt2", "txt"]),
            ("*a*b*", &["ab", "xaxbx", "aab"], &["ba", "a", "b"]),
            ("a?c", &["abc", "a\u{fc}c"], &["ac", "abbc"]),
            ("??*", &["ab", "abc"], &["a", ""]),
            ("a**b", &["ab", "axb"], &["a"]),
            (r"\*", &["*"], &["a", "\\*"]),
            (r"a\?", &["a?"], &["ab"]),
            ("\\", &["\\"], &[""]),
        ] {
            for text in yes {
                assert!(matches(pattern, text), "{pattern} {text}");
            }
            for text in no {
                assert!(!matches(pattern, text), "{pattern} {text}");
            }
        }
    }

    #[test]
    fn sets() {
        for (pattern, yes, no) in [
            ("[abc]", &["a", "c"][..], &["d", "", "ab"][..]),
            ("[a-c]x", &["ax", "bx"], &["dx", "-x"]),
            ("[!a-c]", &["d", "-"], &["a", ""]),
            ("[^a]", &["b"], &["a"]),
            ("[]a]", &["]", "a"], &["[", "b"]),
            ("[!]a]", &["b"], &["]", "a"]),
            ("[a-]", &["a", "-"], &["b"]),
            (r"[a\-c]", &["a", "-", "c"], &["b"]),
            (r"[\]]", &["]"], &["\\"]),
            // Without an end it is no set.
            ("[ab", &["[ab"], &["a"]),
            ("a[", &["a["], &["a"]),
            ("[[:digit:]x]", &["5", "x"], &["a", ":"]),
            ("[![:space:]]", &["a"], &[" ", "\t"]),
            ("[[:word:]]", &["w]", "[]"], &["w", "x]"]),
            ("[c-a]", &[], &["a", "b", "c"]),
        ] {
            for text in yes {
                assert!(matches(pattern, text), "{pattern} {text}");
            }
            for text in no {
                assert!(!matches(pattern, text), "{pattern} {text}");
            }
        }
    }

    #[test]
    fn names_of_files_have_no_large_and_small_letters() {
        let names = |pattern: &str| Pattern::new(pattern, Letters::Any).unwrap();
        assert!(names("*.TXT").matches("readme.txt"));
        assert!(names("read[M-N]*").matches("README.TXT"));
        assert!(names("\u{dc}*").matches("\u{fc}ber"));
        assert!(!names("[!a]*").matches("Ab"));
        // Other letters stay what they are.
        assert!(!matches("*.TXT", "readme.txt"));
    }

    #[test]
    fn pieces_are_cut_off() {
        let cut = |pattern: &str, end, longest| {
            let pattern = Pattern::new(pattern, Letters::Exact).unwrap();
            pattern.cut("a/b/c.tar.gz", end, longest)
        };
        assert_eq!(cut(".*", true, false), "a/b/c.tar");
        assert_eq!(cut(".*", true, true), "a/b/c");
        assert_eq!(cut("*/", false, false), "b/c.tar.gz");
        assert_eq!(cut("*/", false, true), "c.tar.gz");
        assert_eq!(cut(".gz", true, false), "a/b/c.tar");
        assert_eq!(cut("a/", false, true), "b/c.tar.gz");
        assert_eq!(cut("x", false, true), "a/b/c.tar.gz");
        assert_eq!(cut("x*", true, true), "a/b/c.tar.gz");
        assert_eq!(cut("*", true, true), "");
        assert_eq!(cut("*", true, false), "a/b/c.tar.gz");
        assert_eq!(cut("[.]??", true, false), "a/b/c.tar");
        // Characters of more than one byte are cut as a whole.
        let one = Pattern::new("?", Letters::Exact).unwrap();
        assert_eq!(one.cut("\u{fc}a\u{fc}", false, false), "a\u{fc}");
        assert_eq!(one.cut("\u{fc}a\u{fc}", true, false), "\u{fc}a");
    }

    #[test]
    fn a_long_text_and_a_nasty_pattern_take_no_time() {
        let text = "a".repeat(200_000);
        assert!(!matches("*a*a*a*a*a*a*a*b", &text));
        let pattern = Pattern::new("*a*b", Letters::Exact).unwrap();
        assert_eq!(pattern.cut(&text, false, true).len(), text.len());
        // A pattern can be long if it is only text.
        assert!(matches(&text, &text));
        assert!(!matches(&text, &text[1..]) && !matches(&text[1..], &text));
        assert_eq!(Pattern::new(&"a?".repeat(1000), Letters::Exact), Err(TooManySigns));
        assert!(matches(&"*".repeat(100_000), "x"));
    }

    /// A pattern can come out of a variable, which can hold a million of them.
    #[test]
    fn long_texts_are_read_at_once() {
        let text = "[".repeat(1 << 20);
        assert!(matches(&text, &text));
        assert!(!matches(&text, &text[1..]));
        assert_eq!(Pattern::new(&(text.clone() + "]"), Letters::Exact), Err(TooManySigns));
        assert_eq!(Pattern::new(&(text + "*"), Letters::Exact), Err(TooManySigns));
        assert!(matches("[]", "[]") && matches("[a][", "a["));
        // Before the first sign that means something there can be as many.
        let text = "a".repeat(MAX_SIGNS - 1);
        assert!(matches(&(text.clone() + "*"), &text) && matches(&(text.clone() + "*"), &text.repeat(2)));
        assert_eq!(Pattern::new(&(text + "a*"), Letters::Exact), Err(TooManySigns));
    }

    #[test]
    fn escaped_text_stands_for_itself() {
        for text in ["a*b", "[x]", r"a\b", "a-b!^", "plain", ""] {
            let mut pattern = String::new();
            escape_into(&mut pattern, text);
            let pattern = Pattern::new(&pattern, Letters::Exact).unwrap();
            assert_eq!(pattern.fixed(), Some(text));
        }
    }
}
