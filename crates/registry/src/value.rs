//! Values, and the way they are written as text.
//!
//! | Kind | Written as |
//! |---|---|
//! | yes or no | `yes`, `no` |
//! | number | `42`, `-7` (a whole number that fits 64 bits) |
//! | list | `[first, second, "a third, with a comma"]`, `[]` |
//! | text | `"in quotes"`, or just as it is where that cannot be taken for anything else |
//!
//! Inside quotes `\"` stands for a quote, `\\` for a backslash, `\n` for a
//! line break and `\t` for a tab. Whatever is neither of the first three
//! kinds is text, so a person who writes `colour = Mist` in Notepad is
//! understood; the system itself puts text in quotes whenever leaving them
//! out could change what is read back.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use duffos_lang::{Plain, Say, Speaker, say};
use zeroize::Zeroize;

/// The longest text a value can hold, in bytes.
pub const MAX_TEXT_BYTES: usize = 2048;
/// The most items a list can have.
pub const MAX_ITEMS: usize = 64;
/// The longest item of a list, in bytes.
pub const MAX_ITEM_BYTES: usize = 256;

/// What a key can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Number(i64),
    YesNo(bool),
    List(Vec<String>),
}

/// Why a value is not one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueError {
    /// A text is longer than [`MAX_TEXT_BYTES`].
    TextTooLong,
    /// A list has more than [`MAX_ITEMS`] items.
    TooManyItems,
    /// An item of a list is longer than [`MAX_ITEM_BYTES`].
    ItemTooLong,
    /// A character that cannot be stored: a control character other than a
    /// line break or a tab.
    ControlCharacter,
    /// A quote was opened and never closed.
    UnfinishedText,
    /// A list was opened and never closed.
    UnfinishedList,
    /// A `\` in quotes is followed by something it cannot stand for.
    BadEscape,
    /// Something follows the closing quote or bracket.
    Trailing,
    /// A list has nothing between two commas, or a quote or a bracket in an
    /// item that is not in quotes.
    BadItem,
}

impl Say for ValueError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            ValueError::TextTooLong => say!(to, "the text is longer than {most} bytes", most = Plain(MAX_TEXT_BYTES)),
            ValueError::TooManyItems => say!(to, "the list has more than {most} items", most = Plain(MAX_ITEMS)),
            ValueError::ItemTooLong => say!(to, "an item of the list is longer than {most} bytes", most = Plain(MAX_ITEM_BYTES)),
            ValueError::ControlCharacter => say!(to, "it contains a character that cannot be stored"),
            ValueError::UnfinishedText => say!(to, "the closing quote is missing"),
            ValueError::UnfinishedList => say!(to, "the closing bracket is missing"),
            ValueError::BadEscape => say!(to, "in quotes, a backslash can only stand before \", \\, n or t"),
            ValueError::Trailing => say!(to, "something follows the end of the value"),
            ValueError::BadItem => say!(to, "an item of the list is empty, or needs quotes"),
        }
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

fn storable(text: &str) -> bool {
    !text
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
}

/// Reads a text in quotes, from behind the opening quote on. Returns the
/// text and what follows the closing quote.
fn quoted(rest: &str) -> Result<(String, &str), ValueError> {
    let mut text = String::new();
    let mut chars = rest.char_indices();
    while let Some((index, ch)) = chars.next() {
        match ch {
            '"' => return Ok((text, &rest[index + 1..])),
            '\\' => match chars.next() {
                Some((_, '"')) => text.push('"'),
                Some((_, '\\')) => text.push('\\'),
                Some((_, 'n')) => text.push('\n'),
                Some((_, 't')) => text.push('\t'),
                Some(_) => return Err(ValueError::BadEscape),
                None => return Err(ValueError::UnfinishedText),
            },
            other => text.push(other),
        }
    }
    Err(ValueError::UnfinishedText)
}

/// Reads a list, from behind the opening bracket on.
fn list(rest: &str) -> Result<Vec<String>, ValueError> {
    let mut items = Vec::new();
    let mut rest = rest.trim_start();
    if let Some(after) = rest.strip_prefix(']') {
        return if after.trim().is_empty() {
            Ok(items)
        } else {
            Err(ValueError::Trailing)
        };
    }
    loop {
        rest = rest.trim_start();
        let item = if let Some(inner) = rest.strip_prefix('"') {
            let (text, after) = quoted(inner)?;
            rest = after.trim_start();
            text
        } else {
            let end = rest.find([',', ']']).ok_or(ValueError::UnfinishedList)?;
            let bare = rest[..end].trim();
            if bare.is_empty() || bare.contains(['"', '[']) {
                return Err(ValueError::BadItem);
            }
            rest = &rest[end..];
            String::from(bare)
        };
        if items.len() == MAX_ITEMS {
            return Err(ValueError::TooManyItems);
        }
        items.push(item);
        if let Some(after) = rest.strip_prefix(',') {
            rest = after;
        } else if let Some(after) = rest.strip_prefix(']') {
            return if after.trim().is_empty() {
                Ok(items)
            } else {
                Err(ValueError::Trailing)
            };
        } else if rest.is_empty() {
            return Err(ValueError::UnfinishedList);
        } else {
            // Something between a closing quote and the next comma.
            return Err(ValueError::BadItem);
        }
    }
}

