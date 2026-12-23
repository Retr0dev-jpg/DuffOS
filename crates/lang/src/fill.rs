//! Values in a text: `{name}` becomes the value of that name.
//!
//! The text a language has is only known when it is shown, so `format!` does
//! not do. What is known when the program is compiled, the English text and
//! the names of the values, is held against each other then ([`fits`]).

use alloc::string::String;
use core::fmt::{self, Display, Write};

/// What a text has at some place.
#[derive(Clone, Copy)]
enum Piece {
    /// The text is at its end.
    End,
    /// Letters, up to the next brace.
    Plain(usize),
    /// `{name}`, and where it ends.
    Name(usize),
    /// Two braces, which stand for one.
    Brace,
    /// A brace that begins nothing.
    Broken,
}

/// What stands at byte `from` of a text. A brace is one byte and never a part
/// of another character, so every place this names is one between characters.
const fn piece(text: &[u8], from: usize) -> Piece {
    if from >= text.len() {
        return Piece::End;
    }
    let first = text[from];
    let mut at = from + 1;
    if first != b'{' && first != b'}' {
        while at < text.len() && text[at] != b'{' && text[at] != b'}' {
            at += 1;
        }
        return Piece::Plain(at);
    }
    if at < text.len() && text[at] == first {
        return Piece::Brace;
    }
    while first == b'{' && at < text.len() && (text[at].is_ascii_alphanumeric() || text[at] == b'_') {
        at += 1;
    }
    if at > from + 1 && at < text.len() && text[at] == b'}' { Piece::Name(at + 1) } else { Piece::Broken }
}

