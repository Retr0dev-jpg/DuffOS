//! Ending this program, and starting others.

use alloc::string::String;
use alloc::vec::Vec;
use core::marker::PhantomData;

use duffos_abi::{
    Error, ExitInfo, FOREVER, SPAWN_CAPTURE, SPAWN_DETACHED, StartRecord, Text, call, ended, handle, poll, start,
};
pub use duffos_kcore::sched::Level;
use duffos_lang::{tr, tr_name};

use crate::poll::Awaited;
use crate::stream::Stream;
use crate::{env, sys, thread};

/// Ends the program with a code: zero says that all went well.
pub fn exit(code: i32) -> ! {
    loop {
        let _ = sys::ask_plain(call::EXIT, [code as u32 as u64, 0, 0, 0, 0, 0]);
    }
}

/// How a program came to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit {
    /// It ended by itself, with this code.
    Exited(i32),
    /// The system ended it because it did something it may not do; the
    /// text says what.
    Faulted(String),
    /// It was ended from outside.
    Killed,
}

/// A program that this one started.
#[derive(Debug)]
pub struct Child {
    id: u32,
}

/// Starts the program in the file `path` with these arguments. With
/// `capture`, what it writes is kept for this program to read
/// ([`Child::read_output`]); without, it goes nowhere.
pub fn spawn(path: &str, arguments: &[&str], capture: bool) -> Result<Child, Error> {
    let arguments = env::join_arguments(arguments);
    let (path_at, path_len) = sys::span(path.as_bytes());
    let (arguments_at, arguments_len) = sys::span(&arguments);
    let flags = if capture { SPAWN_CAPTURE } else { 0 };
    // SAFETY: the kernel only reads the path and the arguments.
    let id = unsafe { sys::ask(call::SPAWN, [path_at, path_len, arguments_at, arguments_len, flags, 0]) }?;
    Ok(Child { id: id as u32 })
}

/// Starts the program in the file `path` with these arguments and lets go
/// of it at once: it runs on its own, nobody waits for it, and it does not
/// end with this program. That is how one program opens another, such as
/// Notepad with a file. Returns the number of the program, or `None` if it
/// is a program with one window at most that runs already: its window was
/// brought to the front.
pub fn spawn_detached(path: &str, arguments: &[&str]) -> Result<Option<u32>, Error> {
    let arguments = env::join_arguments(arguments);
    let (path_at, path_len) = sys::span(path.as_bytes());
    let (arguments_at, arguments_len) = sys::span(&arguments);
    // SAFETY: the kernel only reads the path and the arguments.
    let id = unsafe { sys::ask(call::SPAWN, [path_at, path_len, arguments_at, arguments_len, SPAWN_DETACHED, 0]) }?;
    Ok((id != 0).then_some(id as u32))
}

/// A program that is to be started, with everything it gets: its arguments, its folder, its
/// environment, and what it reads and writes. What is not said here is as with [`spawn`]: the
/// folder and the environment of this program, no input, and what it writes goes nowhere.
///
/// ```ignore
/// let child = Command::new("/System/Apps/lua.exe").args(&["sums.lua"]).stdin(&reader).capture().start()?;
/// ```
///
/// What it gets to read and write stays open here as well. Whoever wants the other program to come
/// to the end of a pipe lets go of the end that is written to; see [`crate::stream`].
#[derive(Clone, Debug)]
pub struct Command<'a> {
    path: &'a str,
    arguments: Vec<u8>,
    folder: &'a str,
    environment: Option<Vec<u8>>,
    handles: [u32; 3],
    flags: u32,
    given: PhantomData<&'a ()>,
}

impl<'a> Command<'a> {
    /// The program in the file `path`.
    pub fn new(path: &'a str) -> Self {
        Self {
            path,
            arguments: Vec::new(),
            folder: "",
            environment: None,
            handles: [start::NOTHING; 3],
            flags: 0,
            given: PhantomData,
        }
    }

    /// One more argument.
    pub fn arg(self, argument: &str) -> Self {
        self.args(&[argument])
    }

    /// More arguments.
    pub fn args(mut self, arguments: &[&str]) -> Self {
        self.arguments.extend_from_slice(&env::join_arguments(arguments));
        self
    }

    /// The folder it starts in.
    pub fn folder(self, folder: &'a str) -> Self {
        Self { folder, ..self }
    }

    /// Gives a variable of its environment this value. The others are those of this program, unless
    /// [`Self::env_clear`] came before.
    pub fn env(self, name: &str, value: &str) -> Self {
        let before = self.environment.unwrap_or_else(env::environment);
        Self { environment: Some(env::with_variable(&before, name, value)), ..self }
    }

    /// It gets no environment but what is added after this.
    pub fn env_clear(self) -> Self {
        Self { environment: Some(Vec::new()), ..self }
    }

    fn with_handle(mut self, place: u32, stream: &impl Stream) -> Self {
        self.handles[place as usize] = stream.handle();
        self
    }

    /// What it reads: a file, the end of a pipe, or the input of this program.
    pub fn stdin(self, from: &'a impl Stream) -> Self {
        self.with_handle(handle::INPUT, from)
    }

    /// Where it writes.
    pub fn stdout(self, to: &'a impl Stream) -> Self {
        self.with_handle(handle::OUTPUT, to)
    }

