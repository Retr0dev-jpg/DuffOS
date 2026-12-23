//! The DuffOS command prompt: everything about it that needs neither a
//! screen nor a keyboard.
//!
//! * [`parse`] takes a command line apart,
//! * [`editor`] is the line editor with its history,
//! * [`net`] holds what the commands for the network share,
//! * [`Shell`] runs the built-in commands, each of them a file under
//!   `commands/`, and the programs that are named by the path of their file.
//!
//! The shell reaches the rest of the system only through the [`Env`] trait.
//! In the kernel that is the terminal window and the file system service; in
//! the tests of this crate it is a FAT32 volume in memory.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod commands;
pub mod editor;
pub mod net;
mod output;
pub mod parse;
pub mod screen;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, Metadata, WriteMode, path};
use duffos_net::peers::{Neighbour, Pong, SocketInfo};
use duffos_net::{Ipv4, Status};

use net::NetError;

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

    /// Puts the file at `from` in the place of the one at `to`, if there is
    /// one, in one step.
    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError>;

    /// Waits until every change made so far is on the disk for good.
    fn sync(&mut self) -> Result<(), FsError>;

    /// Opens Notepad in a window of its own: with the file at `path`, or
    /// empty. The error is a sentence that says why it could not be opened.
    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String>;

    /// Starts the program whose executable is the file at `path`, with the
    /// given arguments. `folder` is the current folder of the prompt, which
    /// becomes the folder of the program: paths it is given that do not
    /// begin at the root are read from there. The shell runs one program at
    /// a time and stays with it until [`Env::read_program`] says that it is
    /// over. The error is a sentence that says why it could not be started.
    fn start_program(&mut self, path: &str, arguments: &[String], folder: &str) -> Result<(), String>;

    /// Takes what the program has written since the last call, waiting a
    /// moment for something to come if there is nothing.
    fn read_program(&mut self, buffer: &mut [u8]) -> ProgramRead;

    /// Asks for the program to be ended. It is over when
    /// [`Env::read_program`] says so.
    fn end_program(&mut self);

    /// The values of the registry at or below `key` (all of them if it is
    /// empty): whole keys and their values as the registry writes them, in
    /// the order of the keys. The error is a sentence that says what is
    /// wrong with the key.
    fn registry_list(&mut self, key: &str) -> Result<Vec<(String, String)>, String>;

    /// Stores a value in the registry. `value` is written the way the
    /// registry writes values (`yes`, `42`, `Mist`, `"two words"`,
    /// `[a, b]`). The error is a sentence that says why it was not stored,
    /// or that it is in use and could not be written to the disk.
    fn registry_set(&mut self, key: &str, value: &str) -> Result<(), String>;

    /// Takes a value out of the registry. `Ok(false)`: there was none.
    fn registry_remove(&mut self, key: &str) -> Result<bool, String>;

    // The network. An environment that says nothing about it has none:
    // every command for the network then says that the computer has no
    // adapter.

    /// How the network stands.
    fn net_status(&mut self) -> Status {
        Status::default()
    }

    /// Asks the DHCP server for the address anew and waits for the answer.
    fn net_renew(&mut self) -> Result<(), NetError> {
        Err(NetError::NoNetwork)
    }

    /// Gives the address back to the DHCP server.
    fn net_release(&mut self) -> Result<(), NetError> {
        Err(NetError::NoNetwork)
    }

    /// The addresses of a name, waiting `timeout_ms` at the longest.
    fn net_resolve(&mut self, _name: &str, _timeout_ms: u64) -> Result<Vec<Ipv4>, NetError> {
        Err(NetError::NoNetwork)
    }

    /// Sends one echo request and waits for its answer. `number` tells
    /// the requests of one series apart.
    fn net_ping(&mut self, _address: Ipv4, _number: u16, _timeout_ms: u64) -> Result<Pong, NetError> {
        Err(NetError::NoNetwork)
    }

    /// The machines on the cable the system has heard from.
    fn net_neighbours(&mut self) -> Vec<Neighbour> {
        Vec::new()
    }

    /// Every socket of every program.
    fn net_sockets(&mut self) -> Result<Vec<SocketInfo>, NetError> {
        Err(NetError::NoNetwork)
    }

    /// Opens a connection to a port of a machine. Answers a number that
    /// names the connection to the three functions below.
    fn net_connect(&mut self, _address: Ipv4, _port: u16, _timeout_ms: u64) -> Result<u32, NetError> {
        Err(NetError::NoNetwork)
    }

    /// Sends bytes over a connection; answers how many were taken.
    fn net_send(&mut self, _connection: u32, _bytes: &[u8], _timeout_ms: u64) -> Result<usize, NetError> {
        Err(NetError::Closed)
    }

    /// Receives bytes from a connection. Zero says that the other side
    /// has closed it and everything was read; [`NetError::TimedOut`] that
    /// nothing came in time.
    fn net_receive(&mut self, _connection: u32, _buffer: &mut [u8], _timeout_ms: u64) -> Result<usize, NetError> {
        Err(NetError::Closed)
    }

    /// Closes a connection.
    fn net_close(&mut self, _connection: u32) {}

    /// Lets this much time pass.
    fn wait_ms(&mut self, _milliseconds: u64) {}

    /// Milliseconds since some moment in the past, for measuring how long
    /// something took.
    fn now_ms(&mut self) -> u64 {
        0
    }
}

