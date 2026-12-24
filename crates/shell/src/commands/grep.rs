//! `grep`: the lines that a pattern fits.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::FsError;
use duffos_lang::{Word, t, tr};

use super::{Command, More, LINES_PER_CHECK, ended};
use crate::Shell;
use crate::glob::Letters;
use crate::input::{self, GIVEN, Input, write_line};
use crate::memory::{NO_MEMORY, Room};
use crate::options::{COUNT, Numbers, Options, Told, count_of, failed, wrong};
use crate::output::{FAILED, Output, WRONG_CALL};
use crate::regex::{Around, Regex, Stopped, Way};
use crate::walk::Walk;

pub(super) const GREP: Command = Command {
    name: "grep",
    arguments: t!("[-ivnrlc] <pattern> [file]..."),
    summary: t!("print the lines that a pattern fits"),
    more: &[
        More::Option("-i", t!("large and small letters are the same")),
        More::Option("-v", t!("the lines that it does not fit")),
        More::Option("-n", t!("with the numbers of the lines")),
        More::Option("-r", t!("look through all files in a folder, and in those in it")),
        More::Option("-l, -L", t!("only the names of the files with such lines, or without")),
        More::Option("-c", t!("only how many such lines there are")),
        More::Option("-o", t!("only what fits, each on a line of its own")),
        More::Option("-q", t!("print nothing: how the command ends is the answer")),
        More::Option("-w, -x", t!("a whole word, or a whole line, has to fit")),
        More::Option(
            "-F, -E",
            t!("the pattern is only text; or +, ? | ( ) { } mean something without a \\ in front of them"),
        ),
        More::Option(t!("-e <pattern>"), t!("one of several; also for one that begins with a -")),
        More::Option(t!("-A, -B, -C <count>"), t!("so many lines behind it, before it, or both too")),
        More::Option(t!("-m <count>"), t!("stop after so many lines")),
        More::Option("-h, -H", t!("never print the names of the files, or always")),
        More::Option("-s", t!("say nothing about files that cannot be read")),
        More::Text(t!(
            ". is any character, a* any number of a, ^ the beginning and $ the end of a line, [a-z] one of these, \
             \\w a letter or digit, \\b the end of a word."
        )),
        More::Text(t!("It ends well if there was such a line, with 1 if not, with 2 if something was wrong.")),
    ],
    run: |shell, arguments, output| ended(grep(shell, arguments, output)),
};

/// So much of the beginning of a file is looked at to see whether it is text.
const LOOKED_AT: usize = 1024;

/// What stands behind the name and the number of a line that fits, and of
/// one that stands around it.
const FITS: char = ':';
const AROUND: char = '-';

/// What is printed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Lines,
    /// Only what fits.
    Matches,
    Count,
    /// The names of the files that have such lines, or have none.
    Names { with: bool },
    Nothing,
}

struct Search {
    regex: Regex,
    others: bool,
    numbers: bool,
    shown: Shown,
    /// Whether the name of the file stands in front of every line.
    names: bool,
    most: u64,
    before: usize,
    after: usize,
    /// Lines around those that fit were asked for: a line with "--" stands
    /// wherever some were left out in between.
    around: bool,
    /// Some were printed already.
    printed: bool,
}

/// Lines in front of one that fits.
struct Before {
    lines: VecDeque<(u64, Vec<u8>)>,
    room: Room,
}

