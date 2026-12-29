//! The DuffOS command prompt: everything about it that needs neither a
//! screen nor a keyboard.
//!
//! * `lex` and `syntax` read the language, which is that of POSIX shells
//!   without some of its corners, and make a tree of commands of it,
//! * `expand` puts in what the words of a command stand for, with `vars`,
//!   `arith` and `glob` for the variables, the sums and the patterns,
//! * `run` runs the tree: the built-in commands, each of them a file under
//!   `commands/`, the programs that are named by the path of their file, and
//!   with `script` the files with commands in them,
//! * `io` and `output` are what a command has around it while it runs,
//!   `stack` says how much deeper it can go, and `memory` how much more it
//!   can hold,
//! * `programs` is what the shell needs of the system to have programs run,
//!   and `jobs` knows those that do, and hands on what they read and write,
//! * `options` and `input` are how a command finds out what it is asked for
//!   and gets what it reads; `regex` (the patterns of `grep`), `decimal` and
//!   `chars` are what some of them work with,
//! * [`editor`] is the line editor with its history,
//! * [`net`] holds what the commands for the network share,
//! * [`Shell`] is all of that for whoever has a line to be run.
//!
//! The shell reaches the rest of the system only through the [`Env`] trait.
//! In the program that is the terminal in its window and the calls of the
//! system; in the tests of this crate it is a FAT32 volume in memory.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod arith;
mod chars;
mod commands;
mod decimal;
pub mod editor;
mod expand;
mod glob;
mod input;
mod io;
mod jobs;
mod lex;
mod memory;
pub mod net;
mod options;
mod output;
mod programs;
mod regex;
mod run;
pub mod screen;
mod script;
mod stack;
mod syntax;
mod vars;
mod volumes;
mod walk;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::mem;

use duffos_boot::next::NextStart;
use duffos_fs::{Access, FsError, Listing, Metadata, Timestamp, WriteMode, path};
use duffos_lang::{shown, tr};
use duffos_net::peers::{Neighbour, Pong, SocketInfo};
use duffos_net::traffic::{Connection, Here, KeptOut, Traffic};
use duffos_net::status::Status6;
use duffos_net::{IpAddress, Status};
use duffos_pack::install::{Installed, UninstallError};

