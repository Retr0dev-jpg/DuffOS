//! What a command has of the shell while it runs: where its output and its
//! error messages go, what it is given to read, and the system behind it.
//!
//! Both go to the terminal unless the command line sends them elsewhere:
//! to a file, or to the next command.
//!
//! What a command tells the user is in the language of the user: what is
//! wrong, what it has done, what it asks. An error is therefore handed over
//! as something that says itself ([`Say`]), and not as a text, which nobody
//! could see whether it was translated. What a command finds is written as it
//! is, in every language: the next command, or a script, may read it.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt;

use duffos_fs::FsError;
use duffos_lang::{Plain, Say, Speaker, Word, said, say, shown, t, tf, tr};

use crate::commands::{Command, all_about};
use crate::io::{Filled, Io, Lost, Source, Target};
use crate::jobs::{self, Jobs};
use crate::programs::{Await, Passed};
use crate::run::{Leave, State, run_inside};
use crate::{Env, Shell};

/// How a command ended that did not do all it was asked for, and one that
/// was called the wrong way. Zero says that all went well.
pub(crate) const FAILED: i32 = 1;
pub(crate) const WRONG_CALL: i32 = 2;

/// What is shown in place of bytes that are not valid UTF-8.
const REPLACEMENT: char = '\u{FFFD}';

/// Turns a stream of bytes into text, one piece at a time. A character that
/// is cut in two by the end of a piece is completed by the next piece.
#[derive(Default)]
pub(crate) struct Utf8Decoder {
    /// The beginning of a character whose end has not arrived yet.
    pending: Vec<u8>,
}

impl Utf8Decoder {
    /// Decodes the next piece and appends the text to `text`.
    pub fn push(&mut self, bytes: &[u8], text: &mut String) {
        let joined;
        let mut rest = if self.pending.is_empty() {
            bytes
        } else {
            self.pending.extend_from_slice(bytes);
            joined = core::mem::take(&mut self.pending);
            &joined[..]
        };
        while !rest.is_empty() {
            let error = match core::str::from_utf8(rest) {
                Ok(valid) => {
                    text.push_str(valid);
                    return;
                }
                Err(error) => error,
            };
            let (valid, after) = rest.split_at(error.valid_up_to());
            // Cannot fail: this part was just found to be valid.
            text.push_str(core::str::from_utf8(valid).unwrap_or_default());
            match error.error_len() {
                Some(invalid) => {
                    text.push(REPLACEMENT);
                    rest = &after[invalid..];
                }
                None => {
                    // The piece ends in the middle of a character.
                    self.pending.extend_from_slice(after);
                    return;
                }
            }
        }
    }

    /// Ends the stream: a character that never got its end counts as invalid.
    pub fn finish(&mut self, text: &mut String) {
        if !self.pending.is_empty() {
            self.pending.clear();
            text.push(REPLACEMENT);
        }
    }
}

/// What is wrong, behind the name of the thing it is wrong with.
pub(crate) struct About<'a>(pub &'a str, pub &'a dyn Say);

impl Say for About<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        Plain(self.0).say(to)?;
        Plain(": ").say(to)?;
        self.1.say(to)
    }
}

/// A folder was gone through as far as it can be read.
pub(crate) struct NotAll(pub FsError);

impl Say for NotAll {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        say!(to, "not everything in it can be read: {why}", why = self.0)
    }
}

/// Whether what was typed is a yes. The one that people know from other
/// systems is one in every language.
fn is_a_yes(answer: &str) -> bool {
    let answer = answer.trim().to_lowercase();
    ["y", "yes"].contains(&answer.as_str()) || tr("y yes|answers").split(' ').any(|yes| yes == answer)
}

/// The output of one command, and what else it works with.
pub(crate) struct Output<'a> {
    env: &'a mut dyn Env,
    state: &'a mut State,
    io: Io,
    command: Option<&'static Command>,
    /// The output is that of a program, which the command line names so.
    program: Option<String>,
    /// How the command ends as far as it is known: zero until something
    /// goes wrong.
    status: i32,
    pub decoder: Utf8Decoder,
}

impl<'a> Output<'a> {
    pub fn new(env: &'a mut dyn Env, state: &'a mut State, io: Io, command: Option<&'static Command>) -> Self {
        Self {
            env,
            state,
            io,
            command,
            program: None,
            status: 0,
            decoder: Utf8Decoder::default(),
        }
    }

    /// Says that the output is that of a program and not of a command.
    /// `name` is what stands in front of error messages about it.
    pub fn of_program(&mut self, name: &str) {
        self.program = Some(String::from(name));
    }

    /// The system the command works on.
    pub fn env(&mut self) -> &mut dyn Env {
        self.env
    }

