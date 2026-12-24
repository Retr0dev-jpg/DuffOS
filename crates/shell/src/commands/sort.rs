//! `sort`: puts lines in order.

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::ops::Range;

use duffos_lang::{Plain, said, t};

use super::{Command, More, ended};
use crate::Shell;
use crate::chars::{Chars, compare_any_case};
use crate::input::{self, Input, without_end};
use crate::io::open_output;
use crate::memory::NO_MEMORY;
use crate::options::{Options, Told, failed, unexpected, wrong};
use crate::output::{FAILED, Output, WRONG_CALL};

pub(super) const SORT: Command = Command {
    name: "sort",
    arguments: t!("[-nrufb] [-k <word>] [file]..."),
    summary: t!("print the lines of files in the order of the alphabet"),
    more: &[
        More::Option("-n", t!("in the order of the numbers they begin with")),
        More::Option("-r", t!("the other way round")),
        More::Option("-u", t!("lines that are the same only once")),
        More::Option("-f", t!("large and small letters are the same")),
        More::Option("-b", t!("blanks at the beginning do not count")),
        More::Option(
            t!("-k <from>[,<to>]"),
            t!("look at these words only: -k 2 from the second on, -k 2,2 at the second alone, -k 2.3 from its \
                third character on; with n, r, f or b behind it, that is for this one: -k 3nr"),
        ),
        More::Option(t!("-t <sign>"), t!("what stands between two words: -t , (blanks otherwise)")),
        More::Option("-s", t!("lines that count as the same stay in the order they had")),
        More::Option("-c", t!("only say whether the lines are in order")),
        More::Option(t!("-o <file>"), t!("write to this file, which may be one of those that are read")),
    ],
    run: |shell, arguments, output| ended(sort(shell, arguments, output)),
};

/// What a line takes in the list of all, beyond its text: its place, and
/// room for putting it into another one.
const LINE_BYTES: usize = 2 * size_of::<Range<usize>>();

/// How two parts of lines are compared.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Rules {
    numbers: bool,
    reverse: bool,
    any_case: bool,
    /// Blanks in front of the part do not count, for its beginning and for
    /// its end.
    no_blanks: [bool; 2],
}

impl Rules {
    /// Switches on what a letter stands for. `false` if there is no such one.
    fn switch(&mut self, letter: char, ends: Range<usize>) -> bool {
        match letter {
            'n' => self.numbers = true,
            'r' => self.reverse = true,
            'f' => self.any_case = true,
            'b' => self.no_blanks[ends].fill(true),
            _ => return false,
        }
        true
    }
}

/// A place in a line: behind so many words, and behind so many characters of
/// the next one.
#[derive(Clone, Copy, Default)]
struct Mark {
    words: usize,
    characters: usize,
}

/// A part of a line that is looked at.
#[derive(Clone, Copy)]
struct Part {
    from: Mark,
    /// `None`: up to the end of the line. Without characters it is the end of
    /// the last word.
    to: Option<Mark>,
    rules: Rules,
}

#[derive(Default)]
struct Order {
    parts: Vec<Part>,
    /// What stands between two words. `None`: blanks, which belong to the
    /// word behind them.
    apart: Option<u8>,
    rules: Rules,
    /// What counts as the same is left in its order.
    stable: bool,
    unique: bool,
}

fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

/// The number of bytes from `at` on for which this holds.
fn run(line: &[u8], at: usize, holds: impl Fn(u8) -> bool) -> usize {
    line[at..].iter().take_while(|&&byte| holds(byte)).count()
}

impl Order {
    /// Goes on behind the next word. With `whole`, what stands behind it is
    /// left behind as well.
    fn behind_a_word(&self, line: &[u8], mut at: usize, whole: bool) -> usize {
        match self.apart {
            Some(sign) => {
                at += run(line, at, |byte| byte != sign);
                at + usize::from(whole && at < line.len())
            }
            None => {
                at += run(line, at, is_blank);
                at + run(line, at, |byte| !is_blank(byte))
            }
        }
    }

