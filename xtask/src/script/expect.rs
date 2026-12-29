//! What the system says and shows: waiting for a text, looking for one,
//! screenshots, and the end of the machine.
//!
//! ```text
//! wait-serial "<text>" [secs]   wait until new serial output contains <text>
//! wait-aside "<text>" [secs]    the same, but the next wait-serial looks from where
//!                               this one began: for the line of another program,
//!                               whose order with the lines waited for next is not
//!                               fixed (put it right after the key that causes both)
//! wait-log "<text>" [secs]      wait until the serial log contains <text> anywhere
//! expect-serial "<text>"        fail unless the serial log contains <text>
//! reject-serial "<text>"        fail if the serial log contains <text>
//! at-most-lines <count> "<text>"  fail if more lines of the serial log than that contain <text>
//! at-most <number> <limit> [<times> [<more>]]
//!                               fail unless the first number is no larger than the
//!                               second one, taken so many times and with so many more
//!                               on top. Each is written out, or the name of one that
//!                               `{n:<name>}` has remembered: "at-most busy quiet 2 5000"
//! sleep <ms>
//! shot <name> [<device> [<head>]]  screenshot to build/shots/<name>.png: of the screen,
//!                               or of the one on the display adapter that `option
//!                               qemu` gave the machine as `-device ...,id=<device>`,
//!                               on an adapter with several the one with the number
//!                               <head>, counted from 0
//! wait-pixel <x> <y> <rrggbb> [secs]
//!                               wait until the pixel there has this colour: for what
//!                               is drawn and said nowhere
//! wait-idle [secs]              wait until the machine has nothing left to do: until no
//!                               processor has worked for a moment. What the log told
//!                               last is drawn then, and what the last key set going is
//!                               over. For the moment before a picture, in the place
//!                               of a pause that is too short when the computer has
//!                               much to do. Not while a program runs that never
//!                               rests, and not with an accelerator. A machine rests
//!                               as well while a program waits for a time: what is
//!                               done a little later, or every half second, is waited
//!                               for with its line. That something does not come after
//!                               a time only a `sleep` of that length can show
//! monitor "<command>"           raw QEMU monitor command
//! expect-monitor "<command>" "<text>"
//!                               a monitor command that looks at something; fail
//!                               unless its answer contains <text>
//! wait-exit [secs]              wait for QEMU to exit by itself
//! quit                          stop QEMU now
//! ```
//!
//! In each <text> that is looked for, here and in the steps of the other
//! areas, `{n}` stands for a number, whatever it is: digits, with a point or
//! a comma between two of them ("8", "81.0", "57,654"), and always all of
//! them. A number that depends on how large the programs are, or on how many
//! there are, is written this way; one that the scenario is about is
//! written out.
//!
//! `{n:<name>}` is a number as well, and remembered: the same name stands
//! for the same number from then on. "{n:free} MiB free" before and after
//! something says that it takes no room, whatever room there is. What is typed
//! (`type`, `line`) and the paths that are looked at on a disk (`host-file` and the
//! like) can use such a number once it was seen: "ls /System/Versions/{n:old}".
//!
//! `{key:<name>}` is a recovery key as it is written down, eight groups of five signs, and is
//! remembered and typed in the same way: the system makes another one each time.
//!
//! `{more}` behind a name in a list stands for further names, each behind a
//! comma and a blank, or for none: "system: kernel, idle, desktop{more}; on"
//! is also the list of a system that has tasks of its own besides these.

use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::Result;
use crate::qemu::{PLAIN_EMULATION, Processor, Screen};

use super::{Area, Runner, ScriptOptions, Words, pause};

pub(super) const AREA: Area = Area {
    options: &[],
    steps: &[
        ("wait-serial", |runner, words| wait(runner, words, Look::Next)),
        ("wait-aside", |runner, words| wait(runner, words, Look::Aside)),
        ("wait-log", |runner, words| wait(runner, words, Look::Anywhere)),
        ("expect-serial", expect_serial),
        ("reject-serial", reject_serial),
        ("at-most-lines", at_most_lines),
        ("at-most", at_most),
        ("sleep", sleep),
        ("shot", shot),
        ("wait-pixel", wait_pixel),
        ("wait-idle", wait_idle),
        ("monitor", monitor),
        ("expect-monitor", expect_monitor),
        ("wait-exit", wait_exit),
        ("quit", quit),
    ],
    check_options: |_| Ok(()),
    check_step,
};

/// The number that the step `at-most` looks at, and the most that it may be. The words
/// name some of those in `known`.
fn number_and_limit(words: &Words, known: &Numbers) -> Result<(f64, f64)> {
    let number = |word: &str| -> Result<f64> {
        let written = known.get(word).map_or(word, String::as_str);
        let digits = written.replace(',', "");
        digits.parse().map_err(|_| format!("{word:?} is neither a number nor the name of one that was seen").into())
    };
    let or = |index: usize, default: &'static str| words.words.get(index).map_or(default, String::as_str);
    let limit = number(words.text(1)?)? * number(or(2, "1"))? + number(or(3, "0"))?;
    Ok((number(words.text(0)?)?, limit))
}