    /// How the command ended so far.
    pub fn status(&self) -> i32 {
        self.status
    }

    /// Sets how the command ends, for whoever asks with `if` or `$?`. An
    /// error message does it by itself.
    pub fn set_status(&mut self, status: i32) {
        self.status = status;
    }

    /// Whether the command can take so many bytes of the stack.
    pub fn has_room_for(&self, bytes: usize) -> bool {
        self.state.stack.has_room_for(bytes)
    }

    /// How many loops are around the command, as far as it can leave them.
    pub fn loops(&self) -> u32 {
        self.state.loops
    }

    /// What error messages begin with: the name of the command or of the
    /// program.
    fn name(&self) -> Option<&str> {
        self.command.map(|command| command.name).or(self.program.as_deref())
    }

    /// Whether the command was given something to read.
    pub fn has_input(&self) -> bool {
        self.io.input.is_some()
    }

    /// What the command was given to read.
    pub fn input(&self) -> Option<Rc<RefCell<Source>>> {
        self.io.input.clone()
    }

    /// Reads what the command was given. Zero says that there is no more,
    /// or that the rest could not be read, which has been told then.
    pub fn read(&mut self, buffer: &mut [u8]) -> usize {
        self.io.input.clone().map_or(0, |input| self.read_from(&input, buffer))
    }

    /// The same with any input.
    pub fn read_from(&mut self, input: &RefCell<Source>, buffer: &mut [u8]) -> usize {
        if self.fill(input, false) { input.borrow_mut().take(buffer) } else { 0 }
    }

    /// Reads one line with its end, or its first `most` bytes. Without any
    /// input, the user is asked to type one. An empty answer says that
    /// there is no more.
    pub fn read_line(&mut self, most: usize) -> Vec<u8> {
        let Some(input) = self.io.input.clone() else {
            return match self.typed_line() {
                Some(mut line) => {
                    line.push('\n');
                    line.into_bytes()
                }
                None => Vec::new(),
            };
        };
        self.read_line_from(&input, most)
    }

    /// The same with any input.
    pub fn read_line_from(&mut self, input: &RefCell<Source>, most: usize) -> Vec<u8> {
        let mut line = Vec::new();
        while line.len() < most && line.last() != Some(&b'\n') && self.fill(input, true) {
            input.borrow_mut().take_line(most - line.len(), &mut line);
        }
        line
    }

    /// Lets the user type a line. `None` if he has pressed Ctrl+C instead.
    fn typed_line(&mut self) -> Option<String> {
        self.state.at_line_start = true;
        let line = self.env.read_line(&self.state.jobs.clone());
        self.state.interrupted |= line.is_none();
        line
    }

    /// Gets something that can be read, and waits for whoever writes it.
    /// `false`: there is no more, or it cannot be read, which has been told
    /// then, or Ctrl+C was pressed.
    fn fill(&mut self, input: &RefCell<Source>, for_a_line: bool) -> bool {
        loop {
            let filled = input.borrow_mut().fill(for_a_line, self.env);
            match filled {
                Ok(Filled::Something) => return true,
                Ok(Filled::End) => return false,
                Ok(Filled::Later(stream)) => {
                    if !self.wait_for(&Await::Read(stream)) {
                        return false;
                    }
                }
                Err((shown, error)) => {
                    self.error(&shown, &error);
                    return false;
                }
            }
        }
    }

    /// Waits for this, and hands on what other programs read and write
    /// meanwhile. `false`: Ctrl+C was pressed first. That can have been before
    /// this wait, by a command that has not looked for it yet, and is not told a
    /// second time.
    fn wait_for(&mut self, what: &Await) -> bool {
        while !self.state.interrupted {
            if jobs::carry_on(Some(what), true, self.env, self.state) {
                return true;
            }
            self.interrupted();
        }
        false
    }

    fn interrupted(&mut self) -> bool {
        self.state.interrupted |= self.env.interrupted();
        self.state.interrupted
    }

    /// The programs that run beside this command.
    pub fn jobs(&self) -> Jobs {
        self.state.jobs.clone()
    }

    /// Waits until the job `id` is over. `false`: Ctrl+C was pressed first.
    /// If the job is `in_front`, that is what ends it.
    pub fn wait_for_job(&mut self, id: u32, in_front: bool) -> bool {
        jobs::wait_until_over(id, in_front, self.env, self.state)
    }

    /// Ends the programs of the job `id`.
    pub fn end_job(&mut self, id: u32) {
        self.jobs().end(id, self.env);
    }

    /// Takes a job that is over out of the list, and says how its programs have
    /// ended as if they had been in front. With `tested`, only what the
    /// number does not say. Answers how the last one has ended.
    pub fn close_job(&mut self, id: u32, tested: bool) -> i32 {
        jobs::close(id, tested, self.env, self.state).pop().unwrap_or(0)
    }