/// A whole number as the registry writes one: digits, with a sign in front
/// if need be. `None` for anything else, also for digits that do not fit.
fn number(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.strip_prefix('+').unwrap_or(text).parse().ok()
}

impl Value {
    /// Reads a value from its text.
    pub fn parse(text: &str) -> Result<Value, ValueError> {
        let text = text.trim();
        let value = if let Some(rest) = text.strip_prefix('"') {
            let (inner, after) = quoted(rest)?;
            if !after.trim().is_empty() {
                return Err(ValueError::Trailing);
            }
            Value::Text(inner)
        } else if let Some(rest) = text.strip_prefix('[') {
            Value::List(list(rest)?)
        } else if text.eq_ignore_ascii_case("yes") {
            Value::YesNo(true)
        } else if text.eq_ignore_ascii_case("no") {
            Value::YesNo(false)
        } else if let Some(number) = number(text) {
            Value::Number(number)
        } else {
            Value::Text(String::from(text))
        };
        value.check()?;
        Ok(value)
    }

    /// Writes over the texts of a value that nobody may know, before its memory is given back.
    pub fn wipe(&mut self) {
        match self {
            Value::Text(text) => text.zeroize(),
            Value::List(items) => items.iter_mut().for_each(Zeroize::zeroize),
            Value::Number(_) | Value::YesNo(_) => {}
        }
    }

    /// Whether the value can be stored: it is within the limits and holds
    /// no character the text of a registry file cannot carry.
    pub fn check(&self) -> Result<(), ValueError> {
        match self {
            Value::Text(text) if text.len() > MAX_TEXT_BYTES => Err(ValueError::TextTooLong),
            Value::Text(text) if !storable(text) => Err(ValueError::ControlCharacter),
            Value::List(items) if items.len() > MAX_ITEMS => Err(ValueError::TooManyItems),
            Value::List(items) if items.iter().any(|item| item.len() > MAX_ITEM_BYTES) => {
                Err(ValueError::ItemTooLong)
            }
            Value::List(items) if !items.iter().all(|item| storable(item)) => {
                Err(ValueError::ControlCharacter)
            }
            _ => Ok(()),
        }
    }

    /// What kind of value it is, in words.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Text(_) => "text",
            Value::Number(_) => "number",
            Value::YesNo(_) => "yes or no",
            Value::List(_) => "list",
        }
    }

    /// The text, if the value is one.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The number, if the value is one.
    pub fn as_number(&self) -> Option<i64> {
        match self {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// Yes or no, if the value is that.
    pub fn as_yes_no(&self) -> Option<bool> {
        match self {
            Value::YesNo(flag) => Some(*flag),
            _ => None,
        }
    }

    /// The items, if the value is a list.
    pub fn as_list(&self) -> Option<&[String]> {
        match self {
            Value::List(items) => Some(items),
            _ => None,
        }
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::Text(String::from(text))
    }
}

impl From<bool> for Value {
    fn from(flag: bool) -> Self {
        Value::YesNo(flag)
    }
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Value::Number(number)
    }
}

/// Writes a text in quotes.
fn write_quoted(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    f.write_char('"')?;
    for ch in text.chars() {
        match ch {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\t' => f.write_str("\\t")?,
            other => f.write_char(other)?,
        }
    }
    f.write_char('"')
}

/// Whether a text reads back as the same text when it is written without
/// quotes.
fn plain_as_value(text: &str) -> bool {
    !text.is_empty()
        && !text.chars().any(char::is_control)
        && matches!(Value::parse(text), Ok(Value::Text(read)) if read == text)
}

/// The same for an item of a list.
fn plain_as_item(item: &str) -> bool {
    !item.is_empty()
        && item.trim() == item
        && !item
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, ',' | '[' | ']' | '"'))
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Text(text) if plain_as_value(text) => f.write_str(text),
            Value::Text(text) => write_quoted(f, text),
            Value::Number(number) => write!(f, "{number}"),
            Value::YesNo(true) => f.write_str("yes"),
            Value::YesNo(false) => f.write_str("no"),
            Value::List(items) => {
                f.write_char('[')?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    if plain_as_item(item) {
                        f.write_str(item)?;
                    } else {
                        write_quoted(f, item)?;
                    }
                }
                f.write_char(']')
            }
        }
    }
}