fn at_most(runner: &mut Runner, words: &Words) -> Result<()> {
    let (number, limit) = number_and_limit(words, &runner.numbers)?;
    runner.say(&format!("{number}, which may be {limit} at most"));
    if number <= limit { Ok(()) } else { Err(format!("{number} is more than {limit}").into()) }
}

fn check_step(options: &ScriptOptions, words: &Words) -> Result<()> {
    if words.name == "wait-idle" && options.config.machine.accel != PLAIN_EMULATION {
        return Err("wait-idle: QEMU does not know what the processors of an accelerator are at".into());
    }
    if words.name == "shot"
        && let Some(screen) = screen_of(words)?
        && !options.config.has_device(&screen.device)
    {
        return Err(format!("no `option qemu -device ...,id={}` gives the machine that screen", screen.device).into());
    }
    Ok(())
}

/// What `{n:<name>}` and `{key:<name>}` stood for, by their names.
pub type Numbers = HashMap<String, String>;

/// A text that a scenario looks for.
#[derive(Debug, PartialEq, Eq)]
pub struct Expected(Vec<Piece>);

#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    /// `{n}`, or `{n:<name>}` with its name.
    Number(Option<String>),
    /// `{key:<name>}` with its name.
    Key(String),
    /// `{more}`.
    MoreNames,
}

/// Where an expected text is, and the numbers that got a name there.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub place: Range<usize>,
    pub numbers: Numbers,
}

impl Expected {
    /// Reads the text as a script writes it.
    pub fn new(text: &str) -> Self {
        let mut pieces = Vec::new();
        let mut plain = String::new();
        let mut rest = text;
        while let Some(at) = rest.find('{') {
            let (before, from_brace) = rest.split_at(at);
            plain.push_str(before);
            // A list begins with a name, so `{more}` is never the first piece.
            let more = (!plain.is_empty() && from_brace.starts_with(MORE)).then_some((Piece::MoreNames, MORE.len()));
            match more.or_else(|| number_piece(from_brace)).or_else(|| key_piece(from_brace)) {
                Some((piece, length)) => {
                    if !plain.is_empty() {
                        pieces.push(Piece::Text(std::mem::take(&mut plain)));
                    }
                    pieces.push(piece);
                    rest = &from_brace[length..];
                }
                None => {
                    plain.push('{');
                    rest = &from_brace[1..];
                }
            }
        }
        plain.push_str(rest);
        if !plain.is_empty() || pieces.is_empty() {
            pieces.push(Piece::Text(plain));
        }
        Self(pieces)
    }

    /// Looks for the text in `log` and returns the first place where it is.
    /// The numbers in `known` have to be the ones that stand there.
    pub fn find(&self, log: &str, known: &Numbers) -> Option<Found> {
        let mut from = 0;
        loop {
            // The next place where the first piece could be, and how much of
            // the log the search goes past if the others do not follow it:
            // no number is looked at from its middle.
            let rest = log.get(from..)?;
            let (at, passed) = match self.0.first()? {
                Piece::Text(text) => {
                    let at = rest.find(text.as_str())?;
                    (at, rest[at..].chars().next().map_or(1, char::len_utf8))
                }
                Piece::Number(_) => {
                    let at = rest.find(|ch: char| ch.is_ascii_digit())?;
                    (at, number_at(&rest[at..])?.len())
                }
                Piece::Key(_) => (rest.char_indices().find(|&(at, _)| key_at(&rest[at..]).is_some())?.0, 1),
                Piece::MoreNames => return None,
            };
            let start = from + at;
            if let Some((end, numbers)) = self.fits(log, start, known) {
                return Some(Found { place: start..end, numbers });
            }
            from = start + passed;
        }
    }

    /// Whether the text is in `log`.
    pub fn is_in(&self, log: &str, known: &Numbers) -> bool {
        self.find(log, known).is_some()
    }

    /// How many lines of `log` the text is in.
    fn lines_in(&self, log: &str, known: &Numbers) -> u64 {
        log.lines().filter(|line| self.is_in(line, known)).count() as u64
    }

    /// Whether the text stands in `log` at `start`: where it ends there, and
    /// the numbers that get a name.
    fn fits(&self, log: &str, start: usize, known: &Numbers) -> Option<(usize, Numbers)> {
        let mut numbers = Numbers::new();
        let mut at = start;
        for piece in &self.0 {
            let rest = &log[at..];
            at += match piece {
                Piece::Text(text) => rest.starts_with(text.as_str()).then_some(text.len())?,
                Piece::Number(name) => {
                    let number = number_at(rest)?;
                    if let Some(name) = name {
                        let wanted = known.get(name).or_else(|| numbers.get(name));
                        if wanted.is_some_and(|wanted| wanted != number) {
                            return None;
                        }
                        numbers.insert(name.clone(), number.to_string());
                    }
                    number.len()
                }
                Piece::Key(name) => {
                    let key = key_at(rest)?;
                    if known.get(name).or_else(|| numbers.get(name)).is_some_and(|wanted| wanted != key) {
                        return None;
                    }
                    numbers.insert(name.clone(), key.to_string());
                    key.len()
                }
                Piece::MoreNames => more_names(rest),
            };
        }
        Some((at, numbers))
    }

