//! Where the output of a command goes: the terminal, or a file when the
//! command line ends in `> file` or `>> file`.
//!
//! Error messages always go to the terminal.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::WriteMode;

use crate::Env;
use crate::commands::Command;

/// Output for a file is collected up to this size before it is written, so
/// that a command never keeps a whole file in memory.
const FLUSH_BYTES: usize = 16 * 1024;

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

struct FileTarget {
    /// Normalized absolute path.
    path: String,
    /// The path as it was typed, for error messages.
    shown: String,
    buffer: Vec<u8>,
}

/// The output of one command.
pub(crate) struct Output<'a> {
    env: &'a mut dyn Env,
    command: Option<&'static Command>,
    /// The output is that of a program, which the command line names so.
    program: Option<String>,
    file: Option<FileTarget>,
    /// Writing to the file failed; the rest of the output is thrown away.
    failed: bool,
    /// Ctrl+C was pressed while the command ran.
    interrupted: bool,
    /// Whether the last thing shown in the terminal ended a line.
    at_line_start: bool,
    decoder: Utf8Decoder,
}

impl<'a> Output<'a> {
    /// Output that goes to the terminal of `env`.
    pub fn new(env: &'a mut dyn Env, command: Option<&'static Command>) -> Self {
        Self {
            env,
            command,
            program: None,
            file: None,
            failed: false,
            interrupted: false,
            at_line_start: true,
            decoder: Utf8Decoder::default(),
        }
    }

    /// Sends everything except error messages to a file instead. The file
    /// must already exist; the output is added to its end.
    pub fn redirect(&mut self, path: String, shown: String) {
        self.file = Some(FileTarget {
            path,
            shown,
            buffer: Vec::new(),
        });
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

    /// What error messages begin with: the name of the command or of the
    /// program.
    fn name(&self) -> Option<&str> {
        self.command.map(|command| command.name).or(self.program.as_deref())
    }

    fn terminal(&mut self, text: &str) {
        if !text.is_empty() {
            self.env.print(text);
            self.at_line_start = text.ends_with('\n');
        }
    }

    fn flush(&mut self) {
        let Some(file) = &mut self.file else {
            return;
        };
        if file.buffer.is_empty() || self.failed {
            file.buffer.clear();
            return;
        }
        let result = self.env.write(&file.path, &file.buffer, WriteMode::Append);
        file.buffer.clear();
        if let Err(error) = result {
            self.failed = true;
            let shown = file.shown.clone();
            self.error(&shown, error);
        }
    }

    /// Writes bytes as they are when the output goes to a file; shows them as
    /// text (UTF-8) when it goes to the terminal.
    pub fn bytes(&mut self, mut data: &[u8]) {
        if self.file.is_none() {
            let mut text = String::with_capacity(data.len());
            self.decoder.push(data, &mut text);
            self.terminal(&text);
            return;
        }
        while !data.is_empty() && !self.failed {
            let Some(file) = &mut self.file else {
                return;
            };
            let room = FLUSH_BYTES - file.buffer.len();
            let (now, later) = data.split_at(room.min(data.len()));
            file.buffer.extend_from_slice(now);
            data = later;
            if file.buffer.len() == FLUSH_BYTES {
                self.flush();
            }
        }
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
        if self.file.is_some() {
            self.bytes(text.as_bytes());
        } else {
            self.terminal(text);
        }
    }

    /// Clears the terminal.
    pub fn clear_screen(&mut self) {
        self.env.clear_screen();
        self.at_line_start = true;
    }

    /// Shows `<command>: <subject>: <reason>` in the terminal; without a
    /// command or a program (a line that is only a redirection) the subject
    /// comes first.
    pub fn error(&mut self, subject: &str, reason: impl fmt::Display) {
        // An empty name is shown as a pair of quotes, so that the message
        // does not look as if a word were missing.
        let subject = if subject.is_empty() { "\"\"" } else { subject };
        let message = match self.name() {
            Some(name) => format!("{name}: {subject}: {reason}\n"),
            None => format!("{subject}: {reason}\n"),
        };
        self.message(&message);
    }

    /// Shows `<program>: <reason>` in the terminal: something about the
    /// program itself, not about one of the things it was called with.
    pub fn failure(&mut self, reason: impl fmt::Display) {
        let message = match self.name() {
            Some(name) => format!("{name}: {reason}\n"),
            None => format!("{reason}\n"),
        };
        self.message(&message);
    }

    /// Shows an error about the way the command was called, together with
    /// the right way.
    pub fn usage_error(&mut self, problem: impl fmt::Display) {
        let Some(command) = self.command else {
            return;
        };
        let name = command.name;
        let message = match command.arguments {
            "" => format!("{name}: {problem} (usage: {name})\n"),
            arguments => format!("{name}: {problem} (usage: {name} {arguments})\n"),
        };
        self.message(&message);
    }

    /// Shows a message in the terminal, on a line of its own.
    fn message(&mut self, message: &str) {
        if !self.at_line_start {
            self.terminal("\n");
        }
        self.terminal(message);
    }

    /// Whether the command should stop: Ctrl+C was pressed, or its output can
    /// no longer be written. Commands ask this between the steps of long work.
    pub fn stopped(&mut self) -> bool {
        if !self.interrupted && self.env.interrupted() {
            self.interrupted = true;
        }
        self.interrupted || self.failed
    }

    /// Writes what is still buffered and leaves the terminal at the start of
    /// a line, ready for the next prompt.
    pub fn finish(mut self) {
        self.flush();
        if self.interrupted {
            self.message("^C\n");
        } else if !self.at_line_start {
            self.terminal("\n");
        }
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