/// How a program came to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramEnd {
    /// It ended by itself, with this code. Zero means that all went well.
    Exited(i32),
    /// The system ended it; the text says what the program did.
    Faulted(String),
    /// It was ended from outside.
    Killed,
}

/// What [`Env::read_program`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramRead {
    /// The program wrote this many bytes; they are in the buffer.
    Bytes(usize),
    /// Nothing came in time. The program still runs.
    Nothing,
    /// The program is over, and everything it wrote has been read.
    Ended(ProgramEnd),
}

/// The ending of the name of an executable file.
const PROGRAM_ENDING: &str = ".app";
/// What a program writes is taken in pieces of this size.
const PROGRAM_READ_BYTES: usize = 1024;

/// Whether the first word of a command line names a file to run instead of
/// a command: it is a path, or it has the ending of an executable.
fn names_a_program(word: &str) -> bool {
    let ending = word.len().checked_sub(PROGRAM_ENDING.len()).and_then(|cut| word.get(cut..));
    word.contains('/') || ending.is_some_and(|ending| ending.eq_ignore_ascii_case(PROGRAM_ENDING))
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
        let mut program = None;
        let command = match words.first() {
            Some(name) => match commands::find(name) {
                Some(command) => Some(command),
                None if names_a_program(name) => match self.find_program(name, env) {
                    Ok(path) => {
                        program = Some(path);
                        None
                    }
                    Err(reason) => {
                        env.print(&format!("{name}: {reason}\n"));
                        return Outcome::Continue;
                    }
                },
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
        let outcome = match (command, program) {
            (Some(command), _) => (command.run)(self, &words[1..], &mut output),
            (None, Some(path)) => {
                run_program(&words[0], &path, &words[1..], &self.cwd, &mut output);
                Outcome::Continue
            }
            (None, None) => Outcome::Continue,
        };
        output.finish();
        outcome
    }

    /// The file that the first word of a command line names as a program:
    /// its normalized absolute path, or the reason why there is nothing to
    /// start. Whether the file is a program at all is for the system to say.
    fn find_program(&self, name: &str, env: &mut dyn Env) -> Result<String, String> {
        let found = self.resolve(name).and_then(|path| commands::stored_path(env, &path));
        match found {
            Ok((_, true)) => Err(format!("{}", FsError::IsAFolder)),
            Ok((path, false)) => Ok(path),
            Err(error) => Err(format!("{error}")),
        }
    }
}

/// Runs the program at `path` to its end. What it writes goes where the
/// output of a command goes; Ctrl+C ends it.
fn run_program(name: &str, path: &str, arguments: &[String], folder: &str, output: &mut Output<'_>) {
    output.of_program(name);
    if let Err(reason) = output.env().start_program(path, arguments, folder) {
        output.failure(reason);
        return;
    }
    let mut buffer = [0u8; PROGRAM_READ_BYTES];
    // Whether this prompt has asked for the program to be ended.
    let mut told_to_end = false;
    let end = loop {
        match output.env().read_program(&mut buffer) {
            ProgramRead::Bytes(count) => output.bytes(&buffer[..count.min(PROGRAM_READ_BYTES)]),
            ProgramRead::Nothing => {}
            ProgramRead::Ended(end) => break end,
        }
        // Ctrl+C, or a file that takes no more of what the program writes.
        if !told_to_end && output.stopped() {
            told_to_end = true;
            output.env().end_program();
        }
    };
    output.end_of_bytes();
    match end {
        ProgramEnd::Exited(0) => {}
        ProgramEnd::Exited(code) => output.failure(format_args!("ended with code {code}")),
        ProgramEnd::Faulted(reason) => output.failure(format_args!("the system ended it: {reason}")),
        // What was asked for here needs no words.
        ProgramEnd::Killed if told_to_end => {}
        ProgramEnd::Killed => output.failure("was ended from outside"),
    }
}