    /// Whether the text ends with a number of which more may be on its way,
    /// `after` being what the log has behind it so far: nothing, or a point
    /// or a comma that another digit may follow.
    fn may_go_on(&self, after: &str) -> bool {
        matches!(self.0.last(), Some(Piece::Number(_))) && matches!(after, "" | "." | ",")
    }
}

/// A text that says something instead of being looked for, with the numbers that were
/// seen before in the place of their names.
pub fn with_numbers(text: &str, known: &Numbers) -> Result<String> {
    let pieces = Expected::new(text).0.into_iter().map(|piece| match piece {
        Piece::Text(text) => Ok(text),
        // Nobody can know which one is meant.
        Piece::Number(None) => Ok("{n}".into()),
        Piece::MoreNames => Ok(MORE.into()),
        Piece::Number(Some(name)) | Piece::Key(name) => {
            known.get(&name).cloned().ok_or_else(|| format!("nothing was seen that is called {name:?}").into())
        }
    });
    pieces.collect()
}

/// Further names in a list.
const MORE: &str = "{more}";

/// How much of `text` is further names: letters, digits and dashes behind a comma
/// and a blank, as often as there are any.
fn more_names(text: &str) -> usize {
    let mut end = 0;
    while let Some(rest) = text[end..].strip_prefix(", ") {
        let name = rest.find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-').unwrap_or(rest.len());
        if name == 0 {
            break;
        }
        end += ", ".len() + name;
    }
    end
}

/// Reads `{n}` or `{n:<name>}` at the start of `text`, and says how long it is.
fn number_piece(text: &str) -> Option<(Piece, usize)> {
    let inside = text.strip_prefix("{n")?;
    if inside.starts_with('}') {
        return Some((Piece::Number(None), "{n}".len()));
    }
    let name = name_of_a_piece(inside.strip_prefix(':')?)?;
    Some((Piece::Number(Some(name.to_string())), "{n:}".len() + name.len()))
}

/// Reads `{key:<name>}` at the start of `text`, and says how long it is.
fn key_piece(text: &str) -> Option<(Piece, usize)> {
    let name = name_of_a_piece(text.strip_prefix("{key:")?)?;
    Some((Piece::Key(name.to_string()), "{key:}".len() + name.len()))
}

/// The name in front of the next closing brace.
fn name_of_a_piece(text: &str) -> Option<&str> {
    let name = &text[..text.find('}')?];
    let good = !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-');
    good.then_some(name)
}

/// The recovery key `text` begins with, if there is one: eight groups of five letters and digits
/// with hyphens between them.
fn key_at(text: &str) -> Option<&str> {
    const GROUP: usize = 5;
    const LENGTH: usize = 8 * (GROUP + 1) - 1;
    let key = text.get(..LENGTH)?;
    let is_good = |(index, byte): (usize, u8)| match index % (GROUP + 1) {
        GROUP => byte == b'-',
        _ => byte.is_ascii_uppercase() || byte.is_ascii_digit(),
    };
    key.bytes().enumerate().all(is_good).then_some(key)
}

/// The number `text` begins with: digits, with a point or a comma between
/// two of them.
fn number_at(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let is_digit = |index: usize| bytes.get(index).is_some_and(u8::is_ascii_digit);
    let mut end = 0;
    while is_digit(end) || (end > 0 && matches!(bytes.get(end), Some(b'.' | b',')) && is_digit(end + 1)) {
        end += 1;
    }
    (end > 0).then(|| &text[..end])
}

/// Where a wait for a text on the serial port looks.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// After the text of the previous wait, which checks the order of
    /// events; the next wait then looks after this text (`wait-serial`).
    Next,
    /// There too, but the next wait looks from where this one began
    /// (`wait-aside`): for the line of another program, which may come
    /// before or after the lines waited for next.
    Aside,
    /// Anywhere in the log (`wait-log`): for the output of two tasks, whose
    /// order is not fixed.
    Anywhere,
}

/// The serial log of the machine.
pub(super) struct SerialLog {
    file: PathBuf,
    /// Serial output up to this byte offset has been consumed by
    /// `wait-serial`.
    cursor: usize,
    /// How long the log was before the script last did something to the
    /// machine: before the first of the keys it pressed one after the other
    /// without a wait between them.
    before_action: usize,
    /// Whether the script has waited for something since then.
    waited: bool,
    /// Where the log ended when the script last closed a window by the keyboard, if it has
    /// typed no line since.
    closed_at: Option<usize>,
    /// The line about the keyboard, by its place in the log, that was the last one after a
    /// Command Prompt had been waited for in vain: the script types into another window.
    stays_at: Option<usize>,
}

impl SerialLog {
    /// The log of the machine that is to start in `folder`; what the one
    /// before it said there is gone.
    pub(super) fn new(folder: &Path) -> Self {
        let file = folder.join("serial.log");
        let _ = fs::remove_file(&file);
        Self { file, cursor: 0, before_action: 0, waited: true, closed_at: None, stays_at: None }
    }