use io::{Io, LooksAfter, Source, Target};
pub use jobs::Jobs;
use memory::{Memory, Room};
use net::NetError;
use output::About;
pub use programs::{Await, Awaited, Ends, Passed, ProgramEnd, Reads, Start, Started, Stream, Woken, Writes};
use run::{Function, Leave, Request, Run, State, Switches};
use stack::Stack;
pub use vars::typed_path;
use vars::{Arguments, Variables};
pub use volumes::Volume;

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

    /// Lists a folder: all of it, or an error.
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError>;

    /// Lists what can be read of a folder of which a part is damaged, and says why there may
    /// be more in it. Whoever asks for this tells it ([`output::NotAll`]).
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.list(path).map(Listing::whole)
    }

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

    /// Gives a file or a folder another name, another place, or both.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError>;

    /// Waits until every change made so far on the volume that `path` is on is on the disk
    /// for good.
    fn sync(&mut self, path: &str) -> Result<(), FsError>;

    /// The name of the program that is in the way, if the last thing that was asked for came to
    /// [`FsError::InUse`] because a program has a file open.
    fn who_is_using_it(&mut self) -> Option<String> {
        None
    }

    // Whose files are. An environment that says nothing about it does not keep it, and has
    // no users.

    /// Whose a file or folder is and who may do what with it.
    fn access(&mut self, _path: &str) -> Result<Access, FsError> {
        Err(FsError::Unsupported("its file system does not do this"))
    }

    /// Changes the owner, the mode or both.
    fn set_access(&mut self, _path: &str, _owner: Option<u32>, _mode: Option<u16>) -> Result<(), FsError> {
        Err(FsError::Unsupported("its file system does not do this"))
    }

    /// The numbers and the names of the users of the computer: none without accounts.
    fn users(&mut self) -> Vec<(u32, String)> {
        Vec::new()
    }

    // The volumes. An environment that says nothing about them has none but the one its
    // files are on.

    /// The volumes there are, the one that the system runs from first, if it could be opened.
    fn volumes(&mut self) -> Result<Vec<Volume>, FsError> {
        Ok(Vec::new())
    }

    /// Opens the volume with this number.
    fn open_volume(&mut self, _id: u32) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    /// Closes it, and gets its disk ready to be taken out if nothing else on it is open.
    fn eject_volume(&mut self, _id: u32) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    /// Begins to look for damage on it, and with `repair` to repair it.
    fn check_volume(&mut self, _id: u32, _repair: bool) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    /// What the last check of it has found, in lines for the user.
    fn volume_report(&mut self, _id: u32) -> Result<String, FsError> {
        Err(FsError::NotFound)
    }

    /// Opens Notepad in a window of its own: with the file at `path`, or
    /// empty. The error is a sentence that says why it could not be opened.
    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String>;

    // The programs that the shell starts. An environment that says nothing about them can
    // start none.

    /// Makes a pipe. The error is a sentence that says why there is none.
    fn pipe(&mut self) -> Result<Ends, String> {
        Err(tr("this computer does not offer it").into())
    }

    /// Opens a file for a program that is to read it from this place on.
    fn open_to_read(&mut self, _path: &str, _place: u64) -> Result<Rc<dyn Stream>, FsError> {
        Err(FsError::NotFound)
    }

    /// Opens a file for a program that is to write behind what is in it.
    fn open_to_add(&mut self, _path: &str) -> Result<Rc<dyn Stream>, FsError> {
        Err(FsError::NotFound)
    }

    /// Starts a program. One program at a time can read what the user types. The error is a
    /// sentence that says why it could not be started.
    fn start(&mut self, _program: &Start<'_>) -> Result<Started, String> {
        Err(tr("this computer does not offer it").into())
    }

    /// How the program with this number has ended. `None`: it still runs. Once it has answered with
    /// an end, the system may give the number to somebody else.
    fn how_it_ended(&mut self, _program: u32) -> Option<ProgramEnd> {
        Some(ProgramEnd::Killed)
    }

    /// Asks for a program to be ended. It is over when [`Env::how_it_ended`] says so.
    fn end(&mut self, _program: u32) {}

    /// Finds out which of these things have happened. With `waits`, it waits until one of them has,
    /// or something else has to be looked at. If a program wants to read what the user types,
    /// he can type a line for it meanwhile.
    fn wait(&mut self, things: &mut [Awaited], _waits: bool) -> Woken {
        for thing in things {
            thing.happened = true;
        }
        Woken::Up
    }

    /// The most memory the system lets this program have, in bytes.
    fn memory_limit(&mut self) -> usize {
        usize::MAX
    }

    /// The number the system knows this program by, the one with the shell
    /// in it. No other program that runs has it.
    fn program_number(&mut self) -> u32 {
        0
    }

    /// Lets the user type a line and returns it without its end. `None` if
    /// Ctrl+C was pressed instead, or nobody can type anything here. The
    /// programs that run meanwhile are among the `jobs`: what they write has
    /// to be taken from them ([`Jobs::go_on`]).
    fn read_line(&mut self, _jobs: &Jobs) -> Option<String> {
        None
    }

    /// The date and the time that the clock of the computer shows. `None` if
    /// it cannot be read.
    fn clock(&mut self) -> Option<Timestamp> {
        None
    }

    /// The seconds since the start of 1970, in universal time.
    fn utc(&mut self) -> Option<u64> {
        None
    }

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

    /// Has an administrator asked whether the commands may change what is not the user's alone:
    /// the folders of the system, the settings of the whole computer. A yes holds as long as this
    /// environment is there. The error is a sentence that says why not. An environment that says
    /// nothing about it has nobody to ask, and everything that can be done may be done.
    fn as_administrator(&mut self) -> Result<(), String> {
        Ok(())
    }

    // The programs that were installed. An environment that says nothing about them has
    // none.

    /// The programs that were installed from packages, in the order of their names.
    fn installed(&mut self) -> Vec<Installed> {
        Vec::new()
    }

    /// The folder with the files that one of them has kept for the user, if it has kept some.
    fn kept_by(&mut self, _program: &Installed) -> Option<String> {
        None
    }

    /// Takes one of them off the system. Those files stay, unless they are to be deleted as well. The error is a
    /// sentence that says what is still there, and why.
    fn uninstall(&mut self, program: &Installed, _deletes_files: bool) -> Result<(), String> {
        Err(format!("{}", shown(&UninstallError::NotInstalled(program.id.clone()))))
    }

    // The network. An environment that says nothing about it has none:
    // every command for the network then says that the computer has no
    // adapter.

    /// How the network stands.
    fn net_status(&mut self) -> Status {
        Status::default()
    }

    /// How it stands where addresses have sixteen bytes.
    fn net_status6(&mut self) -> Status6 {
        Status6::default()
    }

    /// Asks the DHCP server for the address anew and waits for the answer.
    fn net_renew(&mut self) -> Result<(), NetError> {
        Err(NetError::NoNetwork)
    }

    /// Gives the address back to the DHCP server.
    fn net_release(&mut self) -> Result<(), NetError> {
        Err(NetError::NoNetwork)
    }

    /// The addresses of a name, of both kinds and in the order in which they are to be tried, waiting `timeout_ms` at the
    /// longest.
    fn net_resolve(&mut self, _name: &str, _timeout_ms: u64) -> Result<Vec<IpAddress>, NetError> {
        Err(NetError::NoNetwork)
    }

    /// Sends one echo request and waits for its answer. `number` tells
    /// the requests of one series apart.
    fn net_ping(&mut self, _address: IpAddress, _number: u16, _timeout_ms: u64) -> Result<Pong, NetError> {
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

    // The firewall. An environment that says nothing about it has none.

    /// The programs that have used the network since the start, the last one first.
    fn firewall_programs(&mut self) -> Result<Vec<Traffic>, NetError> {
        Err(NetError::NoNetwork)
    }

    /// The connections there are.
    fn firewall_connections(&mut self) -> Result<Vec<Connection>, NetError> {
        Err(NetError::NoNetwork)
    }

    /// What was kept from the programs, the last of it first.
    fn firewall_kept_out(&mut self) -> Result<Vec<KeptOut>, NetError> {
        Err(NetError::NoNetwork)
    }

    /// Forgets that.
    fn firewall_forget(&mut self) -> Result<(), NetError> {
        Err(NetError::NoNetwork)
    }

    /// The networks the computer is in.
    fn firewall_networks(&mut self) -> Result<Vec<Here>, NetError> {
        Err(NetError::NoNetwork)
    }

    /// Ends the connection with this number. `Ok(false)`: there is none.
    fn firewall_end(&mut self, _connection: u64) -> Result<bool, NetError> {
        Err(NetError::NoNetwork)
    }

    // The power. An environment that says nothing about it knows nothing.

    /// How things stand with the power, read just now, and each battery that is
    /// in the computer.
    fn power(&mut self) -> (duffos_power::Status, Vec<duffos_power::Battery>) {
        Default::default()
    }

    /// Makes the screen so bright, in per cent of the brightest. The error is a
    /// sentence that says why it is not.
    fn set_brightness(&mut self, _percent: u8) -> Result<(), String> {
        Err(tr("this computer does not offer it").into())
    }

    /// Has the next start do this, and only that one: the shell is about to leave with
    /// [`Outcome::Reboot`]. The error is a sentence that says why it will not.
    fn ask_next_start(&mut self, _next: NextStart) -> Result<(), String> {
        Err(tr("this computer does not offer it").into())
    }

    /// Lets this much time pass.
    fn wait_ms(&mut self, _milliseconds: u64) {}

    /// Milliseconds since some moment in the past, for measuring how long
    /// something took.
    fn now_ms(&mut self) -> u64 {
        0
    }
}

