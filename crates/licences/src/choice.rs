//! What a `Cargo.toml` says about the licence of a crate, as in `(MIT OR Apache-2.0) AND Unicode-3.0`
//! (<https://spdx.org/licenses>), and which of them DuffOS takes the crate under.

use crate::known::{KNOWN, Known};

/// What stands in the field `license`.
#[derive(Debug, PartialEq)]
pub enum Expression {
    /// One licence by its name. An exception from it is a part of the name: nobody has looked
    /// at the licence by itself then.
    One(String),
    /// Whoever uses the crate chooses.
    Any(Vec<Expression>),
    /// All of them hold, each for something in the crate.
    All(Vec<Expression>),
}

impl Expression {
    /// Reads it. `None` if it makes no sense.
    pub fn parse(text: &str) -> Option<Self> {
        // Before there was such a language people wrote a stroke for "or".
        let text = text.replace('/', " OR ").replace('(', " ( ").replace(')', " ) ");
        let mut words = text.split_whitespace().peekable();
        let read = any(&mut words)?;
        words.next().is_none().then_some(read)
    }

    /// The names of all licences in it, chosen or not.
    pub fn names(&self) -> Vec<&str> {
        match self {
            Expression::One(id) => vec![id],
            Expression::Any(more) | Expression::All(more) => more.iter().flat_map(Self::names).collect(),
        }
    }

    /// The licences that DuffOS takes the crate under: where there is a choice, those that stand
    /// first in [`KNOWN`]. Only those count that `is_there` says yes to.
    pub fn choose(&self, is_there: &impl Fn(&Known) -> bool) -> Option<Vec<&'static Known>> {
        match self {
            Expression::One(id) => KNOWN.iter().find(|known| known.id == id && is_there(known)).map(|known| vec![known]),
            Expression::All(all) => {
                let chosen: Option<Vec<_>> = all.iter().map(|one| one.choose(is_there)).collect();
                chosen.map(|chosen| chosen.concat())
            }
            Expression::Any(any) => {
                let place = |known: &Known| KNOWN.iter().position(|other| other.id == known.id);
                let choices = any.iter().filter_map(|one| one.choose(is_there));
                choices.min_by_key(|chosen| chosen.iter().map(|known| place(known)).max())
            }
        }
    }
}

type Words<'a> = std::iter::Peekable<std::str::SplitWhitespace<'a>>;

fn any(words: &mut Words<'_>) -> Option<Expression> {
    joined(words, "OR", all, Expression::Any)
}

fn all(words: &mut Words<'_>) -> Option<Expression> {
    joined(words, "AND", one, Expression::All)
}

/// Reads one or more with this word between them.
fn joined(
    words: &mut Words<'_>,
    between: &str,
    read: fn(&mut Words<'_>) -> Option<Expression>,
    join: fn(Vec<Expression>) -> Expression,
) -> Option<Expression> {
    let mut found = vec![read(words)?];
    while words.next_if_eq(&between).is_some() {
        found.push(read(words)?);
    }
    if found.len() == 1 { found.pop() } else { Some(join(found)) }
}

fn one(words: &mut Words<'_>) -> Option<Expression> {
    match words.next()? {
        "(" => {
            let inside = any(words)?;
            (words.next() == Some(")")).then_some(inside)
        }
        ")" | "AND" | "OR" | "WITH" => None,
        id => Some(Expression::One(match words.next_if_eq(&"WITH") {
            Some(_) => format!("{id} WITH {}", words.next()?),
            None => id.into(),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The licences chosen of an expression where these have a text.
    fn chosen(text: &str, there: &[&str]) -> Option<Vec<&'static str>> {
        let chosen = Expression::parse(text).unwrap().choose(&|known| there.contains(&known.id))?;
        Some(chosen.iter().map(|known| known.id).collect())
    }

    #[test]
    fn the_short_one_is_taken_that_has_a_text() {
        assert_eq!(chosen("Apache-2.0 OR MIT", &["MIT", "Apache-2.0"]), Some(vec!["MIT"]));
        assert_eq!(chosen("MIT/Apache-2.0", &["MIT", "Apache-2.0"]), Some(vec!["MIT"]));
        assert_eq!(chosen("Apache-2.0 OR ISC OR MIT", &["Apache-2.0", "ISC"]), Some(vec!["ISC"]));
        assert_eq!(chosen("MIT OR Apache-2.0 OR LGPL-2.1-or-later", &["MIT"]), Some(vec!["MIT"]));
        assert_eq!(chosen("(MIT OR Apache-2.0) AND Unicode-3.0", &["MIT", "Unicode-3.0"]), Some(vec!["MIT", "Unicode-3.0"]));
        assert_eq!(chosen("MIT AND BSD-3-Clause OR ISC", &["MIT", "BSD-3-Clause", "ISC"]), Some(vec!["ISC"]));
    }

    #[test]
    fn what_nobody_has_looked_at_is_not_taken() {
        // No text, not on the list, and another licence for having an exception.
        assert_eq!(chosen("MIT", &[]), None);
        assert_eq!(chosen("LGPL-2.1-or-later", &["LGPL-2.1-or-later"]), None);
        assert_eq!(chosen("Apache-2.0 WITH LLVM-exception", &["Apache-2.0"]), None);
        // Where all of them hold, one is not enough.
        assert_eq!(chosen("MIT AND Unicode-3.0", &["MIT"]), None);
    }

    #[test]
    fn all_that_are_named_are_told() {
        let names = |text: &str| Expression::parse(text).unwrap().names().join(", ");
        assert_eq!(names("(MIT OR Apache-2.0 WITH LLVM-exception) AND Unicode-3.0"), "MIT, Apache-2.0 WITH LLVM-exception, Unicode-3.0");
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for wrong in ["", "MIT Apache-2.0", "(MIT", "MIT)", "OR MIT", "MIT OR", "MIT AND OR ISC", "MIT WITH", "()"] {
            assert_eq!(Expression::parse(wrong), None, "{wrong}");
        }
    }
}