    /// A file with this name in the folder of the machine, beside the log.
    pub(super) fn beside(&self, name: &str) -> PathBuf {
        self.file.with_file_name(name)
    }

    /// The script is about to do something to the machine: press a key,
    /// pull a cable.
    pub(super) fn action(&mut self) {
        if std::mem::take(&mut self.waited) {
            self.before_action = self.text().len();
        }
    }

    /// How often the log says this by now.
    pub(super) fn count(&self, text: &str) -> usize {
        self.text().matches(text).count()
    }

    /// Whether what ends at this byte of the log was there before the script
    /// last did something to the machine.
    fn is_old(&self, end: usize) -> bool {
        end <= self.before_action
    }

    /// The serial log so far. DuffOS ends its lines with CR LF; here they
    /// end with a plain line feed, so that a script can write `\n` to check
    /// that one line directly follows another.
    fn text(&self) -> String {
        String::from_utf8_lossy(&fs::read(&self.file).unwrap_or_default()).replace("\r\n", "\n")
    }

    /// The script is about to press the keys that close the window that has the keyboard.
    pub(super) fn closes_a_window(&mut self) {
        self.closed_at = Some(self.text().len());
    }

    /// Waits until the Command Prompt that was opened last has the keyboard. It asks for its
    /// first line before its window is there, and what is typed in between goes to whoever
    /// had the keyboard before; so does what is typed before the window that was closed with
    /// Alt+F4, or that of a program that has ended, is gone. One that does not get the
    /// keyboard is not waited for long, and only once.
    pub(super) fn wait_for_the_prompt(&mut self) {
        let end = Instant::now() + Duration::from_millis(PROMPT_OPENS_MS);
        let closed_at = self.closed_at.take();
        loop {
            let log = self.text();
            let is_closing = closed_at.is_some_and(|from| is_still_there(&log, from));
            let has_it = log.rfind(GETS_IT);
            if has_it == self.stays_at || !is_a_prompt_opening(&log) && !is_closing && !is_a_window_closing(&log) {
                return;
            }
            if Instant::now() >= end {
                self.stays_at = has_it;
                return;
            }
            pause(BETWEEN_LOOKS_MS);
        }
    }
}

/// How long a Command Prompt may take from its start until it has the keyboard, on a
/// computer that does much else.
const PROMPT_OPENS_MS: u64 = 10_000;

/// Whether the Command Prompt that was started last has not had the keyboard yet. Only a
/// system that says so for the tests can be asked.
fn is_a_prompt_opening(log: &str) -> bool {
    const STARTED: &str = "Started command prompt (window ";
    let Some((_, rest)) = log.rsplit_once(STARTED) else {
        return false;
    };
    let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
    log.contains("desktop| focus ") && !rest.contains(&format!("desktop| focus {number} "))
}

/// What a build for tests says when a window gets the keyboard; its number and its title follow.
const GETS_IT: &str = "desktop| focus ";

/// Whether the window that was closed when the log was `from` bytes long still has the keyboard:
/// no other one has got it since.
fn is_still_there(log: &str, from: usize) -> bool {
    log.contains(GETS_IT) && !log.get(from..).unwrap_or_default().contains(GETS_IT)
}

/// Whether a Command Prompt has asked for its next line since another window got the keyboard:
/// the program it had started has ended, and its window is about to go.
fn is_a_window_closing(log: &str) -> bool {
    let Some((_, rest)) = log.rsplit_once(GETS_IT) else {
        return false;
    };
    let (title, rest) = rest.split_once('\n').unwrap_or((rest, ""));
    let is_a_prompt = ["Command Prompt", "Prompt dei comandi"].iter().any(|name| title.contains(name));
    !is_a_prompt && rest.lines().any(|line| line.starts_with("shell? "))
}

/// Waits for a text on the serial port, where `look` says.
fn wait(runner: &mut Runner, words: &Words, look: Look) -> Result<()> {
    let text = words.text(0)?;
    let expected = Expected::new(text);
    let deadline = Instant::now() + runner.time_to_wait(words, 1, 90)?;
    loop {
        // Asked before the log is read, so that nothing QEMU said until its
        // end is missed.
        let gone = runner.vm.has_exited();
        let log = runner.log.text();
        let from = if look == Look::Anywhere { 0 } else { runner.log.cursor };
        let rest = log.get(from..).unwrap_or_default();
        let found = expected.find(rest, &runner.numbers);
        // A number at the very end of the log is waited for until all of it
        // is there.
        let found = found.filter(|found| gone || !expected.may_go_on(&rest[found.place.end..]));
        if let Some(found) = found {
            runner.log.waited = true;
            if runner.log.is_old(from + found.place.end) {
                runner.say("this was in the log before what the script did last: nothing was waited for");
            }
            runner.numbers.extend(found.numbers);
            if look == Look::Next {
                runner.log.cursor += found.place.end;
            }
            return Ok(());
        }
        if gone {
            return Err(format!("QEMU exited while waiting for serial text {text:?}").into());
        }
        if Instant::now() >= deadline {
            return Err(format!("timed out waiting for serial text {text:?}").into());
        }
        pause(50);
    }
}

