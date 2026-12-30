//! Signs: a letter and the accent behind it are one.
//!
//! There are two ways to write `é`: as one character, which is what a keyboard makes, or as an
//! `e` with an accent of its own behind it, which is how a Mac writes the names of files. Whoever
//! reads it sees one sign either way, and one is what it is here: it takes one cell, the caret
//! goes over it in one step, and no line is broken in the middle of it.
//!
//! What a text consists of is not changed by that: who puts a letter and its accent together to
//! draw them, or to compare them, keeps the text as it is. And only what the font has a picture
//! of is put together: an accent behind any other letter is a sign of its own, as it always was.

/// The accents that go onto the letter in front of them, the letters, and what comes of it. These
/// are all the letters with an accent in Latin-1 and Latin Extended-A, which is what the font has.
const ACCENTS: [(char, &str, &str); 13] = [
    // Grave, acute, circumflex, tilde.
    ('\u{300}', "AEIOUaeiou", "ÀÈÌÒÙàèìòù"),
    ('\u{301}', "AEIOUYaeiouyCLNRSZclnrsz", "ÁÉÍÓÚÝáéíóúýĆĹŃŔŚŹćĺńŕśź"),
    ('\u{302}', "AEIOUaeiouCGHJSWYcghjswy", "ÂÊÎÔÛâêîôûĈĜĤĴŜŴŶĉĝĥĵŝŵŷ"),
    ('\u{303}', "ANOanoIUiu", "ÃÑÕãñõĨŨĩũ"),
    // Macron, breve, a dot above.
    ('\u{304}', "AEIOUaeiou", "ĀĒĪŌŪāēīōū"),
    ('\u{306}', "AEGIOUaegiou", "ĂĔĞĬŎŬăĕğĭŏŭ"),
    ('\u{307}', "CEGIZcegz", "ĊĖĠİŻċėġż"),
    // Two dots, a ring, two acutes, a caron.
    ('\u{308}', "AEIOUYaeiouy", "ÄËÏÖÜŸäëïöüÿ"),
    ('\u{30A}', "AUau", "ÅŮåů"),
    ('\u{30B}', "OUou", "ŐŰőű"),
    ('\u{30C}', "CDELNRSTZcdelnrstz", "ČĎĚĽŇŘŠŤŽčďěľňřšťž"),
    // A cedilla, an ogonek.
    ('\u{327}', "CGKLNRSTcgklnrst", "ÇĢĶĻŅŖŞŢçģķļņŗşţ"),
    ('\u{328}', "AEIUaeiu", "ĄĘĮŲąęįų"),
];

/// Whether a character may go onto the one in front of it. Nearly none does, so this is asked
/// first, and costs next to nothing.
fn is_accent(ch: char) -> bool {
    ('\u{300}'..='\u{36F}').contains(&ch)
}

/// What a letter and the accent behind it are together, if they are one sign.
pub fn joined(letter: char, accent: char) -> Option<char> {
    if !is_accent(accent) {
        return None;
    }
    let (_, letters, signs) = ACCENTS.iter().find(|(known, ..)| *known == accent)?;
    letters.chars().zip(signs.chars()).find(|&(known, _)| known == letter).map(|(_, sign)| sign)
}

/// The letter and the accent a sign can be made of: the opposite of [`joined`].
pub fn apart(sign: char) -> Option<(char, char)> {
    ACCENTS.iter().find_map(|&(accent, letters, signs)| {
        letters.chars().zip(signs.chars()).find(|&(_, known)| known == sign).map(|(letter, _)| (letter, accent))
    })
}

/// The signs of a text; see [`signs`].
#[derive(Clone)]
pub struct Signs<'a>(&'a str);

impl<'a> Signs<'a> {
    /// The rest of the text, as it is.
    pub fn as_str(&self) -> &'a str {
        self.0
    }
}

impl Iterator for Signs<'_> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        let mut rest = self.0.chars();
        let letter = rest.next()?;
        self.0 = rest.as_str();
        // All accents begin with one of these two bytes, so of nearly every letter no more is
        // looked at than one byte.
        if matches!(self.0.as_bytes().first(), Some(0xCC | 0xCD))
            && let Some(sign) = rest.next().and_then(|accent| joined(letter, accent))
        {
            self.0 = rest.as_str();
            return Some(sign);
        }
        Some(letter)
    }
}

/// The signs of a text, one after the other: its characters, but a letter and the accent behind it
/// together.
pub fn signs(text: &str) -> Signs<'_> {
    Signs(text)
}

/// How many signs a text has, which is how many cells it takes in a line.
pub fn width(text: &str) -> usize {
    signs(text).count()
}

