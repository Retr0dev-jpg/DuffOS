//! What the shell asks the system for to have programs run: several at the
//! same time, joined with each other, and in the background.
//!
//! The shell waits in one place for all of them ([`crate::Env::wait`]), and
//! everything else here is over at once. So it can hand something to one
//! program, take something from another one and let the user type for a third
//! one, whichever of these can be done first.

use alloc::rc::Rc;
use alloc::string::String;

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

/// Something that is open: one end of a pipe, a file, or what a program
/// shows. It is closed when nobody has it any more.
pub trait Stream {
    /// What the system knows it by. Of all that is open no two have the same.
    fn id(&self) -> (u32, u32);

    /// Takes what is there. Nobody waits for it.
    fn read(&self, buffer: &mut [u8]) -> Passed;

    /// Hands over as much as there is room for. Nobody waits for it.
    fn write(&self, data: &[u8]) -> Passed;

    /// Where in the file whoever reads next begins, if it is a file.
    fn place(&self) -> Option<u64> {
        None
    }

    /// Whether it is one end of a pipe, whose other end can be closed.
    fn is_a_pipe(&self) -> bool {
        false
    }
}

/// The two ends of a pipe: the one that is read from, and the one that is
/// written to.
pub type Ends = (Rc<dyn Stream>, Rc<dyn Stream>);

/// What came of reading or writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passed {
    /// So many bytes went through.
    Bytes(usize),
    /// None yet: nothing is there, or there is no room.
    Nothing,
    /// None any more: the end was reached, or nobody reads it.
    Over,
}

/// What a program is given to read.
#[derive(Clone)]
pub enum Reads {
    /// It is at the end from the start.
    Nothing,
    /// What the user types for it.
    Typed,
    From(Rc<dyn Stream>),
}

/// Where a program writes.
#[derive(Clone)]
pub enum Writes {
    Nowhere,
    /// What it writes is shown to the user. The shell reads it, and shows it
    /// ([`Started::shown`]).
    Shown,
    To(Rc<dyn Stream>),
}

/// A program that is to be started.
pub struct Start<'a> {
    /// The normalized absolute path of its executable.
    pub path: &'a str,
    pub arguments: &'a [String],
    /// The folder it starts in: paths that do not begin at the root are read
    /// from there.
    pub folder: &'a str,
    /// Its environment, all of it: names and values.
    pub variables: &'a [(&'a str, &'a str)],
    pub input: Reads,
    pub output: Writes,
    /// Where it says what went wrong.
    pub errors: Writes,
}

/// A program that was started.
pub struct Started {
    /// The number the system knows it by.
    pub program: u32,
    /// Where that is read which is to be shown, if anything is.
    pub shown: Option<Rc<dyn Stream>>,
}

/// Something that can be waited for.
#[derive(Clone)]
pub enum Await {
    /// There is something to read, or there never will be any more.
    Read(Rc<dyn Stream>),
    /// There is room to write, or nobody reads any more.
    Write(Rc<dyn Stream>),
    /// Somebody wants to read what is written here, and nothing is there.
    Question(Rc<dyn Stream>),
    /// The program with this number is over.
    End(u32),
}

impl PartialEq for Await {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Await::Read(one), Await::Read(other))
            | (Await::Write(one), Await::Write(other))
            | (Await::Question(one), Await::Question(other)) => one.id() == other.id(),
            (Await::End(one), Await::End(other)) => one == other,
            _ => false,
        }
    }
}

/// One of the things that are waited for together.
pub struct Awaited {
    pub what: Await,
    /// Whether it is so.
    pub happened: bool,
}

impl Awaited {
    pub(crate) fn new(what: Await) -> Self {
        Self { what, happened: false }
    }
}

/// What ended a wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Woken {
    /// Something of what was waited for has happened, or somebody has to look
    /// whether Ctrl+C was pressed, or a moment has gone by.
    Up,
    /// The user has typed a line for a program, or has ended what it reads.
    /// What comes next begins a line of its own in the terminal.
    Typed,
}