    /// Whether somebody is there who can answer a question: what runs was
    /// typed at the prompt, and stands in no script.
    pub fn can_ask(&self) -> bool {
        self.state.typed && self.state.file.is_none()
    }

    /// Asks the user, and takes the answer from what is typed even if the
    /// command was given something else to read. Everything but a yes is a no.
    pub fn ask(&mut self, question: &str) -> bool {
        let name = self.name().unwrap_or_default();
        let question = format!("{name}: {question} {} ", tr("(y/n)"));
        if !self.state.at_line_start {
            self.terminal("\n");
        }
        self.terminal(&question);
        self.typed_line().is_some_and(|answer| is_a_yes(&answer))
    }

    /// Runs another command while this one waits for it, with the streams of
    /// this one. What it changes in the shell does not stay. Answers how it
    /// ended; after an error nothing else is to run, and the shell is to be
    /// told so ([`crate::run::Request::Leave`]).
    pub fn run(&mut self, shell: &Shell, words: &[String]) -> Result<i32, Leave> {
        run_inside(shell, words, self.env, self.state, &self.io)
    }

    fn terminal(&mut self, text: &str) {
        if !text.is_empty() {
            self.env.print(text);
            self.state.at_line_start = text.ends_with('\n');
        }
    }

    /// Writes bytes as they are when the output goes to a file or to
    /// another command; shows them as text (UTF-8) when it goes to the
    /// terminal.
    pub fn bytes(&mut self, data: &[u8]) {
        if let Err(lost) = self.write(data) {
            self.lost(lost);
        }
    }

    /// The same, and whoever calls says what was lost.
    pub fn write(&mut self, data: &[u8]) -> Result<(), Lost> {
        if self.io.out.is_screen() {
            let mut text = String::with_capacity(data.len());
            self.decoder.push(data, &mut text);
            self.terminal(&text);
            return Ok(());
        }
        self.put(&self.io.out.clone(), data)
    }

    /// Writes bytes to something other than the terminal, and waits for room.
    fn put(&mut self, target: &Target, mut data: &[u8]) -> Result<(), Lost> {
        let Target::Stream(to) = target else {
            return target.write(data, self.env);
        };
        while !data.is_empty() && !to.is_over.get() {
            match to.stream.write(data) {
                Passed::Bytes(count) => data = &data[count.min(data.len())..],
                Passed::Nothing => {
                    if !self.wait_for(&Await::Write(to.stream.clone())) {
                        break;
                    }
                }
                // Whoever has read it has seen enough. That needs no words.
                Passed::Over => {
                    to.is_over.set(true);
                    self.status = FAILED;
                }
            }
        }
        Ok(())
    }

    /// Marks the end of a run of [`Output::bytes`] that belongs together
    /// (one file): a character must not continue across it.
    pub fn end_of_bytes(&mut self) {
        let mut text = String::new();
        self.decoder.finish(&mut text);
        self.terminal(&text);
    }

    /// Writes text.
    pub fn text(&mut self, text: &str) {
        if self.io.out.is_screen() {
            self.terminal(text);
        } else {
            self.bytes(text.as_bytes());
        }
    }

    /// Writes a line of text.
    pub fn line(&mut self, text: &str) {
        self.text(&format!("{text}\n"));
    }

    /// Writes what was collected for a file.
    pub fn flush(&mut self) {
        for target in [self.io.out.clone(), self.io.err.clone()] {
            if let Err(lost) = target.flush(self.env) {
                self.lost(lost);
            }
        }
    }

    /// Sends the rest of the output to a file.
    pub fn send_to(&mut self, target: Target) {
        self.io.out = target;
    }

    /// Writes bytes to a file beside the output, or writes what was collected
    /// for it if there are none.
    pub fn write_to(&mut self, target: &Target, data: &[u8]) {
        let written = if data.is_empty() { target.flush(self.env) } else { target.write(data, self.env) };
        if let Err(lost) = written {
            self.lost(lost);
        }
    }

    /// Says that output did not get where it was to go.
    pub fn lost(&mut self, lost: Lost) {
        match lost {
            Lost::File(shown, error) => self.error(&shown, &error),
            Lost::TooLong => self.failure(&Word(t!("the output is too long to be handed on"))),
        }
    }

    /// Clears the terminal.
    pub fn clear_screen(&mut self) {
        self.env.clear_screen();
        self.state.at_line_start = true;
    }

    /// Shows `<command>: <subject>: <reason>` in the terminal; without a
    /// command or a program (a line that is only a redirection) the subject
    /// comes first.
    pub fn error(&mut self, subject: &str, reason: &dyn Say) {
        // An empty name is shown as a pair of quotes, so that the message
        // does not look as if a word were missing.
        let subject = if subject.is_empty() { "\"\"" } else { subject };
        self.failure(&About(subject, reason));
    }