fn grep(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::with_numbers(arguments, "GEFe:ivnrRlLcoqwxhHsaA:B:C:m:", Numbers::Count);
    let mut patterns = Vec::new();
    let mut way = Way::Basic;
    let mut letters = Letters::Exact;
    let mut around = Around::Anything;
    let mut shown = Shown::Lines;
    let (mut others, mut numbers, mut recursive, mut silent) = (false, false, false, false);
    let mut names = None;
    let (mut before, mut after, mut most) = (None, None, u64::MAX);
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'G' => way = Way::Basic,
            'E' => way = Way::Extended,
            'F' => way = Way::Text,
            'e' => patterns.push(value),
            'i' => letters = Letters::Any,
            'v' => others = true,
            'n' => numbers = true,
            'r' | 'R' => recursive = true,
            // Of these, -q goes before all others.
            'l' if shown != Shown::Nothing => shown = Shown::Names { with: true },
            'L' if shown != Shown::Nothing => shown = Shown::Names { with: false },
            'c' if shown == Shown::Lines || shown == Shown::Matches => shown = Shown::Count,
            'o' if shown == Shown::Lines => shown = Shown::Matches,
            'q' => shown = Shown::Nothing,
            'w' if around == Around::Anything => around = Around::NoWord,
            'x' => around = Around::Nothing,
            'h' => names = Some(false),
            'H' => names = Some(true),
            's' => silent = true,
            'A' => after = Some(count_of(letter, value, output)?),
            'B' => before = Some(count_of(letter, value, output)?),
            'C' | COUNT => {
                before = Some(count_of(letter, value, output)?);
                after = before;
            }
            'm' => most = count_of(letter, value, output)?,
            // Files are always taken for text, and what was asked for with
            // two of the letters above is asked for already.
            _ => {}
        }
    }
    let mut files = options.words;
    if patterns.is_empty() {
        if files.is_empty() {
            return Err(wrong(output, &Word(t!("missing pattern"))));
        }
        patterns.push(files.remove(0));
    }
    let regex = Regex::new(&patterns, way, letters, around).map_err(|error| {
        output.failure(&error);
        output.set_status(WRONG_CALL);
        Told
    })?;
    let files: Vec<Option<&str>> = if recursive && files.is_empty() {
        // The current folder, without a name.
        alloc::vec![None]
    } else {
        input::names(&files, output)?.into_iter().map(Some).collect()
    };
    let size = |lines: Option<u64>| usize::try_from(lines.unwrap_or(0)).unwrap_or(usize::MAX);
    let mut search = Search {
        regex,
        others,
        numbers,
        shown,
        names: names.unwrap_or(files.len() > 1),
        most,
        before: size(before),
        after: size(after),
        around: before.is_some() || after.is_some(),
        printed: false,
    };

    let mut found = false;
    let mut trouble = false;
    for file in files {
        if output.stopped() || found && shown == Shown::Nothing {
            break;
        }
        let name = file.unwrap_or(".");
        if recursive && name != GIVEN {
            let mut walk = match Walk::new(shell, file, false, output) {
                Ok(walk) => walk,
                Err(_) if silent => {
                    trouble = true;
                    continue;
                }
                Err(error) => {
                    output.error(name, &error);
                    continue;
                }
            };
            while let Some(thing) = walk.next(output) {
                if thing.entry.is_dir {
                    search.names = names.unwrap_or(true);
                    continue;
                }
                match Input::open(shell, &thing.path(), output) {
                    Ok(input) => found |= search.file(shell, input, &thing.shown(), output)?,
                    Err(error) => output.error(&thing.shown(), &error),
                }
                if found && shown == Shown::Nothing {
                    break;
                }
            }
            continue;
        }
        match Input::open(shell, name, output) {
            Ok(input) => {
                let shown = if name == GIVEN { "(standard input)" } else { name };
                found |= search.file(shell, input, shown, output)?;
            }
            Err(_) if silent => trouble = true,
            Err(FsError::IsAFolder) => output.error(name, &Word(t!("is a folder (-r looks through all files in it)"))),
            Err(error) => output.error(name, &error),
        }
    }
    trouble |= output.status() != 0;
    output.set_status(match (found, trouble) {
        (true, _) if shown == Shown::Nothing => 0,
        (_, true) => WRONG_CALL,
        (true, false) => 0,
        (false, false) => FAILED,
    });
    Ok(())
}

/// Whether what a file begins with is not the text of anybody.
fn is_binary(input: &Input, output: &mut Output<'_>) -> bool {
    let Some(file) = &input.file else {
        return false;
    };
    let mut start = [0; LOOKED_AT];
    let read = output.env().read_at(&file.path, 0, &mut start).unwrap_or(0);
    start[..read].contains(&0)
}

/// What a pattern is held against: lines of files that were written on
/// Windows have one character more at their end, which nobody sees.
fn text_of(line: &[u8]) -> &[u8] {
    let text = input::without_end(line);
    text.strip_suffix(b"\r").unwrap_or(text)
}