/// Whether the character at that place of a line is a part of the sign that begins in front of it.
/// Nothing goes onto what is an accent itself, so nobody has to look further back than that.
pub(crate) fn belongs_to_the_one_before(line: &[char], at: usize) -> bool {
    line.get(at).is_some_and(|&ch| is_accent(ch) && at > 0 && joined(line[at - 1], ch).is_some())
}

/// The sign that begins at that place of a line, and where the next one does. The place is in the
/// line.
pub fn sign_at(line: &[char], at: usize) -> (char, usize) {
    match line.get(at + 1).and_then(|&accent| joined(line[at], accent)) {
        Some(sign) => (sign, at + 2),
        None => (line[at], at + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = (char, char, char)> {
        ACCENTS.into_iter().flat_map(|(accent, letters, signs)| letters.chars().zip(signs.chars()).map(move |(letter, sign)| (letter, accent, sign)))
    }

    /// The letters of the font that are not a letter and an accent.
    const OTHERS: &str = "ÆÐØÞßæðøþĐđĦħıĲĳĸĿŀŁłŉŊŋŒœŦŧſ";

    #[test]
    fn every_letter_of_the_font_with_an_accent_is_there_once() {
        for (accent, letters, signs) in ACCENTS {
            assert_eq!(letters.chars().count(), signs.chars().count(), "{accent:?}");
            assert!(letters.is_ascii() && is_accent(accent));
        }
        let mut found: Vec<char> = all().map(|(.., sign)| sign).chain(OTHERS.chars()).collect();
        found.sort_unstable();
        let letters: Vec<char> = ('\u{C0}'..='\u{17F}').filter(|&ch| !matches!(ch, '×' | '÷')).collect();
        assert_eq!(found, letters);
    }

    #[test]
    fn a_small_letter_has_the_accent_of_its_large_one() {
        // The library that comes with Rust knows which large letter belongs to a small one, and so
        // a sign that stands at the wrong place, or behind the wrong accent, is found.
        for (letter, accent, sign) in all().filter(|(letter, ..)| letter.is_ascii_lowercase()) {
            let large: Vec<char> = sign.to_uppercase().collect();
            assert_eq!(large, [joined(letter.to_ascii_uppercase(), accent).unwrap()], "{sign}");
        }
        // The large ones without a small one: that of the i with a dot is the i.
        let alone: String = all().filter(|(letter, accent, _)| joined(letter.to_ascii_lowercase(), *accent).is_none()).map(|(.., sign)| sign).collect();
        assert_eq!(alone, "İ");
    }

    #[test]
    fn a_letter_and_its_accent_are_one_sign() {
        assert_eq!(joined('e', '\u{301}'), Some('é'));
        assert_eq!(joined('c', '\u{327}'), Some('ç'));
        for (letter, accent, sign) in all() {
            assert_eq!((joined(letter, accent), apart(sign)), (Some(sign), Some((letter, accent))));
        }
        // None of the font; one that has its accent already; two letters; an accent on nothing.
        for (letter, accent) in [('x', '\u{301}'), ('é', '\u{301}'), ('a', 'e'), ('\u{301}', '\u{301}'), (' ', '\u{301}'), ('e', '\u{36F}')] {
            assert_eq!(joined(letter, accent), None);
        }
        assert_eq!(apart('e').or(apart('ß')).or(apart('\u{301}')), None);
    }

    #[test]
    fn a_text_is_read_sign_by_sign() {
        for (text, expected) in [
            ("", ""),
            ("plain", "plain"),
            ("perché", "perché"),
            ("Perche\u{301}.txt", "Perché.txt"),
            ("e\u{301}e\u{300}", "éè"),
            // Only the first of two accents has a letter it goes onto.
            ("e\u{301}\u{301}x", "é\u{301}x"),
            ("\u{301}e", "\u{301}e"),
            ("x\u{301}", "x\u{301}"),
            // Another sign that begins with the same byte as the accents do.
            ("eͰe", "eͰe"),
        ] {
            assert_eq!(signs(text).collect::<String>(), expected);
            assert_eq!(width(text), expected.chars().count());
            // The same with the characters of a line.
            let line: Vec<char> = text.chars().collect();
            let (mut at, mut found) = (0, String::new());
            while at < line.len() {
                assert!(!belongs_to_the_one_before(&line, at));
                let (sign, next) = sign_at(&line, at);
                assert_eq!(belongs_to_the_one_before(&line, at + 1), next == at + 2);
                found.push(sign);
                at = next;
            }
            assert_eq!(found, expected);
        }
        let mut some = signs("a\u{308}bc");
        assert_eq!((some.next(), some.as_str()), (Some('ä'), "bc"));
    }
}
