//! Where the output of a command goes, and where its input comes from.
//!
//! What stands between two commands of a pipeline is kept in memory: the
//! first one runs to its end before the second one begins. All that is kept
//! like that at one time has a limit ([`MAX_KEPT`]).

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::mem;
use core::ops::Range;

use duffos_fs::{FsError, WriteMode};

use crate::memory::{Memory, Room};
use crate::{Env, Shell};

/// The most that stands in memory between commands, in bytes.
pub(crate) const MAX_KEPT: usize = 16 * 1024 * 1024;
/// Output for a file is collected up to this size before it is written, so
/// that a command never keeps a whole file in memory.
const FLUSH_BYTES: usize = 16 * 1024;
/// Input from a file is read in pieces of this size.
const READ_BYTES: usize = 32 * 1024;
/// Where output goes that is to go nowhere, and where nothing comes from.
/// People know the name from other systems. There is no such file here.
pub(crate) const NOWHERE: &str = "/dev/null";

/// Where one of the two outputs of a command goes.
#[derive(Clone)]
pub(crate) enum Target {
    /// The window.
    Screen,
    File(Rc<RefCell<FileTarget>>),
    Kept(Rc<RefCell<Kept>>),
    /// [`NOWHERE`].
    Nowhere,
}

/// A file that output goes to. Several commands can write to one.
pub(crate) struct FileTarget {
    /// Normalized absolute path.
    path: String,
    /// The path as it was typed, for error messages.
    pub shown: String,
    buffer: Vec<u8>,
    /// Writing has failed; the rest of the output is thrown away.
    failed: bool,
}

/// Output that is kept in memory.
pub(crate) struct Kept {
    bytes: Vec<u8>,
    /// Among all that is kept like this, and among all the shell holds.
    rooms: [Room; 2],
    /// There was no room for all of it; what came later is not there.
    failed: bool,
}

impl Kept {
    /// Takes out what is there.
    pub fn take(&mut self) -> Vec<u8> {
        mem::take(&mut self.bytes)
    }
}

/// Why output did not get where it was to go. It is told once.
pub(crate) enum Lost {
    /// The file with this name could not be written.
    File(String, FsError),
    /// There is no room in memory.
    TooLong,
}

impl Target {
    /// A file, which has to be there already: the output is added to it.
    pub fn file(path: String, shown: String) -> Self {
        Target::File(Rc::new(RefCell::new(FileTarget {
            path,
            shown,
            buffer: Vec::new(),
            failed: false,
        })))
    }

    /// A place in memory. `all` counts what is in all of them, with
    /// [`MAX_KEPT`] as the most, and `memory` all that the shell holds.
    pub fn kept(all: &Memory, memory: &Memory) -> (Self, Rc<RefCell<Kept>>) {
        let kept = Rc::new(RefCell::new(Kept {
            bytes: Vec::new(),
            rooms: [all.hold(0), memory.hold(0)],
            failed: false,
        }));
        (Target::Kept(kept.clone()), kept)
    }

    pub fn is_screen(&self) -> bool {
        matches!(self, Target::Screen)
    }

    /// Whether what is written goes nowhere, because an earlier part of it
    /// did not get where it was to go.
    pub fn failed(&self) -> bool {
        match self {
            Target::File(file) => file.borrow().failed,
            Target::Kept(kept) => kept.borrow().failed,
            Target::Screen | Target::Nowhere => false,
        }
    }

    /// Writes bytes. The window is not for here: it takes text.
    pub fn write(&self, mut data: &[u8], env: &mut dyn Env) -> Result<(), Lost> {
        match self {
            Target::Screen | Target::Nowhere => Ok(()),
            Target::Kept(kept) => {
                let kept = &mut *kept.borrow_mut();
                if kept.failed {
                    return Ok(());
                }
                let there_is_room = kept.rooms.iter_mut().all(|room| room.take(data.len()));
                if !there_is_room || kept.bytes.try_reserve(data.len()).is_err() {
                    kept.failed = true;
                    return Err(Lost::TooLong);
                }
                kept.bytes.extend_from_slice(data);
                Ok(())
            }
            Target::File(file) => {
                while !data.is_empty() && !self.failed() {
                    let full = {
                        let mut file = file.borrow_mut();
                        let room = FLUSH_BYTES - file.buffer.len();
                        let (now, later) = data.split_at(room.min(data.len()));
                        file.buffer.extend_from_slice(now);
                        data = later;
                        file.buffer.len() == FLUSH_BYTES
                    };
                    if full {
                        self.flush(env)?;
                    }
                }
                Ok(())
            }
        }
    }

    /// Writes what was collected for a file.
    pub fn flush(&self, env: &mut dyn Env) -> Result<(), Lost> {
        let Target::File(file) = self else {
            return Ok(());
        };
        let mut file = file.borrow_mut();
        let collected = mem::take(&mut file.buffer);
        if collected.is_empty() || file.failed {
            return Ok(());
        }
        env.write(&file.path, &collected, WriteMode::Append).map_err(|error| {
            file.failed = true;
            Lost::File(file.shown.clone(), error)
        })
    }
}

/// Input that is read piece by piece. Commands that read one after the
/// other, such as those in a loop, each go on where the last one stopped.
pub(crate) struct Source {
    /// What was read from the file and not handed out yet, or everything
    /// there is.
    buffer: Vec<u8>,
    at: usize,
    file: Option<FileSource>,
    /// The room the buffer takes, if it is more than a piece of a file.
    _rooms: Vec<Room>,
}

