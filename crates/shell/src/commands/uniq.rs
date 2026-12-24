//! `uniq`: lines that are there several times in a row, once.

use alloc::format;
use alloc::string::String;
use core::cmp::Ordering;

use duffos_lang::{Word, t};

use super::{Command, More, ended, stored_path};
use crate::Shell;
use crate::chars::{Chars, compare_any_case};
use crate::input::{self, GIVEN, Input, without_end, write_line};
use crate::io::open_output;
use crate::options::{Options, Told, count_of, failed, unexpected};
use crate::output::Output;

pub(super) const UNIQ: Command = Command {
    name: "uniq",
    arguments: t!("[-cdui] [file [to]]"),
    summary: t!("print lines without those that repeat the one before"),
    more: &[
        More::Option("-c", t!("with the number of times each was there")),
        More::Option("-d, -u", t!("only those that were there several times, or only once")),
        More::Option("-i", t!("large and small letters are the same")),
        More::Option(t!("-f <count>"), t!("do not compare the first so many words")),
        More::Option(t!("-s <count>"), t!("nor so many characters behind them")),
        More::Option(t!("-w <count>"), t!("compare no more than so many characters")),
        More::Text(t!("Lines that do not follow each other are found with \"sort | uniq\".")),
    ],
    run: |shell, arguments, output| ended(uniq(shell, arguments, output)),
};

#[derive(Default)]
struct Rules {
    counts: bool,
    only_several: bool,
    only_single: bool,
    any_case: bool,
    words: u64,
    skipped: u64,
    /// How many characters count. `None`: all of them.
    compared: Option<u64>,
}

impl Rules {
    /// The part of a line that counts.
    fn part<'a>(&self, line: &'a [u8]) -> &'a [u8] {
        let mut rest = without_end(line);
        let is_blank = |byte: &u8| matches!(byte, b' ' | b'\t');
        for _ in 0..self.words {
            let word = rest.iter().position(|byte| !is_blank(byte)).unwrap_or(rest.len());
            let end = rest[word..].iter().position(is_blank).map_or(rest.len(), |length| word + length);
            rest = &rest[end..];
            if rest.is_empty() {
                break;
            }
        }
        let end_of = |rest: &[u8], count: u64| {
            let count = usize::try_from(count).unwrap_or(usize::MAX);
            Chars(rest).take(count).map(|(_, bytes)| bytes.len()).sum()
        };
        let from: usize = end_of(rest, self.skipped);
        rest = &rest[from..];
        self.compared.map_or(rest, |count| &rest[..end_of(rest, count)])
    }

    fn are_the_same(&self, first: &[u8], second: &[u8]) -> bool {
        let (first, second) = (self.part(first), self.part(second));
        first == second || self.any_case && compare_any_case(first, second, false) == Ordering::Equal
    }

    fn print(&self, line: &[u8], count: u64, output: &mut Output<'_>) {
        if self.only_several && count < 2 || self.only_single && count > 1 {
            return;
        }
        if self.counts {
            output.text(&format!("{count:>7} "));
        }
        write_line(line, output);
    }
}

fn uniq(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "cduif:s:w:");
    let mut rules = Rules::default();
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'c' => rules.counts = true,
            'd' => rules.only_several = true,
            'u' => rules.only_single = true,
            'i' => rules.any_case = true,
            'f' => rules.words = count_of(letter, value, output)?,
            's' => rules.skipped = count_of(letter, value, output)?,
            _ => rules.compared = Some(count_of(letter, value, output)?),
        }
    }
    let (from, to) = match options.words[..] {
        [] => (None, None),
        [from] => (Some(from), None),
        [from, to] => (Some(from), Some(to)),
        [_, _, extra, ..] => return Err(unexpected(output, extra)),
    };
    let from = input::names(from.as_slice(), output)?[0];
    let mut input = Input::open(shell, from, output).map_err(|error| failed(output, from, &error))?;
    if let Some(to) = to.filter(|to| *to != GIVEN) {
        // Opening it to write would empty it.
        let path = shell.resolve(to).and_then(|path| stored_path(output.env(), &path));
        if let (Some(file), Ok((path, _))) = (&input.file, path)
            && stored_path(output.env(), &file.path).is_ok_and(|(read, _)| read == path)
        {
            return Err(failed(output, to, &Word(t!("a file cannot be written while it is read"))));
        }
        let target = open_output(shell, to, false, output.env()).map_err(|error| failed(output, to, &error))?;
        output.send_to(target);
    }
    let mut last = input.line(output);
    let mut count = 1;
    while let Some(line) = last {
        last = input.line(output);
        if output.stopped() {
            break;
        }
        match &last {
            Some(next) if rules.are_the_same(&line, next) => {
                // Of lines that only count as the same, the first is shown.
                last = Some(line);
                count += 1;
            }
            _ => {
                rules.print(&line, count, output);
                count = 1;
            }
        }
    }
    output.flush();
    Ok(())
}