/// The endings of the names of files that can be run: programs, and scripts.
const PROGRAM_ENDING: &str = ".app";
const SCRIPT_ENDING: &str = ".sh";
/// What the prompt shows while it waits for the rest of a command.
const PROMPT_FOR_MORE: &str = "> ";
/// The most that can be typed for one command, in bytes.
const MAX_TYPED: usize = 64 * 1024;
/// Commands that run when a prompt begins, if there is such a file. Only programs of the system
/// may write it (`duffos_guard::rules`).
pub const PROFILE: &str = "/Home/.profile";
/// The folder `~` stands for.
const HOME: &str = "/Home";

/// Whether a name ends like this, in capital or small letters.
fn has_ending(name: &str, wanted: &str) -> bool {
    let ending = name.len().checked_sub(wanted.len()).and_then(|cut| name.get(cut..));
    ending.is_some_and(|ending| ending.eq_ignore_ascii_case(wanted))
}

/// The file that the first word of a command line names to be run, where it is
/// neither a function nor a command: it is a path, or it has the ending of an
/// executable or of a script, or it is the id of a program that was installed. (None of
/// those has the id of a program of the system: the Installer refuses that.) `None` if it names
/// nothing that could be run.
fn file_to_run(shell: &Shell, word: &str, env: &mut dyn Env) -> Option<Result<String, FsError>> {
    if word.contains('/') || has_ending(word, PROGRAM_ENDING) || has_ending(word, SCRIPT_ENDING) {
        return Some(shell.resolve(word));
    }
    let installed = env.installed().into_iter().find(|program| program.id.eq_ignore_ascii_case(word))?;
    // The registry may not say any more where its file is.
    Some(installed.program).filter(|file| !file.is_empty()).map(Ok)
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
    /// `exit` was entered, or a script is over: the shell ends, with this
    /// code. Zero says that all went well.
    Exit(i32),
}