/// A file that input comes from.
struct FileSource {
    /// Normalized absolute path.
    path: String,
    /// The path as it was typed, for error messages.
    shown: String,
    offset: u64,
    /// Only what the file holds in the beginning is read. That keeps a loop
    /// that writes to its own input from going on forever.
    size: u64,
}

impl Source {
    /// Input with nothing in it.
    pub fn empty() -> Self {
        Self {
            buffer: Vec::new(),
            at: 0,
            file: None,
            _rooms: Vec::new(),
        }
    }

    /// A text.
    pub fn text(text: String, memory: &Memory) -> Self {
        Self {
            _rooms: alloc::vec![memory.hold(text.len())],
            buffer: text.into_bytes(),
            ..Self::empty()
        }
    }

    /// What another command has left in memory.
    pub fn kept(kept: &RefCell<Kept>) -> Self {
        let kept = &mut *kept.borrow_mut();
        Self {
            buffer: mem::take(&mut kept.bytes),
            _rooms: kept.rooms.iter_mut().map(|room| room.split(room.taken())).collect(),
            ..Self::empty()
        }
    }

    /// The file at a normalized absolute path, up to the size it has now.
    pub fn file(path: String, shown: String, size: u64) -> Self {
        Self::part_of_a_file(path, shown, 0..size)
    }

    /// The bytes in this range of a file.
    pub fn part_of_a_file(path: String, shown: String, bytes: Range<u64>) -> Self {
        Self {
            file: Some(FileSource {
                path,
                shown,
                offset: bytes.start,
                size: bytes.end,
            }),
            ..Self::empty()
        }
    }

    /// How many bytes there are still to come, if the input is a file.
    pub fn left_in_the_file(&self) -> Option<u64> {
        let file = self.file.as_ref()?;
        Some(file.size - file.offset + (self.buffer.len() - self.at) as u64)
    }

    /// Goes to the end without reading.
    pub fn skip(&mut self) {
        self.at = self.buffer.len();
        if let Some(file) = &mut self.file {
            file.offset = file.size;
        }
    }

    /// Hands out bytes. Zero says that there are no more. The error comes
    /// with the name of the file.
    pub fn read(&mut self, target: &mut [u8], env: &mut dyn Env) -> Result<usize, (String, FsError)> {
        self.fill(env)?;
        let there = &self.buffer[self.at..];
        let count = there.len().min(target.len());
        target[..count].copy_from_slice(&there[..count]);
        self.at += count;
        Ok(count)
    }

    /// Hands out bytes up to the end of the line and with it, at most
    /// `most` of them. Nothing says that there are no more.
    pub fn read_line(&mut self, most: usize, env: &mut dyn Env) -> Result<Vec<u8>, (String, FsError)> {
        let mut line = Vec::new();
        while line.len() < most && line.last() != Some(&b'\n') {
            self.fill(env)?;
            let there = &self.buffer[self.at..];
            let end = there.iter().position(|&byte| byte == b'\n').map_or(there.len(), |end| end + 1);
            let count = end.min(most - line.len());
            if count == 0 {
                break;
            }
            line.extend_from_slice(&there[..count]);
            self.at += count;
        }
        Ok(line)
    }

    /// Reads the next piece of the file if the last one was handed out.
    fn fill(&mut self, env: &mut dyn Env) -> Result<(), (String, FsError)> {
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        let wanted = (file.size - file.offset).min(READ_BYTES as u64) as usize;
        if self.at < self.buffer.len() || wanted == 0 {
            return Ok(());
        }
        self.at = 0;
        self.buffer.resize(wanted, 0);
        let result = env.read_at(&file.path, file.offset, &mut self.buffer);
        let count = *result.as_ref().unwrap_or(&0);
        self.buffer.truncate(count);
        // Nothing comes when the file has become shorter in the meantime.
        // After an error, whoever goes on reading would get it again.
        file.offset = if count == 0 { file.size } else { file.offset + count as u64 };
        result.map(|_| ()).map_err(|error| (file.shown.clone(), error))
    }
}

/// The three streams of a command.
#[derive(Clone)]
pub(crate) struct Io {
    /// `None`: nothing was given to it. A command that can do with that
    /// reads what is typed.
    pub input: Option<Rc<RefCell<Source>>>,
    pub out: Target,
    pub err: Target,
    /// Whether the input was meant for this very command, by a `|` in front
    /// of it or a `<` behind it, and not for a loop or a script it is in.
    pub fed: bool,
}

impl Io {
    /// The streams of a line that is typed at the prompt.
    pub fn new() -> Self {
        Self {
            input: None,
            out: Target::Screen,
            err: Target::Screen,
            fed: false,
        }
    }
}

/// Opens the file that somebody has named, to be read.
pub(crate) fn open_input(shell: &Shell, shown: &str, env: &mut dyn Env) -> Result<Source, FsError> {
    if shown == NOWHERE {
        return Ok(Source::empty());
    }
    let path = shell.resolve(shown)?;
    let entry = env.metadata(&path)?;
    if entry.is_dir {
        return Err(FsError::IsAFolder);
    }
    Ok(Source::file(path, shown.into(), entry.size))
}

/// Opens the file that somebody has named, to be written. It is created or
/// emptied first; the output is then added to it piece by piece.
pub(crate) fn open_output(shell: &Shell, shown: &str, append: bool, env: &mut dyn Env) -> Result<Target, FsError> {
    if shown == NOWHERE {
        return Ok(Target::Nowhere);
    }
    let path = shell.resolve(shown)?;
    let mode = if append { WriteMode::Append } else { WriteMode::Replace };
    env.write(&path, &[], mode)?;
    Ok(Target::file(path, shown.into()))
}
