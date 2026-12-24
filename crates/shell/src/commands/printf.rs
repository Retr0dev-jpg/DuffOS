//! `printf`: prints text in a form that is given.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::{Plain, Word, said, t};

use super::{Command, More, ended};
use crate::arith;
use crate::decimal::Decimal;
use crate::input::PIECE_BYTES;
use crate::options::{Options, Told, wrong};
use crate::output::Output;

pub(super) const PRINTF: Command = Command {
    name: "printf",
    arguments: t!("<form> [word]..."),
    summary: t!("print words in a form: printf '%s is %d\\n' x 5"),
    more: &[
        More::Option("%s", t!("a word as it is")),
        More::Option("%b", t!("a word in which \\n and so on count too")),
        More::Option("%d", t!("a whole number")),
        More::Option("%x, %X, %o", t!("hexadecimal, octal")),
        More::Option("%f", t!("a number with a point")),
        More::Option("%c", t!("the first letter of a word")),
        More::Option("%%", t!("a percent sign")),
        More::Text(t!(
            "Behind the % can stand how long it has to be: %5d, with zeros in front %05d, on the left %-5s; and \
             how many places or letters: %.2f, %.3s. A * takes that from the next word. If more words are there, \
             the form is used again."
        )),
        More::Text(t!("\\n is a new line, \\t a tab, \\\\ a \\, \\x41 and \\101 are an A, \\c is the end.")),
    ],
    run: |_, arguments, output| ended(printf(arguments, output)),
};

/// The longest a word is made. What is longer was not meant.
const MAX_WIDTH: usize = 4096;

/// How one word is to be printed.
#[derive(Default)]
struct Form {
    left: bool,
    zeros: bool,
    plus: bool,
    blank: bool,
    /// Hexadecimal and octal numbers say what they are.
    marked: bool,
    width: usize,
    places: Option<usize>,
}

/// Reads one character behind a `\`. `None` for `\c`: nothing comes behind
/// that. With `zero`, octal numbers have a zero in front, which does not
/// count as a digit.
fn escaped<'a>(rest: &'a str, zero: bool, to: &mut Vec<u8>) -> Option<&'a str> {
    let digits = |text: &'a str, base: u32, most: usize| {
        let length = text.chars().take(most).take_while(|digit| digit.is_digit(base)).count();
        let (digits, rest) = text.split_at(length);
        (u32::from_str_radix(digits, base).ok(), rest)
    };
    let mut signs = rest.chars();
    let sign = signs.next();
    let behind = signs.as_str();
    let byte = match sign {
        Some('n') => b'\n',
        Some('t') => b'\t',
        Some('r') => b'\r',
        Some('a') => 7,
        Some('b') => 8,
        Some('e') => 27,
        Some('f') => 12,
        Some('v') => 11,
        Some('\\') => b'\\',
        Some('"') => b'"',
        Some('c') => return None,
        Some('x') if let (Some(byte), rest) = digits(behind, 16, 2) => {
            to.push(byte as u8);
            return Some(rest);
        }
        Some('u') if let (Some(number), rest) = digits(behind, 16, 4) => {
            let ch = char::from_u32(number).unwrap_or(char::REPLACEMENT_CHARACTER);
            to.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
            return Some(rest);
        }
        Some('0'..='7') => {
            let (number, rest) = digits(if zero { rest.strip_prefix('0').unwrap_or(rest) } else { rest }, 8, 3);
            to.push(number.unwrap_or(0) as u8);
            return Some(rest);
        }
        // Anything else stands for itself.
        _ => {
            to.push(b'\\');
            return Some(rest);
        }
    };
    to.push(byte);
    Some(behind)
}

/// Reads a text with such characters in it. `false` if a `\c` ended it.
fn unescape(mut text: &str, to: &mut Vec<u8>) -> bool {
    while let Some((plain, rest)) = text.split_once('\\') {
        to.extend_from_slice(plain.as_bytes());
        match escaped(rest, true, to) {
            Some(rest) => text = rest,
            None => return false,
        }
    }
    to.extend_from_slice(text.as_bytes());
    true
}

