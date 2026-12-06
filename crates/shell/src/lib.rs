//! The DuffOS command prompt: everything about it that needs neither a
//! screen nor a keyboard.
//!
//! * [`parse`] takes a command line apart,
//! * [`editor`] is the line editor with its history,
//! * [`Shell`] runs the built-in commands.
//!
//! The shell reaches the rest of the system only through the [`Env`] trait.
//! In the kernel that is the terminal window and the file system service; in
//! the tests of this crate it is a FAT32 volume in memory.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod commands;
pub mod editor;
mod output;
pub mod parse;
pub mod screen;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, Metadata, WriteMode, path};

use output::Output;

/// What the shell needs from the system it runs on.
///
/// The file operations take normalized absolute paths and behave like the
/// ones of [`duffos_fs::FileSystem`].
pub trait Env {
    /// Shows text in the terminal. `\n` starts a new line.
    fn print(&mut self, text: &str);

    /// Empties the terminal.
    fn clear_screen(&mut self);

    /// Whether Ctrl+C was pressed since the last call. Commands that run for
    /// long ask this now and then, and stop when the answer is yes.
    fn interrupted(&mut self) -> bool;

    /// The kernel log, one message per line.
    fn kernel_log(&mut self) -> String;

    /// Lists a folder.
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError>;

    /// Describes one file or folder.
    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError>;

    /// Reads from a file starting at `offset`; returns the number of bytes read.
    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError>;

    /// Writes `data` to a file, creating it if necessary.
    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError>;

    /// Creates an empty folder.
    fn create_dir(&mut self, path: &str) -> Result<(), FsError>;

    /// Removes a file or an empty folder.
    fn remove(&mut self, path: &str) -> Result<(), FsError>;

    /// Opens Notepad in a window of its own: with the file at `path`, or
    /// empty. The error is a sentence that says why it could not be opened.
    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String>;
}

/// What the caller has to do after a command line was executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing special: show the prompt again.
    Continue,
    /// `reboot` was entered: restart the computer.
    Reboot,
    /// `shutdown` was entered: turn the computer off.
    Shutdown,
}

/// The state of a command prompt: its current folder.
pub struct Shell {
    /// Normalized absolute path, spelled as the names are stored on the volume.
    cwd: String,
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl Shell {
    /// A shell whose current folder is the root.
    pub fn new() -> Self {
        Self { cwd: path::ROOT.into() }
    }

    /// The current folder.
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// The text shown in front of the command line.
    pub fn prompt(&self) -> String {
        format!("{}> ", self.cwd)
    }

    /// Turns a path from the command line into a normalized absolute one.
    /// An empty path names nothing: it is an error rather than another way
    /// to write the current folder.
    fn resolve(&self, path: &str) -> Result<String, FsError> {
        if path.is_empty() {
            return Err(FsError::InvalidName);
        }
        Ok(path::normalize(&self.cwd, path))
    }

    /// Runs one command line. Everything the command has to say, error
    /// messages included, is shown through `env`; afterwards the terminal is
    /// at the start of a line.
    pub fn execute(&mut self, line: &str, env: &mut dyn Env) -> Outcome {
        let parse::CommandLine { words, redirect } = match parse::parse(line) {
            Ok(command_line) => command_line,
            Err(error) => {
                env.print(&format!("syntax error: {error}\n"));
                return Outcome::Continue;
            }
        };
        // The command is looked up before the output file is touched, so
        // that a misspelled command does not empty a file.
        let command = match words.first() {
            Some(name) => match commands::find(name) {
                Some(command) => Some(command),
                None => {
                    env.print(&format!("{name}: unknown command (type \"help\" for the list)\n"));
                    return Outcome::Continue;
                }
            },
            None => None,
        };

        let mut output = Output::new(env, command);
        if let Some(redirect) = redirect {
            // The file is created or emptied first; the output is then added
            // to it piece by piece.
            let mode = if redirect.append { WriteMode::Append } else { WriteMode::Replace };
            let created = self.resolve(&redirect.path).and_then(|target| {
                output.env().write(&target, &[], mode)?;
                Ok(target)
            });
            match created {
                Ok(target) => output.redirect(target, redirect.path),
                Err(error) => {
                    output.error(&redirect.path, error);
                    return Outcome::Continue;
                }
            }
        }
        let outcome = match command {
            Some(command) => command.run(self, &words[1..], &mut output),
            None => Outcome::Continue,
        };
        output.finish();
        outcome
    }
}