fn expect_serial(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = words.text(0)?;
    match Expected::new(text).find(&runner.log.text(), &runner.numbers) {
        Some(found) => {
            runner.numbers.extend(found.numbers);
            Ok(())
        }
        None => Err(format!("serial log does not contain {text:?}").into()),
    }
}

fn reject_serial(runner: &mut Runner, words: &Words) -> Result<()> {
    let text = words.text(0)?;
    if Expected::new(text).is_in(&runner.log.text(), &runner.numbers) {
        return Err(format!("serial log contains {text:?}").into());
    }
    Ok(())
}

fn at_most_lines(runner: &mut Runner, words: &Words) -> Result<()> {
    let (most, text) = (words.number(0)?, words.text(1)?);
    let count = Expected::new(text).lines_in(&runner.log.text(), &runner.numbers);
    runner.say(&format!("{count} lines contain {text:?}, which may be {most} at most"));
    if count > most {
        return Err(format!("{count} lines of the serial log contain {text:?}, and not {most} at most").into());
    }
    Ok(())
}

fn sleep(_: &mut Runner, words: &Words) -> Result<()> {
    pause(words.number(0)?);
    Ok(())
}

/// Which of several screens a step `shot` is about; `None` for the first.
fn screen_of(words: &Words) -> Result<Option<Screen>> {
    let Some(device) = words.words.get(1) else {
        return Ok(None);
    };
    let head = if words.words.len() > 2 { words.number(2)? } else { 0 };
    Ok(Some(Screen { device: device.clone(), head }))
}

fn shot(runner: &mut Runner, words: &Words) -> Result<()> {
    // QEMU may run in the folder of one of several machines; the
    // screenshots of all of them go to one folder.
    let file = format!("{}.png", words.text(0)?);
    runner.qmp.screenshot(&runner.shots.join(&file).display().to_string(), screen_of(words)?.as_ref())?;
    runner.say(&format!("screenshot saved to build/shots/{file}"));
    Ok(())
}

fn wait_pixel(runner: &mut Runner, words: &Words) -> Result<()> {
    let (x, y): (usize, usize) = (words.number(0)?, words.number(1)?);
    let wanted = words.text(2)?;
    let deadline = Instant::now() + runner.time_to_wait(words, 3, 10)?;
    let file = runner.log.beside("screen.ppm");
    loop {
        runner.qmp.pixels(&file.display().to_string())?;
        let picture = fs::read(&file)?;
        let shown = pixel_of(&picture, x, y).ok_or_else(|| format!("the screen has no pixel at {x} {y}"))?;
        if shown == wanted {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("the pixel at {x} {y} is {shown}, not {wanted}").into());
        }
        pause(50);
    }
}

/// So often in a row the processors have to be found at rest, and so much
/// time is between two looks: together longer than anything that is on its
/// way needs to reach them, as a tick of the clock (10 ms) or an answer of
/// the disk.
const LOOKS: u32 = 8;
const BETWEEN_LOOKS_MS: u64 = 20;

fn wait_idle(runner: &mut Runner, words: &Words) -> Result<()> {
    let timeout = runner.time_to_wait(words, 0, 60)?;
    let deadline = Instant::now() + timeout;
    let mut before = Vec::new();
    let mut at_rest = 0;
    while at_rest < LOOKS {
        if Instant::now() >= deadline {
            return Err(format!("the machine is still at work after {} s", timeout.as_secs()).into());
        }
        let now = runner.qmp.processors()?;
        at_rest = if Processor::all_rest(&now, &before) { at_rest + 1 } else { 0 };
        before = now;
        pause(BETWEEN_LOOKS_MS);
    }
    // What stands in the log by now tells of what was done before, and
    // nothing of what comes next.
    runner.log.waited = true;
    Ok(())
}

/// The colour of a pixel of a picture in the format PPM (`P6`, one byte for
/// each of red, green and blue), as `rrggbb`. `None` if there is no such
/// pixel, or if that is no such picture.
fn pixel_of(picture: &[u8], x: usize, y: usize) -> Option<String> {
    // Four words, and one blank behind the last of them.
    let mut rest = picture;
    let mut word = || {
        let start = rest.iter().position(|byte| !byte.is_ascii_whitespace())?;
        let end = start + rest[start..].iter().position(u8::is_ascii_whitespace)?;
        let word = std::str::from_utf8(&rest[start..end]).ok()?;
        rest = &rest[end + 1..];
        Some(word)
    };
    let (kind, width, height, most) = (word()?, word()?, word()?, word()?);
    let (width, height): (usize, usize) = (width.parse().ok()?, height.parse().ok()?);
    if (kind, most) != ("P6", "255") || x >= width || y >= height {
        return None;
    }
    let at = (y * width + x) * 3;
    let [red, green, blue] = *rest.get(at..at + 3)? else {
        return None;
    };
    Some(format!("{red:02x}{green:02x}{blue:02x}"))
}

