//! Where the output of a command goes, and where its input comes from.
//!
//! What stands between two commands of a pipeline is kept in memory: the
//! first one runs to its end before the second one begins. All that is kept
//! like that at one time has a limit ([`MAX_KEPT`]).

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::mem;

use duffos_fs::{FsError, WriteMode};

use crate::Env;

/// The most that stands in memory between commands, in bytes.
pub(crate) const MAX_KEPT: usize = 16 * 1024 * 1024;
/// Output for a file is collected up to this size before it is written, so
/// that a command never keeps a whole file in memory.
const FLUSH_BYTES: usize = 16 * 1024;
/// Input from a file is read in pieces of this size.
const READ_BYTES: usize = 4096;

/// Where one of the two outputs of a command goes.
#[derive(Clone)]
pub(crate) enum Target {
    /// The window.
    Screen,
    File(Rc<RefCell<FileTarget>>),
    Kept(Rc<RefCell<Kept>>),
    /// `/dev/null`, the name that people know from other systems for
    /// throwing output away. There is no such file here.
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
    room: Room,
    /// There was no room for all of it; what came later is not there.
    failed: bool,
}

impl Kept {
    /// Takes out what is there.
    pub fn take(&mut self) -> Vec<u8> {
        mem::take(&mut self.bytes)
    }
}

/// How much of what can be kept in memory somebody has taken. It is free
/// again when this is gone.
struct Room {
    taken: usize,
    /// What all together have taken.
    all: Rc<Cell<usize>>,
}

impl Room {
    fn new(all: &Rc<Cell<usize>>) -> Self {
        Self {
            taken: 0,
            all: all.clone(),
        }
    }

    /// Takes more of it. `false` if there is not that much.
    fn take(&mut self, bytes: usize) -> bool {
        let all = self.all.get().saturating_add(bytes);
        if all > MAX_KEPT {
            return false;
        }
        self.all.set(all);
        self.taken += bytes;
        true
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.all.set(self.all.get() - self.taken);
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

    /// A place in memory. `all` counts what is in all of them.
    pub fn kept(all: &Rc<Cell<usize>>) -> (Self, Rc<RefCell<Kept>>) {
        let kept = Rc::new(RefCell::new(Kept {
            bytes: Vec::new(),
            room: Room::new(all),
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
                if !kept.room.take(data.len()) || kept.bytes.try_reserve(data.len()).is_err() {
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
    /// The room the buffer takes among what is kept in memory.
    _room: Option<Room>,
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
            _room: None,
        }
    }

    /// A text.
    pub fn text(text: String) -> Self {
        Self {
            buffer: text.into_bytes(),
            ..Self::empty()
        }
    }

    /// What another command has left in memory.
    pub fn kept(kept: &RefCell<Kept>) -> Self {
        let kept = &mut *kept.borrow_mut();
        let room = Room::new(&kept.room.all);
        Self {
            buffer: mem::take(&mut kept.bytes),
            at: 0,
            file: None,
            _room: Some(mem::replace(&mut kept.room, room)),
        }
    }

    /// The file at a normalized absolute path, up to the size it has now.
    pub fn file(path: String, shown: String, size: u64) -> Self {
        Self {
            file: Some(FileSource {
                path,
                shown,
                offset: 0,
                size,
            }),
            ..Self::empty()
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