    /// Where it says what went wrong.
    pub fn stderr(self, to: &'a impl Stream) -> Self {
        self.with_handle(handle::ERRORS, to)
    }

    /// What it writes, and not somewhere else, is kept for this program to read
    /// ([`Child::read_output`]).
    pub fn capture(self) -> Self {
        Self { flags: self.flags | start::CAPTURE, ..self }
    }

    fn begin(&self, flags: u32) -> Result<u32, Error> {
        let text = |bytes: &[u8]| {
            let (address, length) = sys::span(bytes);
            Text { address, length }
        };
        let own_environment = if self.environment.is_some() { start::OWN_ENVIRONMENT } else { 0 };
        let record = StartRecord {
            path: text(self.path.as_bytes()),
            arguments: text(&self.arguments),
            folder: text(self.folder.as_bytes()),
            environment: self.environment.as_deref().map_or(Text::default(), text),
            handles: self.handles,
            flags: self.flags | flags | own_environment,
        };
        let length = size_of::<StartRecord>() as u64;
        // SAFETY: the kernel only reads the record and what it leads to.
        unsafe { sys::ask(call::PROGRAM_START, [(&raw const record) as u64, length, 0, 0, 0, 0]) }.map(|id| id as u32)
    }

    /// Starts it. [`describe`] says why, if it does not.
    pub fn start(&self) -> Result<Child, Error> {
        self.begin(0).map(|id| Child { id })
    }

    /// Starts it and lets go of it at once, as [`spawn_detached`] does. It cannot be captured then.
    pub fn start_detached(&self) -> Result<Option<u32>, Error> {
        self.begin(start::DETACHED).map(|id| (id != 0).then_some(id))
    }
}

/// Why a program was not started, in the words of the system and in the
/// language in use: "it is not a DuffOS program: the file is empty". To be
/// asked right after [`spawn`] or [`spawn_detached`] has failed with `error`.
pub fn describe(error: Error) -> String {
    let words = crate::fs::error_detail();
    // Why a program may not be started the system says in English, like why it may not have a file.
    String::from(if words.is_empty() { tr(error.message()) } else { tr_name(&words) })
}

impl Child {
    /// The program with this number, which the system has started for this one.
    pub(crate) fn numbered(id: u32) -> Self {
        Self { id }
    }

    /// The number of the program.
    pub fn id(&self) -> u32 {
        self.id
    }

    fn wait_for(&self, milliseconds: u64) -> Result<Exit, Error> {
        let mut info = ExitInfo {
            kind: ended::EXITED,
            code: 0,
            reason_len: 0,
            reserved: 0,
            reason: [0; 160],
        };
        // SAFETY: the kernel writes one `ExitInfo` to the address, which
        // is that of an `ExitInfo` of this function.
        unsafe { sys::ask(call::WAIT, [self.id as u64, milliseconds, (&raw mut info) as u64, 0, 0, 0]) }?;
        Ok(match info.kind {
            ended::EXITED => Exit::Exited(info.code),
            ended::FAULTED => Exit::Faulted(String::from(info.reason())),
            _ => Exit::Killed,
        })
    }

    /// Waits until the program has ended and says how it did. The answer
    /// comes when the memory of the program has been given back.
    pub fn wait(self) -> Result<Exit, Error> {
        self.wait_for(FOREVER)
    }

    /// Waits until the program has ended, at most this long. `Ok(None)`
    /// says that it still runs. Once it answered with an end, the system
    /// has let go of the program and no call knows its number any more.
    pub fn wait_timeout(&self, milliseconds: u64) -> Result<Option<Exit>, Error> {
        match self.wait_for(milliseconds) {
            Ok(exit) => Ok(Some(exit)),
            Err(Error::TimedOut) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Reads what the program has written, waiting at most this long for
    /// something to come. `Ok(Some(0))` says that nothing came in time,
    /// `Ok(None)` that the program is over and all it wrote has been read.
    pub fn read_output(&self, buffer: &mut [u8], milliseconds: u64) -> Result<Option<usize>, Error> {
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which the caller lent for it.
        match unsafe { sys::ask(call::OUTPUT_READ, [self.id as u64, buffer_at, buffer_len, milliseconds, 0, 0]) } {
            Ok(count) => Ok(Some(count as usize)),
            Err(Error::Ended) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Ends the program. It is over when [`Child::wait`] says so.
    pub fn kill(&self) -> Result<(), Error> {
        kill(self.id)
    }
}

/// It can be read from if it is captured.
impl Awaited for Child {
    fn place(&self) -> (u32, u32) {
        (poll::PROGRAM, self.id)
    }
}

/// Ends the program with this number. A program may end those it started;
/// a program of the system may end any.
pub fn kill(program: u32) -> Result<(), Error> {
    sys::ask_plain(call::KILL, [program as u64, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Says how urgent this program is, beside the others. Returns what it was. One that
/// computes for long while nobody waits for the result does well to choose
/// [`Level::Background`]: it has all the time that the others leave, and is in nobody's
/// way. More than [`Level::Normal`] is for programs of the system;
/// [`Error::NotAllowed`] for any other.
///
/// In a program with several threads this is about the one that makes the call, and about
/// those that it starts from then on.
pub fn set_level(level: Level) -> Result<Level, Error> {
    /// The thread that makes the call.
    const THIS_ONE: u32 = 0;
    thread::level_of(THIS_ONE, level)
}