impl Search {
    /// Looks through one file. Whether there was what was looked for.
    fn file(&mut self, shell: &Shell, mut input: Input, name: &str, output: &mut Output<'_>) -> Result<bool, Told> {
        let mut binary = is_binary(&input, output);
        let mut count = 0;
        let mut number = 0;
        let mut before = Before {
            lines: VecDeque::new(),
            room: shell.memory.hold(0),
        };
        // How many lines behind the last one that fits are still printed.
        let mut after = 0;
        // The number of the last line that was printed.
        let mut last = 0;
        while (count < self.most || after > 0) && let Some(line) = input.line(output) {
            number += 1;
            let text = text_of(&line);
            let fits = count < self.most
                && match self.regex.is_in(text, &mut || output.stopped()) {
                    Ok(is_in) => is_in != self.others,
                    Err(Stopped) => break,
                };
            if !fits {
                if after > 0 {
                    after -= 1;
                    last = number;
                    self.line(name, number, AROUND, &line, output);
                } else if self.before > 0 && matches!(self.shown, Shown::Lines | Shown::Matches) {
                    before.keep(number, line, self.before, output)?;
                }
                continue;
            }
            count += 1;
            match self.shown {
                Shown::Count => {}
                Shown::Names { .. } | Shown::Nothing => break,
                Shown::Lines | Shown::Matches if binary || text.contains(&0) => {
                    binary = true;
                    break;
                }
                Shown::Lines | Shown::Matches => {
                    let first = before.lines.front().map_or(number, |(first, _)| *first);
                    if self.around && self.printed && (last == 0 || first > last + 1) {
                        output.text("--\n");
                    }
                    for (number, line) in before.lines.drain(..) {
                        self.line(name, number, AROUND, &line, output);
                    }
                    before.room = shell.memory.hold(0);
                    self.line(name, number, FITS, &line, output);
                    self.printed = true;
                    last = number;
                    after = self.after;
                }
            }
        }
        output.end_of_bytes();
        if output.stopped() {
            return Ok(count > 0);
        }
        match self.shown {
            Shown::Count if self.names => output.text(&format!("{name}:{count}\n")),
            Shown::Count => output.text(&format!("{count}\n")),
            Shown::Names { with } => {
                let shown = (count > 0) == with;
                if shown {
                    output.text(&format!("{name}\n"));
                }
                return Ok(shown);
            }
            Shown::Lines | Shown::Matches if binary && count > 0 => {
                let why = tr("it is no text, but there is what you look for");
                output.remark(&format!("grep: {name}: {why}\n"));
            }
            _ => {}
        }
        Ok(count > 0)
    }

    /// Prints what stands in front of a line.
    fn front(&self, name: &str, number: u64, sign: char, output: &mut Output<'_>) {
        let mut front = String::new();
        if self.names {
            front.push_str(name);
            front.push(sign);
        }
        if self.numbers {
            front.push_str(&format!("{number}{sign}"));
        }
        output.text(&front);
    }

    /// Prints a line, or only what fits of it: none of a line that is there
    /// for another reason.
    fn line(&mut self, name: &str, number: u64, sign: char, line: &[u8], output: &mut Output<'_>) {
        if self.shown == Shown::Lines {
            self.front(name, number, sign, output);
            write_line(line, output);
            return;
        }
        if sign != FITS || self.others {
            return;
        }
        let text = text_of(line);
        let mut from = 0;
        let mut places = 0;
        while from <= text.len() && let Ok(Some(found)) = self.regex.find(text, from, &mut || output.stopped()) {
            // There can be as many as the line has characters.
            places += 1;
            if places % LINES_PER_CHECK == 0 && output.stopped() {
                return;
            }
            if found.is_empty() {
                // Nothing at all fits at this place: go on behind the next
                // character.
                from = found.end + crate::chars::Chars(&text[found.end..]).next().map_or(1, |(_, bytes)| bytes.len());
                continue;
            }
            from = found.end;
            self.front(name, number, sign, output);
            write_line(&text[found], output);
        }
    }
}

impl Before {
    /// Keeps a line, and no more than `most` of them.
    fn keep(&mut self, number: u64, line: Vec<u8>, most: usize, output: &mut Output<'_>) -> Result<(), Told> {
        if self.lines.len() == most && let Some((_, first)) = self.lines.pop_front() {
            drop(self.room.split(first.len() + size_of::<Vec<u8>>()));
        }
        if !self.room.take(line.len() + size_of::<Vec<u8>>()) {
            return Err(failed(output, "-B", &NO_MEMORY));
        }
        self.lines.push_back((number, line));
        Ok(())
    }
}