/// Whether the bytes from `from` to `to` are this name.
const fn is_name(text: &[u8], from: usize, to: usize, name: &[u8]) -> bool {
    if to - from != name.len() {
        return false;
    }
    let mut index = 0;
    while index < name.len() {
        if text[from + index] != name[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Whether a text asks for exactly the values with these names, and has no
/// brace that begins nothing. `tf!` asks this while the program is compiled.
pub const fn fits(text: &str, names: &[&str]) -> bool {
    let text = text.as_bytes();
    let mut index = 0;
    // Every name is asked for...
    while index < names.len() {
        if !asks_for(text, names[index].as_bytes()) {
            return false;
        }
        index += 1;
    }
    // ... and nothing else.
    let mut at = 0;
    loop {
        match piece(text, at) {
            Piece::End => return true,
            Piece::Plain(end) => at = end,
            Piece::Brace => at += 2,
            Piece::Broken => return false,
            Piece::Name(end) => {
                let mut index = 0;
                while index < names.len() && !is_name(text, at + 1, end - 1, names[index].as_bytes()) {
                    index += 1;
                }
                if index == names.len() {
                    return false;
                }
                at = end;
            }
        }
    }
}

/// Whether `{name}` is somewhere in the text.
const fn asks_for(text: &[u8], name: &[u8]) -> bool {
    let mut at = 0;
    loop {
        match piece(text, at) {
            Piece::End => return false,
            Piece::Plain(end) => at = end,
            Piece::Brace => at += 2,
            Piece::Broken => at += 1,
            Piece::Name(end) if is_name(text, at + 1, end - 1, name) => return true,
            Piece::Name(end) => at = end,
        }
    }
}

/// Puts the values into a text: `tf!` does this with the text of the language
/// in use, and so may whoever has it from a table. What the text asks for and
/// is not given stays as it is, and so does a brace that begins nothing: a
/// file can say what it likes, and the user sees where it is wrong.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut filled = String::with_capacity(text.len() + 16 * values.len());
    // Writing to a `String` does not fail; a value that says it cannot be
    // shown is shown as far as it got.
    let _ = fill_into(&mut filled, text, &mut |out, name| {
        let (_, value) = values.iter().find(|(known, _)| *known == name)?;
        let _ = write!(out, "{value}");
        Some(Ok(()))
    });
    filled
}

/// Writes a text to `out`, and has `value` write the value of each name in it.
/// A name that `value` does not know stays as it is.
pub(crate) fn fill_into(
    out: &mut dyn Write,
    text: &str,
    value: &mut dyn FnMut(&mut dyn Write, &str) -> Option<fmt::Result>,
) -> fmt::Result {
    let mut at = 0;
    loop {
        let end = match piece(text.as_bytes(), at) {
            Piece::End => return Ok(()),
            Piece::Name(end) => {
                match value(out, &text[at + 1..end - 1]) {
                    Some(written) => written?,
                    None => out.write_str(&text[at..end])?,
                }
                at = end;
                continue;
            }
            Piece::Brace => {
                // The second one is what is left of the two.
                at += 1;
                at + 1
            }
            Piece::Broken => at + 1,
            Piece::Plain(end) => end,
        };
        out.write_str(&text[at..end])?;
        at = end;
    }
}

/// The names a text asks for, in the order they are in, one that is there
/// twice twice.
pub(crate) fn names(text: &str) -> impl Iterator<Item = &str> {
    let mut at = 0;
    core::iter::from_fn(move || {
        loop {
            match piece(text.as_bytes(), at) {
                Piece::End => return None,
                Piece::Plain(end) => at = end,
                Piece::Brace => at += 2,
                Piece::Broken => at += 1,
                Piece::Name(end) => {
                    let name = &text[at + 1..end - 1];
                    at = end;
                    return Some(name);
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn values_come_where_their_names_are() {
        let values: [(&str, &dyn Display); 2] = [("name", &"nota.txt"), ("count", &3)];
        for (text, filled) in [
            ("{name}: {count} times", "nota.txt: 3 times"),
            // A language has its own order, and may say a value twice.
            ("{count} volte {name}, {count}", "3 volte nota.txt, 3"),
            ("«{name}» è già lì", "«nota.txt» è già lì"),
            ("nothing", "nothing"),
            ("", ""),
            // Braces that are meant.
            ("{{name}} {{{name}}}", "{name} {nota.txt}"),
            // What a file has wrong stays to be seen.
            ("{nome} {name", "{nome} {name"),
            ("{} {na me} } {", "{} {na me} } {"),
        ] {
            assert_eq!(fill(text, &values), filled, "{text}");
        }
    }

    #[test]
    fn a_value_is_not_read_as_a_text() {
        assert_eq!(fill("{a}{b}", &[("a", &"{b}"), ("b", &"{{")]), "{b}{{");
    }

    #[test]
    fn a_text_fits_the_values_it_asks_for() {
        assert!(fits("{name} cannot be opened: {error}.", &["error", "name"]));
        assert!(fits("{a}{a} {{b}}", &["a"]));
        assert!(fits("no values", &[]));
        // One is missing, one is not asked for, one is written otherwise.
        assert!(!fits("{name}: {error}", &["name"]));
        assert!(!fits("{name}", &["name", "error"]));
        assert!(!fits("{Name}", &["name"]));
        // What `format!` would take and this does not.
        assert!(!fits("{name:02}", &["name"]));
        assert!(!fits("{}", &[]));
        assert!(!fits("{0}", &["name"]));
        // Braces that begin nothing.
        assert!(!fits("{name", &["name"]));
        assert!(!fits("{name} }", &["name"]));
    }

    #[test]
    fn the_names_of_a_text() {
        assert_eq!(names("{b} è {a}, {{c}} {b} {d").collect::<Vec<_>>(), ["b", "a", "b"]);
        assert_eq!(names("").count(), 0);
    }

    #[test]
    fn a_text_with_values_is_a_string() {
        // Values of every kind, a comma at the end, and one that is only
        // borrowed.
        let folder = String::from("/Home");
        let shown = crate::tf!("{count} of {all} in {folder}", count = 1 + 1, all = "3", folder = folder,);
        assert_eq!((shown.as_str(), folder.as_str()), ("2 of 3 in /Home", "/Home"));
    }
}
