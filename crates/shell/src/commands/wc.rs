//! `wc`: how many lines, words and bytes there are.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_lang::t;

use super::{Command, More, ended};
use crate::Shell;
use crate::chars::Chars;
use crate::input::{self, Input, PIECE_BYTES};
use crate::options::{Options, Told};
use crate::output::Output;

pub(super) const WC: Command = Command {
    name: "wc",
    arguments: t!("[-lwmc] [file]..."),
    summary: t!("count the lines, the words and the bytes of files"),
    more: &[
        More::Option("-l", t!("only the lines")),
        More::Option("-w", t!("only the words")),
        More::Option("-m", t!("only the characters")),
        More::Option("-c", t!("only the bytes")),
    ],
    run: |shell, arguments, output| ended(wc(shell, arguments, output)),
};

/// The options, in the order in which their numbers are printed.
const COUNTED: &str = "lwmc";
/// The columns are this wide if nobody knows how long the numbers will be.
const WIDTH: usize = 7;

/// How many lines, words, characters and bytes.
type Counts = [u64; COUNTED.len()];

/// Counts what comes in pieces.
#[derive(Default)]
struct Counter {
    counts: Counts,
    in_a_word: bool,
    /// The beginning of a character that ends in the next piece.
    cut: Vec<u8>,
}

impl Counter {
    fn take(&mut self, piece: &[u8]) {
        self.counts[0] += piece.iter().filter(|&&byte| byte == b'\n').count() as u64;
        self.counts[3] += piece.len() as u64;
        let joined;
        let mut chars = if self.cut.is_empty() {
            Chars(piece)
        } else {
            self.cut.extend_from_slice(piece);
            joined = core::mem::take(&mut self.cut);
            Chars(&joined)
        };
        loop {
            // The last three bytes can be a character that is not whole.
            if chars.0.len() < 4 && core::str::from_utf8(chars.0).is_err_and(|error| error.error_len().is_none() && error.valid_up_to() == 0) {
                self.cut = chars.0.to_vec();
                return;
            }
            let Some((ch, _)) = chars.next() else {
                return;
            };
            self.character(ch);
        }
    }

    /// Counts a character, or a byte that belongs to none and is only a part
    /// of a word.
    fn character(&mut self, ch: Option<char>) {
        self.counts[2] += u64::from(ch.is_some());
        let blank = ch.is_some_and(char::is_whitespace);
        self.counts[1] += u64::from(!blank && !self.in_a_word);
        self.in_a_word = !blank;
    }

    fn end(mut self) -> Counts {
        for _ in 0..self.cut.len() {
            self.character(None);
        }
        self.counts
    }
}

fn wc(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, COUNTED);
    let mut shown = [false; COUNTED.len()];
    while let Some((letter, _)) = options.next(output)? {
        if let Some(index) = COUNTED.find(letter) {
            shown[index] = true;
        }
    }
    if shown == [false; COUNTED.len()] {
        shown = [true, true, false, true];
    }
    let names = input::names(&options.words, output)?;
    let mut inputs: Vec<Option<Input>> = Vec::new();
    for name in &names {
        inputs.push(Input::open_or_tell(shell, name, output));
    }
    let only_one = names.len() == 1 && shown.iter().filter(|shown| **shown).count() == 1;
    let width = if only_one { 1 } else { width(&inputs) };
    let line = |counts: Counts, name: &str| {
        let mut line = String::new();
        for (count, _) in counts.iter().zip(shown).filter(|(_, shown)| *shown) {
            line.push_str(if line.is_empty() { "" } else { " " });
            line.push_str(&format!("{count:>width$}"));
        }
        line.push_str(if name.is_empty() { "" } else { " " });
        line.push_str(name);
        line.push('\n');
        line
    };
    let mut total = Counts::default();
    let mut buffer = alloc::vec![0; PIECE_BYTES];
    for (name, input) in names.iter().zip(inputs) {
        let Some(mut input) = input else {
            continue;
        };
        let counts = match input.size() {
            // The volume knows how long a file is.
            Some(size) if shown == [false, false, false, true] => {
                input.skip();
                [0, 0, 0, size]
            }
            _ => {
                let mut counter = Counter::default();
                loop {
                    match input.read(&mut buffer, output) {
                        0 => break,
                        read => counter.take(&buffer[..read]),
                    }
                }
                counter.end()
            }
        };
        if output.stopped() {
            return Ok(());
        }
        for (sum, count) in total.iter_mut().zip(counts) {
            *sum += count;
        }
        output.text(&line(counts, if options.words.is_empty() { "" } else { name }));
    }
    if names.len() > 1 {
        output.text(&line(total, "total"));
    }
    Ok(())
}

/// How wide the columns are: no number is longer than that of all bytes.
fn width(inputs: &[Option<Input>]) -> usize {
    let mut least = 1;
    let mut bytes = 0;
    for input in inputs.iter().flatten() {
        match input.size() {
            Some(size) => bytes += size,
            None => least = WIDTH,
        }
    }
    format!("{bytes}").len().max(least)
}