fn monitor(runner: &mut Runner, words: &Words) -> Result<()> {
    let output = runner.qmp.hmp(words.text(0)?)?;
    runner.say(&format!("monitor: {}", output.trim()));
    Ok(())
}

fn expect_monitor(runner: &mut Runner, words: &Words) -> Result<()> {
    let expected = Expected::new(words.text(1)?);
    let answer = runner.qmp.hmp(words.text(0)?)?;
    match expected.find(&answer, &runner.numbers) {
        Some(found) => {
            runner.numbers.extend(found.numbers);
            Ok(())
        }
        None => Err(format!("QEMU answers {}", answer.trim()).into()),
    }
}

fn wait_exit(runner: &mut Runner, words: &Words) -> Result<()> {
    let deadline = Instant::now() + runner.time_to_wait(words, 0, 60)?;
    while !runner.vm.has_exited() {
        if Instant::now() >= deadline {
            return Err("timed out waiting for QEMU to exit".into());
        }
        pause(50);
    }
    Ok(())
}

fn quit(runner: &mut Runner, _: &Words) -> Result<()> {
    runner.qmp.quit();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !runner.vm.has_exited() && Instant::now() < deadline {
        pause(50);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    /// What of `log` the text `expected` stands for.
    fn found<'a>(expected: &str, log: &'a str) -> Option<&'a str> {
        Expected::new(expected).find(log, &Numbers::new()).map(|found| &log[found.place])
    }

    #[test]
    fn a_prompt_is_opening_until_it_has_the_keyboard() {
        let started = "desktop| focus desktop\n[  OK  ] Started command prompt (window 1)\nshell? /> ";
        assert!(is_a_prompt_opening(started));
        assert!(is_a_prompt_opening(&format!("{started}\ndesktop| focus 12 Notepad\n")));
        let opened = format!("{started}\ndesktop| focus 1 Command Prompt\n");
        assert!(!is_a_prompt_opening(&opened));
        assert!(is_a_prompt_opening(&format!("{opened}[  OK  ] Started command prompt (window 2, opening -c)\n")));
        assert!(!is_a_prompt_opening("[  OK  ] Started command prompt (window 1)\nshell? /> "), "no tests, no focus");
        assert!(!is_a_prompt_opening(""));
    }

    #[test]
    fn a_window_that_was_closed_is_gone_when_another_one_has_the_keyboard() {
        let before = "desktop| focus 2 Command Prompt\ndesktop| focus 1 Notepad\n";
        assert!(is_still_there(before, before.len()));
        assert!(!is_still_there(&format!("{before}desktop| focus 2 Command Prompt\n"), before.len()));
        assert!(!is_still_there("shell? /> ", 0), "no tests, no focus");
    }

    #[test]
    fn a_window_is_closing_when_the_prompt_is_back_before_the_keyboard() {
        let ended = "desktop| focus 2 Command Prompt\nshell? /> \ndesktop| focus 7 Installer\nshell? /> ";
        assert!(is_a_window_closing(ended));
        assert!(!is_a_window_closing(&format!("{ended}\ndesktop| focus 2 Command Prompt\n")));
        assert!(!is_a_window_closing(&format!("{ended}\ndesktop| focus 2 Prompt dei comandi\n")));
        assert!(!is_a_window_closing("shell? /> \ndesktop| focus 7 Notepad\n"), "it is there to stay");
        assert!(!is_a_window_closing("shell? /> "), "no tests, no focus");
    }

    #[test]
    fn a_picture_is_of_a_screen_the_machine_has() {
        let two = "option qemu -vga none -device VGA,id=one -device secondary-vga,id=two\n";
        for right in ["shot a", "shot a one", "shot a two", "shot a two 1"] {
            assert!(parse(&format!("{two}{right}\n")).is_ok(), "{right}");
        }
        for wrong in ["shot a three", "shot a VGA", "shot a two x", "shot a two -1"] {
            assert!(parse(&format!("{two}{wrong}\n")).is_err(), "{wrong}");
        }
        assert!(parse("shot a one\n").is_err());
        let of = |words: &str| {
            let words = words.split(' ').map(String::from).collect();
            screen_of(&Words { name: "shot".into(), words }).unwrap()
        };
        assert_eq!(of("a"), None);
        assert_eq!(of("a two"), Some(Screen { device: "two".into(), head: 0 }));
        assert_eq!(of("a two 1"), Some(Screen { device: "two".into(), head: 1 }));
    }

    #[test]
    fn lines_are_counted_and_not_places() {
        let log = "window 3 writes to window 3\nwindow 12 writes\nnobody writes\n";
        let lines = |text: &str| Expected::new(text).lines_in(log, &Numbers::new());
        assert_eq!((lines("window"), lines("window {n} writes"), lines("window 3"), lines("somebody")), (2, 2, 1, 0));
    }

    #[test]
    fn a_number_can_be_compared_with_one_seen_before() {
        let known = Numbers::from([("quiet".into(), "1,500".into()), ("busy".into(), "2000".into())]);
        let compared = |words: &str| {
            let words = words.split(' ').map(String::from).collect();
            number_and_limit(&Words { name: "at-most".into(), words }, &known)
        };
        assert_eq!(compared("busy 3000").unwrap(), (2000.0, 3000.0));
        assert_eq!(compared("busy quiet").unwrap(), (2000.0, 1500.0));
        assert_eq!(compared("busy quiet 1.5").unwrap(), (2000.0, 2250.0));
        assert_eq!(compared("busy quiet 2 400").unwrap(), (2000.0, 3400.0));
        for wrong in ["busy", "nobody 5", "busy nobody", "busy quiet much"] {
            assert!(compared(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_an_emulated_machine_is_waited_for_until_it_rests() {
        assert!(parse("wait-idle\nwait-idle 60\n").is_ok());
        assert!(parse("option accel whpx\nwait-idle\n").is_err());
    }

    #[test]
    fn text_from_before_the_last_action_is_old() {
        let folder = std::env::temp_dir().join(format!("duffos-serial-log-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut log = SerialLog::new(&folder);
        let said = |text: &str| fs::write(folder.join("serial.log"), text).unwrap();
        // Nothing was done yet, so nothing is old.
        said("start\r\n");
        assert!(!log.is_old(1));
        // The first key, and what it sets going; the end of a line counts
        // as one character.
        log.action();
        said("start\r\nmenu\r\n");
        assert!(log.is_old("start\n".len()));
        assert!(!log.is_old("start\nmenu".len()));
        // A second key without a wait between the two: what the first one
        // sets going can still be waited for.
        log.action();
        assert!(!log.is_old("start\nmenu".len()));
        // After a wait the next key makes everything old that is there.
        log.waited = true;
        log.action();
        said("start\r\nmenu\r\nclosed\r\n");
        assert!(log.is_old("start\nmenu\n".len()));
        assert!(!log.is_old("start\nmenu\nclosed".len()));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_pixel_is_found_in_a_picture() {
        // Three wide, two high; one of the bytes is a line feed.
        let mut picture = b"P6\n3 2\n255\n".to_vec();
        picture.extend([0, 1, 2, 10, 32, 5, 6, 7, 8, 0xD7, 0xE4, 0xE9, 12, 13, 14, 15, 16, 255]);
        assert_eq!(pixel_of(&picture, 0, 0).as_deref(), Some("000102"));
        assert_eq!(pixel_of(&picture, 1, 0).as_deref(), Some("0a2005"));
        assert_eq!(pixel_of(&picture, 0, 1).as_deref(), Some("d7e4e9"));
        assert_eq!(pixel_of(&picture, 2, 1).as_deref(), Some("0f10ff"));
        for (x, y) in [(3, 0), (0, 2), (3, 2)] {
            assert_eq!(pixel_of(&picture, x, y), None);
        }
        // Cut off, another format, nothing.
        assert_eq!(pixel_of(&picture[..picture.len() - 1], 2, 1), None);
        assert_eq!(pixel_of(b"P5\n3 2\n255\n0123456789", 0, 0), None);
        assert_eq!(pixel_of(b"P6\n3", 0, 0), None);
        assert_eq!(pixel_of(b"", 0, 0), None);
    }

    #[test]
    fn a_text_without_a_number_is_found_as_it_is() {
        assert_eq!(found("free", "all of it is free, and free it stays"), Some("free"));
        let place = Expected::new("free").find("it is free, free", &Numbers::new()).unwrap().place;
        assert_eq!(place, 6..10);
        assert_eq!(found("full", "all of it is free"), None);
        assert_eq!(found("", "anything"), Some(""));
        // Braces that are no number are themselves.
        for text in ["-_=+[]{};:", "{", "{n", "{ n}", "{m}", "{n:}", "{n:a b}", "{{n:x"] {
            assert_eq!(Expected::new(text), Expected(vec![Piece::Text(text.into())]), "{text}");
            assert_eq!(found(text, &format!("before {text} after")), Some(text));
        }
    }

    #[test]
    fn a_number_is_any_number() {
        for number in ["8", "0", "81.0", "57,654", "1,024.5", "2.0.0"] {
            let log = format!("Mounted; 84.6 MiB total, {number} MiB free, clusters");
            assert_eq!(found("total, {n} MiB free", &log), Some(format!("total, {number} MiB free").as_str()));
        }
        assert_eq!(found("{n} items", "/Home: 3 things, 12 items"), Some("12 items"));
        assert_eq!(found("/Home: {n}", "/Home: none, /Home: 12, 13"), Some("/Home: 12"));
        assert_eq!(found("({n} files, {n} folders;", "(37 files, 12 folders; freed 0)"), Some("(37 files, 12 folders;"));
        for (expected, log) in [
            ("{n} items", "no items"),
            ("{n} items", " items"),
            ("{n} files, {n} folders", "37 files, some folders"),
            // Neither a point nor a comma is a number, nor begins one.
            ("total, {n} MiB", "total, . MiB"),
            ("total,{n} MiB", "total,.5 MiB"),
        ] {
            assert_eq!(found(expected, log), None, "{expected} in {log}");
        }
    }

    #[test]
    fn a_number_is_always_the_whole_one() {
        assert_eq!(found("{n} MiB", "81.0 MiB"), Some("81.0 MiB"));
        assert_eq!(found("disk {n}", "disk 128 of 200"), Some("disk 128"));
        // The point that ends a sentence is not in it, nor is the comma
        // before a blank.
        assert_eq!(found("ports: {n}.", "ports: 5."), Some("ports: 5."));
        assert_eq!(found("{n}, {n}", "5, 6"), Some("5, 6"));
        // "81" and ".0" are not two texts here.
        assert_eq!(found("{n}.0 MiB", "81.0 MiB"), None);
        assert_eq!(found("{n}1 items", "11 items"), None);
        // Nor does a text begin in the middle of a number.
        let known = Numbers::from([("free".into(), "1.0".into())]);
        assert!(!Expected::new("{n:free} MiB free").is_in("81.0 MiB free", &known));
        assert!(!Expected::new("{n:all} of {n:all}").is_in("15 of 5", &Numbers::new()));
        assert!(Expected::new("{n:all} of {n:all}").is_in("15 of 5, 5 of 5", &Numbers::new()));
    }

    #[test]
    fn a_list_can_have_more_names() {
        let tasks = "system: kernel, idle, desktop{more}; on ";
        for more in ["", ", power", ", power, memory-2, usb"] {
            let log = format!("programs: Clock; system: kernel, idle, desktop{more}; on Clock");
            assert_eq!(found(tasks, &log), Some(format!("system: kernel, idle, desktop{more}; on ").as_str()));
        }
        for log in ["system: kernel, idle, desktop, ; on ", "system: kernel, idle, desktops; on ", "system: kernel, idle; on "] {
            assert_eq!(found(tasks, log), None, "{log}");
        }
        // Without a name before it there is no list.
        assert_eq!(Expected::new("{more}"), Expected(vec![Piece::Text("{more}".into())]));
    }

    #[test]
    fn the_search_goes_on_behind_a_place_that_does_not_fit() {
        assert_eq!(found("aa{n}", "aaa5"), Some("aa5"));
        assert_eq!(found("disk {n} is used", "disk 0 is not used, disk 1 is used"), Some("disk 1 is used"));
        assert_eq!(found("— {n} KiB", "— none — é — 64 KiB"), Some("— 64 KiB"));
    }

    #[test]
    fn a_number_at_the_end_is_waited_for_until_it_is_complete() {
        let free = Expected::new("free: {n}");
        for (so_far, more) in [("free: 8", true), ("free: 81.", true), ("free: 57,", true), ("free: 81.0\n", false)] {
            let end = free.find(so_far, &Numbers::new()).unwrap().place.end;
            assert_eq!(free.may_go_on(&so_far[end..]), more, "{so_far:?}");
        }
        assert!(!free.may_go_on(". And"));
        // What follows a number in the text says that it is complete.
        assert!(!Expected::new("{n} MiB").may_go_on(""));
    }

    #[test]
    fn a_number_with_a_name_is_the_same_everywhere() {
        let mut known = Numbers::new();
        let free = Expected::new("{n:free} MiB free");
        let found = free.find("84.6 MiB total, 81.0 MiB free", &known).unwrap();
        assert_eq!(found.numbers, Numbers::from([("free".into(), "81.0".into())]));
        known.extend(found.numbers);
        assert!(free.is_in("80.9 MiB free, later 81.0 MiB free", &known));
        assert!(!free.is_in("80.9 MiB free", &known));
        // Another name is another number, and `{n}` has none.
        assert!(Expected::new("{n:left} MiB free, {n}").is_in("80.9 MiB free, 7", &known));
        // Twice in one text.
        let twice = Expected::new("read {n:all} of {n:all}");
        assert!(twice.is_in("read 5 of 6, read 6 of 6", &Numbers::new()));
        assert!(!twice.is_in("read 5 of 6", &Numbers::new()));
    }

    #[test]
    fn what_was_seen_can_be_typed() {
        let known = Numbers::from([("old".into(), "0.6.0".into())]);
        assert_eq!(with_numbers("ls /{n:old}/a {b} {n}", &known).unwrap(), "ls /0.6.0/a {b} {n}");
        assert_eq!(with_numbers("", &known).unwrap(), "");
        assert!(with_numbers("ls /{n:new}", &known).is_err());
    }

    #[test]
    fn a_recovery_key_is_remembered_and_typed() {
        const KEY: &str = "HPTMP-X9ZA6-J1VSY-MQJ0C-4E7PN-8F7X3-MVJW7-3571E";
        let log = format!("setup| recovery key: {KEY}\nsetup| closed");
        let told = Expected::new("recovery key: {key:disk}");
        let known = told.find(&log, &Numbers::new()).unwrap().numbers;
        assert_eq!(with_numbers("{key:disk}", &known).unwrap(), KEY);
        assert!(with_numbers("{key:other}", &known).is_err());
        // The same name stands for the same key, and half a key is none.
        assert!(!told.is_in(&log.replace("X9", "X8"), &known));
        assert!(!told.is_in(&log.replace("-3571E", ""), &Numbers::new()));
    }
}