    fn part_of<'a>(&self, line: &'a [u8], part: &Part) -> &'a [u8] {
        // Numbers can be read from a file, and be larger than any line.
        let words = |mark: &Mark| mark.words.min(line.len() + 1);
        let behind = |at: usize, count: usize| {
            at + Chars(&line[at..]).take(count).map(|(_, bytes)| bytes.len()).sum::<usize>()
        };
        let mut start = 0;
        for _ in 0..words(&part.from) {
            start = self.behind_a_word(line, start, true);
        }
        if part.rules.no_blanks[0] {
            start += run(line, start, is_blank);
        }
        start = behind(start, part.from.characters);
        let end = match &part.to {
            None => line.len(),
            Some(mark) if mark.characters == 0 => {
                let mut end = 0;
                for left in (0..=words(mark)).rev() {
                    end = self.behind_a_word(line, end, left > 0);
                }
                end
            }
            Some(mark) => {
                let mut end = 0;
                for _ in 0..words(mark) {
                    end = self.behind_a_word(line, end, true);
                }
                if part.rules.no_blanks[1] {
                    end += run(line, end, is_blank);
                }
                behind(end, mark.characters)
            }
        };
        &line[start..end.max(start)]
    }

    /// Compares two lines by what is to be looked at.
    fn compare_parts(&self, first: &[u8], second: &[u8]) -> Ordering {
        for part in &self.parts {
            let (first, second) = (self.part_of(first, part), self.part_of(second, part));
            let order = if part.rules.numbers {
                compare_numbers(first, second)
            } else if part.rules.any_case {
                compare_any_case(first, second, true)
            } else {
                first.cmp(second)
            };
            if order != Ordering::Equal {
                return if part.rules.reverse { order.reverse() } else { order };
            }
        }
        Ordering::Equal
    }

    /// Compares two lines. Where the parts are the same, the whole lines
    /// decide, so that the order never depends on the one there was.
    fn compare(&self, first: &[u8], second: &[u8]) -> Ordering {
        let order = self.compare_parts(first, second);
        if order != Ordering::Equal || (self.stable || self.unique) && !self.parts.is_empty() {
            return order;
        }
        let order = first.cmp(second);
        if self.rules.reverse { order.reverse() } else { order }
    }

    /// Whether one of two lines is enough.
    fn are_the_same(&self, first: &[u8], second: &[u8]) -> bool {
        if self.parts.is_empty() { first == second } else { self.compare_parts(first, second) == Ordering::Equal }
    }
}

/// A number at the beginning of a text: its sign, the digits in front of the
/// point without zeros at the beginning, and those behind it without zeros
/// at the end. It can be as long as it likes.
fn number(text: &[u8]) -> (bool, &[u8], &[u8]) {
    let text = &text[run(text, 0, is_blank)..];
    let (minus, text) = match text.strip_prefix(b"-") {
        Some(text) => (true, text),
        None => (false, text),
    };
    let (whole, rest) = text.split_at(run(text, 0, |byte| byte.is_ascii_digit()));
    let part = rest.strip_prefix(b".").unwrap_or_default();
    let part = &part[..run(part, 0, |byte| byte.is_ascii_digit())];
    let whole = &whole[run(whole, 0, |byte| byte == b'0')..];
    let part = &part[..part.iter().rposition(|&byte| byte != b'0').map_or(0, |last| last + 1)];
    // There is only one zero.
    (minus && !(whole.is_empty() && part.is_empty()), whole, part)
}

fn compare_numbers(first: &[u8], second: &[u8]) -> Ordering {
    let (minus, whole, part) = number(first);
    let (other_minus, other_whole, other_part) = number(second);
    if minus != other_minus {
        return other_minus.cmp(&minus);
    }
    let size = whole.len().cmp(&other_whole.len()).then_with(|| whole.cmp(other_whole)).then_with(|| part.cmp(other_part));
    if minus { size.reverse() } else { size }
}

/// Reads the number at the beginning of a text, and what is behind it.
fn leading_number(text: &str) -> Option<(usize, &str)> {
    let digits = text.len() - text.trim_start_matches(|ch: char| ch.is_ascii_digit()).len();
    let (digits, rest) = text.split_at(digits);
    // What is too long for a number is behind every line.
    (!digits.is_empty()).then(|| (digits.parse().unwrap_or(usize::MAX), rest))
}