/// The state of a command prompt: its current folder, its variables and its
/// functions.
pub struct Shell {
    /// Normalized absolute path, spelled as the names are stored on the volume.
    cwd: String,
    variables: Rc<Variables>,
    functions: Rc<BTreeMap<String, Function>>,
    /// `$0`: the script that runs, as it was named.
    name: Rc<str>,
    /// `$1`, `$2`...
    arguments: Rc<Arguments>,
    switches: Switches,
    /// `$?`: how the last command ended. Zero says that all went well.
    status: i32,
    /// The commands that `trap` has asked for at the end of this shell.
    at_end: Option<(Rc<str>, Room)>,
    /// What the command that has just run asks for.
    request: Option<Request>,
    /// Lines that were typed and are the beginning of a command.
    typed: String,
    /// The programs that run, also those of the shells around this one.
    jobs: Jobs,
    /// The number of this shell among all that start jobs, behind those of the
    /// shells that it is a copy of.
    numbers: Vec<u32>,
    /// `$!`: the program that was started last in the background.
    last_started: Option<u32>,
    /// What this shell holds, and those that were made from it.
    memory: Memory,
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl Shell {
    /// A shell whose current folder is the root.
    pub fn new() -> Self {
        Self::in_folder(path::ROOT)
    }

    /// A shell in a folder, given as a normalized absolute path.
    pub fn in_folder(folder: &str) -> Self {
        Self::with(folder, Memory::new(), Jobs::default())
    }

    /// Takes the variables of the environment that this program was started
    /// with, and hands them on to those that are started here.
    pub fn take_variables<'a>(&mut self, variables: impl Iterator<Item = (&'a str, &'a str)>) {
        let own = Rc::make_mut(&mut self.variables);
        // A folder that somebody else was in says nothing about this one.
        for (name, value) in variables.filter(|(name, _)| lex::is_name(name) && *name != vars::FOLDER) {
            // What there is no room for is not there.
            let _ = own.set(name, value.into()).and_then(|()| own.export(name));
        }
    }