/// The number that a word stands for, and whether it is one: with something
/// behind it that is no digit, what is in front of that still counts. With a
/// quote in front of a letter it is the number of the letter, and nothing at
/// all is zero.
fn whole_number(word: &str) -> (i64, bool) {
    let word = word.trim_start();
    if let Some(letter) = word.strip_prefix(['\'', '"']) {
        return (letter.chars().next().map_or(0, |letter| letter as i64), true);
    }
    if word.is_empty() {
        return (0, true);
    }
    match arith::number(word) {
        Some(number) => (number, true),
        None => {
            let behind = word.trim_start_matches(['-', '+']).trim_start_matches(|ch: char| ch.is_ascii_digit());
            (arith::number(&word[..word.len() - behind.len()]).unwrap_or(0), false)
        }
    }
}

impl Form {
    /// Makes the text as long as it has to be. `front` is what stays in front
    /// of the zeros: the sign, or what the number is.
    fn fill(&self, front: &str, text: &[u8], zeros: bool, to: &mut Vec<u8>) {
        let length = front.chars().count() + String::from_utf8_lossy(text).chars().count();
        let missing = self.width.saturating_sub(length);
        let fill = |byte: u8, to: &mut Vec<u8>| to.resize(to.len() + missing, byte);
        if !self.left && !zeros {
            fill(b' ', to);
        }
        to.extend_from_slice(front.as_bytes());
        if !self.left && zeros {
            fill(b'0', to);
        }
        to.extend_from_slice(text);
        if self.left {
            fill(b' ', to);
        }
    }

    fn sign(&self, minus: bool) -> &'static str {
        match (minus, self.plus, self.blank) {
            (true, ..) => "-",
            (_, true, _) => "+",
            (_, _, true) => " ",
            _ => "",
        }
    }

    fn whole_number(&self, number: i64, kind: char, to: &mut Vec<u8>) {
        let (front, mut digits) = match kind {
            'x' => (if self.marked && number != 0 { "0x" } else { "" }, format!("{number:x}")),
            'X' => (if self.marked && number != 0 { "0X" } else { "" }, format!("{number:X}")),
            'o' => ("", format!("{number:o}")),
            'u' => ("", format!("{}", number as u64)),
            _ => (self.sign(number < 0), format!("{}", number.unsigned_abs())),
        };
        if let Some(places) = self.places {
            // So many digits, and none for a zero that needs none.
            digits = if places == 0 && number == 0 { String::new() } else { format!("{digits:0>places$}") };
        }
        if kind == 'o' && self.marked && !digits.starts_with('0') {
            digits.insert(0, '0');
        }
        self.fill(front, digits.as_bytes(), self.zeros && self.places.is_none(), to);
    }

    /// `false` if the word is no number.
    fn number_with_a_point(&self, word: &str, to: &mut Vec<u8>) -> bool {
        let read = if word.is_empty() { Decimal::parse("0") } else { Decimal::parse(word) };
        let places = self.places.unwrap_or(6);
        // Zeros are added to the text, where they take no room in a number.
        let number = read.and_then(|number| number.with_places(number.places.min(places as u32)));
        let is_number = number.is_some();
        let number = number.unwrap_or(Decimal { digits: 0, places: 0 });
        let mut text = number.text();
        if places > number.places as usize {
            text.push_str(if number.places == 0 { "." } else { "" });
            text.push_str(&"0".repeat(places - number.places as usize));
        }
        self.fill(self.sign(number.digits < 0 || word.starts_with('-') && is_number), text.as_bytes(), self.zeros, to);
        is_number
    }
}

/// Hands out the words one after the other.
struct Words<'a> {
    words: &'a [&'a str],
    /// One was asked for.
    used: bool,
}

impl<'a> Words<'a> {
    /// The next one. Nothing, if there are no more.
    fn next(&mut self) -> &'a str {
        self.used = true;
        match self.words {
            [first, rest @ ..] => {
                self.words = rest;
                first
            }
            [] => "",
        }
    }

}