/// Reads what stands behind `-k`.
fn read_part(text: &str) -> Option<Part> {
    let mut rules = Rules::default();
    let mut mark = |text: &str, is_end: bool| {
        let (words, mut rest) = leading_number(text)?;
        let mut mark = Mark {
            words: words.checked_sub(1)?,
            characters: 0,
        };
        if let Some(behind) = rest.strip_prefix('.') {
            (mark.characters, rest) = leading_number(behind)?;
            if !is_end {
                mark.characters = mark.characters.checked_sub(1)?;
            }
        }
        let end = usize::from(is_end);
        rest.chars().all(|letter| rules.switch(letter, end..end + 1)).then_some(mark)
    };
    let (from, to) = match text.split_once(',') {
        Some((from, to)) => (mark(from, false)?, Some(mark(to, true)?)),
        None => (mark(text, false)?, None),
    };
    Some(Part { from, to, rules })
}

fn sort(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "nrufbk:t:sco:");
    let mut order = Order::default();
    let mut only_check = false;
    let mut to = None;
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'k' => match read_part(value) {
                Some(part) => order.parts.push(part),
                None => return Err(wrong(output, &said!("-k: \"{value}\" names no words", value = Plain(value)))),
            },
            't' => match value.as_bytes() {
                [sign] => order.apart = Some(*sign),
                b"\\t" => order.apart = Some(b'\t'),
                _ => return Err(wrong(output, &said!("-t: \"{value}\" is not one sign", value = Plain(value)))),
            },
            'u' => order.unique = true,
            's' => order.stable = true,
            'c' => only_check = true,
            'o' => to = Some(value),
            letter => {
                order.rules.switch(letter, 0..2);
            }
        }
    }
    // What is said once for all is for the parts that say nothing.
    let rules = order.rules;
    for part in order.parts.iter_mut().filter(|part| part.rules == Rules::default()) {
        part.rules = rules;
    }
    if order.parts.is_empty() && (Rules { reverse: false, ..rules }) != Rules::default() {
        order.parts.push(Part {
            from: Mark::default(),
            to: None,
            rules,
        });
    }
    let names = input::names(&options.words, output)?;
    if only_check {
        return check(shell, &order, &names, output);
    }

    // All lines one behind the other, and where each of them is.
    let mut room = shell.memory.hold(0);
    let mut text: Vec<u8> = Vec::new();
    let mut lines: Vec<Range<usize>> = Vec::new();
    for name in names {
        let mut input = Input::open(shell, name, output).map_err(|error| failed(output, name, &error))?;
        while let Some(line) = input.line(output) {
            let line = without_end(&line);
            if !room.take(line.len() + LINE_BYTES) {
                return Err(failed(output, name, &NO_MEMORY));
            }
            let start = text.len();
            text.extend_from_slice(line);
            lines.push(start..text.len());
        }
        // Half of the lines in order are of no use to anyone.
        if output.status() != 0 || output.stopped() {
            return Err(Told);
        }
    }
    lines.sort_by(|first, second| order.compare(&text[first.clone()], &text[second.clone()]));
    if order.unique {
        lines.dedup_by(|line, before| order.are_the_same(&text[before.clone()], &text[line.clone()]));
    }

    if let Some(to) = to {
        let target = open_output(shell, to, false, output.env()).map_err(|error| failed(output, to, &error))?;
        output.send_to(target);
    }
    for (index, line) in lines.into_iter().enumerate() {
        if index.is_multiple_of(super::LINES_PER_CHECK) && output.stopped() {
            break;
        }
        output.bytes(&text[line]);
        output.bytes(b"\n");
    }
    output.flush();
    Ok(())
}

/// Says which line is the first that is not where it belongs.
fn check(shell: &Shell, order: &Order, names: &[&str], output: &mut Output<'_>) -> Result<(), Told> {
    let [name] = names else {
        return Err(unexpected(output, names[1]));
    };
    let mut input = Input::open(shell, name, output).map_err(|error| failed(output, name, &error))?;
    let mut before: Option<Vec<u8>> = None;
    let mut number = 0;
    while let Some(line) = input.line(output) {
        number += 1;
        if let Some(before) = &before {
            let (before, line) = (without_end(before), without_end(&line));
            let right = match order.compare(before, line) {
                Ordering::Less => true,
                Ordering::Equal => !order.unique,
                Ordering::Greater => false,
            };
            if !right {
                let line = String::from_utf8_lossy(line);
                output.error(name, &said!("line {number} is not in order: {line}", number = Plain(number), line = Plain(line)));
                output.set_status(FAILED);
                return Ok(());
            }
        }
        before = Some(line);
    }
    if output.status() != 0 {
        output.set_status(WRONG_CALL);
    }
    Ok(())
}