    fn with(folder: &str, memory: Memory, jobs: Jobs) -> Self {
        let mut variables = Variables::new(&memory);
        // There is room for one.
        let _ = variables.set("HOME", HOME.into());
        let _ = variables.export("HOME");
        Self {
            cwd: folder.into(),
            variables: Rc::new(variables),
            functions: Rc::default(),
            name: "prompt".into(),
            arguments: Rc::new(Arguments::new(Vec::new(), &memory)),
            switches: Switches::default(),
            status: 0,
            at_end: None,
            request: None,
            typed: String::new(),
            memory,
            numbers: alloc::vec![jobs.new_shell()],
            jobs,
            last_started: None,
        }
    }

    /// The number of this shell among all that start jobs.
    fn number(&self) -> u32 {
        // There is always one.
        self.numbers.last().copied().unwrap_or_default()
    }

    /// The programs that were started in the background, for whoever waits for
    /// the next line.
    pub fn jobs(&self) -> Jobs {
        self.jobs.clone()
    }

    /// The shell that runs what stands in `( )`: what it changes stays with
    /// it.
    fn copy(&self) -> Self {
        let mut numbers = self.numbers.clone();
        numbers.push(self.jobs.new_shell());
        Self {
            cwd: self.cwd.clone(),
            variables: self.variables.clone(),
            functions: self.functions.clone(),
            name: self.name.clone(),
            arguments: self.arguments.clone(),
            switches: self.switches,
            status: self.status,
            at_end: None,
            request: None,
            typed: String::new(),
            memory: self.memory.clone(),
            jobs: self.jobs.clone(),
            numbers,
            last_started: self.last_started,
        }
    }

    /// The shell that runs a script: `words` are its name and its arguments.
    fn for_a_script(&self, words: &[String]) -> Self {
        Self {
            variables: Rc::new(self.variables.exported()),
            name: words[0].as_str().into(),
            arguments: Rc::new(Arguments::new(words[1..].to_vec(), &self.memory)),
            ..Self::with(&self.cwd, self.memory.clone(), self.jobs.clone())
        }
    }

    /// The shell that runs a command with these variables and no others. Like
    /// a program it knows nothing of the functions here.
    fn with_variables(&self, variables: Variables) -> Self {
        Self {
            variables: Rc::new(variables),
            functions: Rc::default(),
            ..self.copy()
        }
    }