/// Reads what stands between a `%` and its letter. `None` if a word would
/// become too long.
fn read_form<'a>(mut rest: &'a str, words: &mut Words<'_>) -> Option<(Form, &'a str)> {
    let mut form = Form::default();
    loop {
        match rest.as_bytes().first() {
            Some(b'-') => form.left = true,
            Some(b'0') => form.zeros = true,
            Some(b'+') => form.plus = true,
            Some(b' ') => form.blank = true,
            Some(b'#') => form.marked = true,
            _ => break,
        }
        rest = &rest[1..];
    }
    let mut number = |rest: &mut &'a str| {
        if let Some(behind) = rest.strip_prefix('*') {
            *rest = behind;
            return Some(whole_number(words.next()).0);
        }
        let digits = rest.len() - rest.trim_start_matches(|ch: char| ch.is_ascii_digit()).len();
        let (text, behind) = rest.split_at(digits);
        *rest = behind;
        (!text.is_empty()).then(|| text.parse().unwrap_or(i64::MAX))
    };
    let width = number(&mut rest).unwrap_or(0);
    form.left |= width < 0;
    form.width = width.unsigned_abs() as usize;
    if let Some(behind) = rest.strip_prefix('.') {
        rest = behind;
        // A number below zero is as good as none.
        form.places = usize::try_from(number(&mut rest).unwrap_or(0)).ok();
    }
    (form.width.max(form.places.unwrap_or(0)) <= MAX_WIDTH).then_some((form, rest))
}

fn printf(arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    // What begins with a "-" behind the form is a word to be printed.
    let mut options = Options::new(&arguments[..arguments.len().min(1)], "");
    while options.next(output)?.is_some() {}
    let mut arguments = &arguments[arguments.len().min(1)..];
    let form = match options.words.pop() {
        Some(form) => form,
        // There was a "--".
        None => match arguments.split_first() {
            Some((form, rest)) => {
                arguments = rest;
                form.as_str()
            }
            None => return Err(wrong(output, &Word(t!("missing form")))),
        },
    };
    let all: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let mut words = Words { words: &all, used: false };
    loop {
        words.used = false;
        if !print_once(form, &mut words, output)? || words.words.is_empty() || !words.used || output.stopped() {
            return Ok(());
        }
    }
}

/// Goes through the form once. `false` if that was to be the end.
fn print_once(form: &str, words: &mut Words<'_>, output: &mut Output<'_>) -> Result<bool, Told> {
    let mut to = Vec::new();
    let mut rest = form;
    let mut goes_on = true;
    while goes_on && let Some(at) = rest.find(['%', '\\']) {
        // Every few letters of the form can stand for thousands.
        if to.len() >= PIECE_BYTES {
            output.bytes(&core::mem::take(&mut to));
        }
        let (plain, behind) = rest.split_at(at);
        to.extend_from_slice(plain.as_bytes());
        if let Some(behind) = behind.strip_prefix('\\') {
            match escaped(behind, false, &mut to) {
                Some(behind) => rest = behind,
                None => goes_on = false,
            }
            continue;
        }
        let Some((form, behind)) = read_form(&behind[1..], words) else {
            output.bytes(&to);
            return Err(wrong(output, &said!("no word is made longer than {max_width} characters", max_width = Plain(MAX_WIDTH))));
        };
        let mut signs = behind.chars();
        let kind = signs.next();
        rest = signs.as_str();
        let first = |text: &str, count: Option<usize>| {
            let end = count.and_then(|count| text.char_indices().nth(count)).map_or(text.len(), |(at, _)| at);
            String::from(&text[..end])
        };
        match kind {
            Some('%') => to.push(b'%'),
            Some('s') => form.fill("", first(words.next(), form.places).as_bytes(), false, &mut to),
            Some('c') => form.fill("", first(words.next(), Some(1)).as_bytes(), false, &mut to),
            Some('b') => {
                let mut text = Vec::new();
                goes_on = unescape(words.next(), &mut text);
                form.fill("", &text, false, &mut to);
            }
            Some(kind @ ('d' | 'i' | 'u' | 'x' | 'X' | 'o' | 'f' | 'F')) => {
                let word = words.next();
                let is_number = if matches!(kind, 'f' | 'F') {
                    form.number_with_a_point(word, &mut to)
                } else {
                    let (number, is_number) = whole_number(word);
                    form.whole_number(number, kind, &mut to);
                    is_number
                };
                if !is_number {
                    // What comes in front of it stands there already.
                    output.bytes(&core::mem::take(&mut to));
                    output.error(word, &Word(t!("is no number of this kind")));
                }
            }
            Some(kind) => {
                output.bytes(&to);
                return Err(wrong(output, &said!("%{kind} is not known here", kind = Plain(kind))));
            }
            None => {
                output.bytes(&to);
                return Err(wrong(output, &Word(t!("nothing stands behind the last %"))));
            }
        }
    }
    if goes_on {
        to.extend_from_slice(rest.as_bytes());
    }
    output.bytes(&to);
    Ok(goes_on)
}