    /// Shows `<program>: <reason>` in the terminal: something about the
    /// program itself, not about one of the things it was called with.
    pub fn failure(&mut self, reason: &dyn Say) {
        let reason = shown(reason);
        let message = match self.name() {
            Some(name) => format!("{name}: {reason}\n"),
            None => format!("{reason}\n"),
        };
        self.status = FAILED;
        self.message(&message);
    }

    /// Shows an error about the way the command was called, together with
    /// the right way.
    pub fn usage_error(&mut self, problem: &dyn Say) {
        let Some(command) = self.command else {
            return;
        };
        let problem = tf!("{problem} (usage: {usage})", problem = shown(problem), usage = command.call());
        self.message(&format!("{}: {problem}\n", command.name));
        self.status = WRONG_CALL;
    }

    /// The same for a word that is one too many, or that means nothing.
    pub fn unexpected(&mut self, word: &str) {
        self.usage_error(&said!("unexpected argument \"{word}\"", word = Plain(word)));
    }

    /// Shows what the command can do.
    pub fn help(&mut self) {
        if let Some(command) = self.command {
            self.text(&all_about(command));
        }
    }

    /// Shows an error message. In a script the file and the line stand in
    /// front of it.
    fn message(&mut self, message: &str) {
        let place = match &self.state.file {
            Some(file) => tf!("{file}: line {line}: ", file = file, line = self.state.line),
            None => String::new(),
        };
        self.remark(&format!("{place}{message}"));
    }

    /// Shows a line where the error messages go.
    pub fn remark(&mut self, line: &str) {
        if !self.io.err.is_screen() && !self.io.err.failed() {
            match self.put(&self.io.err.clone(), line.as_bytes()) {
                Ok(()) => return,
                Err(lost) => self.lost(lost),
            }
        }
        if !self.state.at_line_start {
            self.terminal("\n");
        }
        self.terminal(line);
    }

    /// Whether the command should stop: Ctrl+C was pressed, or its output can
    /// no longer be written. Commands ask this between the steps of long work,
    /// so it is also when the programs that run beside them get what they need.
    pub fn stopped(&mut self) -> bool {
        if !self.state.interrupted {
            jobs::carry_on(None, false, self.env, self.state);
            self.interrupted();
        }
        self.state.interrupted || self.io.out.failed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(pieces: &[&[u8]]) -> String {
        let mut decoder = Utf8Decoder::default();
        let mut text = String::new();
        for piece in pieces {
            decoder.push(piece, &mut text);
        }
        decoder.finish(&mut text);
        text
    }

    #[test]
    fn decodes_whole_text() {
        assert_eq!(decode(&[b"plain text\n"]), "plain text\n");
        assert_eq!(decode(&["gr\u{fc}n \u{2014} \u{1f600}".as_bytes()]), "gr\u{fc}n \u{2014} \u{1f600}");
        assert_eq!(decode(&[]), "");
        assert_eq!(decode(&[b"", b""]), "");
    }

    #[test]
    fn characters_may_be_cut_anywhere() {
        let text = "a\u{fc}b\u{2014}c\u{1f600}d";
        let bytes = text.as_bytes();
        for first in 0..=bytes.len() {
            for second in first..=bytes.len() {
                let pieces = [&bytes[..first], &bytes[first..second], &bytes[second..]];
                assert_eq!(decode(&pieces), text, "cut at {first} and {second}");
            }
        }
        // One byte at a time.
        let single: Vec<&[u8]> = bytes.chunks(1).collect();
        assert_eq!(decode(&single), text);
    }

    #[test]
    fn invalid_bytes_are_replaced() {
        assert_eq!(decode(&[b"a\xffb"]), "a\u{fffd}b");
        assert_eq!(decode(&[b"\x80\x80"]), "\u{fffd}\u{fffd}");
        // A character that is cut off by something else.
        assert_eq!(decode(&[b"a\xe2\x80", b"b"]), "a\u{fffd}b");
        // A character that never ends.
        assert_eq!(decode(&[b"a\xf0\x9f"]), "a\u{fffd}");
        assert_eq!(decode(&[b"a\xf0", b"\x9f", b"\x98"]), "a\u{fffd}");
        // Bytes that are not text at all.
        let noise: Vec<u8> = (0..=255).collect();
        let shown = decode(&[&noise[..100], &noise[100..]]);
        assert!(shown.starts_with("\0\u{1}"));
        assert_eq!(shown.chars().filter(|ch| *ch == REPLACEMENT).count(), 128);
    }
}