    /// The current folder.
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// The text shown in front of the command line. It is another one while
    /// what was typed so far is only the beginning of a command.
    pub fn prompt(&self) -> String {
        if self.typed.is_empty() { format!("{}> ", self.cwd) } else { PROMPT_FOR_MORE.into() }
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

    /// Runs one command line, or keeps it if it is the beginning of a
    /// command that goes on in the next line, like `if`. Everything the
    /// command has to say, error messages included, is shown through `env`;
    /// afterwards the terminal is at the start of a line.
    pub fn execute(&mut self, line: &str, env: &mut dyn Env) -> Outcome {
        let mut text = mem::take(&mut self.typed);
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(line);
        self.memory.set_program(env.memory_limit());
        let tree = match syntax::parse(&text, 1, Stack::new(), &self.memory) {
            Err(error) if error.is_unfinished() && text.len() < MAX_TYPED => {
                self.typed = text;
                return Outcome::Continue;
            }
            tree => tree,
        };
        let outcome = self.run(env, Io::new(), |run, io| {
            run.state.typed = true;
            match tree {
                Ok(Some(tree)) => run.node(&tree.node, io, false),
                Ok(None) => Ok(()),
                Err(error) => Err(run.syntax_error(&error, io)),
            }
        });
        if outcome == Outcome::Continue {
            self.tell_about_jobs(env);
        }
        outcome
    }

    /// Says which programs in the background are over.
    fn tell_about_jobs(&mut self, env: &mut dyn Env) {
        let mut state = State::new(self.jobs());
        jobs::carry_on(None, false, env, &mut state);
        if !state.at_line_start {
            env.print("\n");
        }
        let lines = self.jobs.told(self.number());
        if !lines.is_empty() {
            env.print(&lines);
        }
    }

    /// Forgets the beginning of a command that was typed.
    pub fn cancel(&mut self) {
        self.typed.clear();
    }

    /// Runs the commands that the user has written down for the beginning
    /// of every prompt. An `exit` in them ends only them: nobody is to
    /// close the prompt in front of himself for good.
    pub fn begin(&mut self, env: &mut dyn Env) -> Outcome {
        if !env.metadata(PROFILE).is_ok_and(|entry| !entry.is_dir) {
            return Outcome::Continue;
        }
        let outcome = self.run(env, Io::new(), |run, io| {
            let Some(text) = run.read_script(PROFILE, PROFILE, io) else {
                return Ok(());
            };
            run.state.file = Some(PROFILE.into());
            run.commands_in(&text, 1, io, false)
        });
        match outcome {
            Outcome::Exit(_) => Outcome::Continue,
            outcome => outcome,
        }
    }

    /// Runs the script in the file `name` with these arguments to its end.
    pub fn run_script(&mut self, name: &str, arguments: &[String], env: &mut dyn Env) -> Outcome {
        self.run_to_the_end(env, Io::new(), |run, io| {
            let mut words = alloc::vec![String::from(name)];
            words.extend_from_slice(arguments);
            match run.shell.resolve(name) {
                Ok(path) => run.script(&path, &words, io),
                Err(error) => Err(run.fail(io, &About(name, &error))),
            }
        })
    }

    /// Runs commands to their end. `arguments` are what `$1`, `$2`... stand
    /// for in them. `streams` are what they read, what they write, and where
    /// they say what went wrong; without them it is the terminal.
    pub fn run_commands(
        &mut self,
        commands: &str,
        arguments: &[String],
        streams: Option<[Rc<dyn Stream>; 3]>,
        env: &mut dyn Env,
    ) -> Outcome {
        self.arguments = Rc::new(Arguments::new(arguments.to_vec(), &self.memory));
        let io = match streams {
            None => Io::new(),
            Some([input, out, err]) => {
                // Two pipes can be the same one, in which errors stand where they came. The shell
                // cannot tell, so it leaves that alone.
                let is_apart = out.is_a_pipe() && !err.is_a_pipe();
                Io {
                    input: Some(Rc::new(RefCell::new(Source::given(input)))),
                    out: Target::stream(out, if is_apart { LooksAfter::InFront } else { LooksAfter::Nobody }),
                    err: Target::stream(err, LooksAfter::Nobody),
                }
            }
        };
        self.run_to_the_end(env, io, |run, io| run.commands_in(commands, 1, io, false))
    }

    fn run_to_the_end(
        &mut self,
        env: &mut dyn Env,
        io: Io,
        work: impl FnOnce(&mut Run<'_>, &Io) -> Result<(), Leave>,
    ) -> Outcome {
        let outcome = self.run(env, io, |run, io| {
            let result = work(run, io);
            run.end(result, io)
        });
        match outcome {
            Outcome::Continue => Outcome::Exit(self.status),
            outcome => outcome,
        }
    }

    /// Runs something for the prompt, and leaves the terminal at the start
    /// of a line.
    fn run(
        &mut self,
        env: &mut dyn Env,
        io: Io,
        work: impl FnOnce(&mut Run<'_>, &Io) -> Result<(), Leave>,
    ) -> Outcome {
        self.memory.set_program(env.memory_limit());
        let mut state = State::new(self.jobs());
        let mut run = Run {
            shell: &mut *self,
            env: &mut *env,
            state: &mut state,
        };
        let mut result = work(&mut run, &io);
        if result == Err(Leave::Exit) {
            result = run.end(result, &io).and(result);
        }
        if state.interrupted {
            env.print(if state.at_line_start { "^C\n" } else { "\n^C\n" });
        } else if !state.at_line_start {
            env.print("\n");
        }
        match result {
            Err(Leave::Power(outcome)) => outcome,
            Err(Leave::Exit) => Outcome::Exit(self.status),
            _ => Outcome::Continue,
        }
    }
}
