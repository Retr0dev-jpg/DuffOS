//! Where the output of a command goes, and where its input comes from.
//!
//! What stands between two commands of a pipeline is kept in memory: the
//! first one runs to its end before the second one begins. All that is kept
//! like that at one time has a limit ([`MAX_KEPT`]). Between a command and a
//! program is a pipe of the system ([`Stream`]). Nothing here waits for the
//! other end of it: that is for [`crate::output`], which carries on everything
//! else meanwhile.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::mem;
use core::ops::Range;

use duffos_fs::{FsError, WriteMode};

use crate::memory::{Memory, Room};
use crate::programs::{Passed, Stream};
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
    /// Somebody else, such as a program that reads it.
    Stream(Rc<StreamTarget>),
    /// [`NOWHERE`].
    Nowhere,
}

/// A stream that output goes to.
pub(crate) struct StreamTarget {
    pub stream: Rc<dyn Stream>,
    /// Nobody reads it any more; the rest of the output is thrown away.
    pub is_over: Cell<bool>,
    pub looks_after: LooksAfter,
}

/// Which programs that write to a stream the shell looks after: it hands on
/// itself what they write, and ends one that goes on when nobody reads any more.
/// The others get the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LooksAfter {
    /// None: the stream is for one program alone, and the shell has the other
    /// end of it ([`crate::jobs::Flow::Watch`]), or it is not known whether it
    /// can come to that.
    Nobody,
    /// The programs in front. Those in the background may still write there when
    /// the shell is over.
    InFront,
    All,
}

/// A file that output goes to. Several commands can write to one.
pub(crate) struct FileTarget {
    /// Normalized absolute path.
    pub path: String,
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
    pub failed: bool,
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

    pub fn stream(stream: Rc<dyn Stream>, looks_after: LooksAfter) -> Self {
        Target::Stream(Rc::new(StreamTarget { stream, is_over: Cell::new(false), looks_after }))
    }

    pub fn is_screen(&self) -> bool {
        matches!(self, Target::Screen)
    }

    /// Whether what is written to either of them comes to the same place.
    pub fn is_the_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Target::Screen, Target::Screen) | (Target::Nowhere, Target::Nowhere) => true,
            (Target::File(one), Target::File(other)) => Rc::ptr_eq(one, other),
            (Target::Kept(one), Target::Kept(other)) => Rc::ptr_eq(one, other),
            (Target::Stream(one), Target::Stream(other)) => Rc::ptr_eq(one, other),
            _ => false,
        }
    }

    /// Whether what is written goes nowhere, because an earlier part of it
    /// did not get where it was to go.
    pub fn failed(&self) -> bool {
        match self {
            Target::File(file) => file.borrow().failed,
            Target::Kept(kept) => kept.borrow().failed,
            Target::Stream(to) => to.is_over.get(),
            Target::Screen | Target::Nowhere => false,
        }
    }

    /// Writes bytes. The window is not for here: it takes text. Neither is a
    /// stream, which can have no room for them yet.
    pub fn write(&self, mut data: &[u8], env: &mut dyn Env) -> Result<(), Lost> {
        match self {
            Target::Screen | Target::Stream(_) | Target::Nowhere => Ok(()),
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
    /// What comes behind the buffer, as long as somebody may write to it.
    stream: Option<Rc<dyn Stream>>,
    /// The stream was there before this shell, and others go on reading where
    /// it ends: no more is taken from it than somebody has asked for.
    is_shared: bool,
    /// The room the buffer takes, if it is more than a piece of a file.
    _rooms: Vec<Room>,
}

/// What a source has at the moment.
pub(crate) enum Filled {
    /// Something that can be handed out.
    Something,
    /// Nothing, and nothing comes any more.
    End,
    /// Nothing yet. It comes from here.
    Later(Rc<dyn Stream>),
}

/// How a program is given what a source has.
pub(crate) enum Given {
    Nothing,
    Stream(Rc<dyn Stream>),
    /// A file, by its path and its name, from a place on.
    File { path: String, shown: String, place: u64 },
    /// It has to be handed over piece by piece.
    Pieces,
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
            stream: None,
            is_shared: false,
            _rooms: Vec::new(),
        }
    }

    /// What comes out of a stream.
    pub fn stream(stream: Rc<dyn Stream>) -> Self {
        Self {
            stream: Some(stream),
            ..Self::empty()
        }
    }

    /// What was given to the shell itself.
    pub fn given(stream: Rc<dyn Stream>) -> Self {
        Self {
            is_shared: true,
            ..Self::stream(stream)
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

    /// What another command has left in memory, or a program so far. What still
    /// comes of that is in the stream.
    pub fn kept(kept: &RefCell<Kept>, stream: Option<Rc<dyn Stream>>) -> Self {
        let kept = &mut *kept.borrow_mut();
        Self {
            buffer: mem::take(&mut kept.bytes),
            _rooms: kept.rooms.iter_mut().map(|room| room.split(room.taken())).collect(),
            stream,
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

    /// How a program that reads next is given this.
    pub fn for_a_program(&self) -> Given {
        let is_empty = self.at == self.buffer.len();
        match (&self.stream, &self.file) {
            (Some(stream), _) if is_empty => Given::Stream(stream.clone()),
            (None, None) if is_empty => Given::Nothing,
            (None, Some(file)) => {
                let place = file.offset - (self.buffer.len() - self.at) as u64;
                if place == file.size {
                    return Given::Nothing;
                }
                Given::File { path: file.path.clone(), shown: file.shown.clone(), place }
            }
            _ => Given::Pieces,
        }
    }

    /// Goes on at this place of the file: somebody else has read up to there.
    pub fn go_to(&mut self, place: u64) {
        if let Some(file) = &mut self.file {
            file.offset = place.min(file.size);
            self.at = self.buffer.len();
        }
    }

    /// Puts something in front of what there is.
    pub fn give_back(&mut self, mut bytes: Vec<u8>) {
        if !bytes.is_empty() {
            bytes.extend_from_slice(&self.buffer[self.at..]);
            (self.buffer, self.at) = (bytes, 0);
        }
    }

    /// Offers what there is, and takes out as many bytes as `takes` says.
    pub fn offer(&mut self, takes: impl FnOnce(&[u8]) -> usize) {
        let there = &self.buffer[self.at..];
        self.at += takes(&there[..there.len().min(READ_BYTES)]).min(there.len());
    }

    /// Hands out bytes of what there is.
    pub fn take(&mut self, target: &mut [u8]) -> usize {
        let mut count = 0;
        self.offer(|there| {
            count = there.len().min(target.len());
            target[..count].copy_from_slice(&there[..count]);
            count
        });
        count
    }

    /// Adds what there is to `line`, up to the end of the line and with it, at
    /// most `most` bytes.
    pub fn take_line(&mut self, most: usize, line: &mut Vec<u8>) {
        let there = &self.buffer[self.at..];
        let end = there.iter().position(|&byte| byte == b'\n').map_or(there.len(), |end| end + 1);
        let count = end.min(most);
        line.extend_from_slice(&there[..count]);
        self.at += count;
    }

    /// Gets the next piece if the last one was handed out. The error comes with
    /// the name of the file.
    pub fn fill(&mut self, for_a_line: bool, env: &mut dyn Env) -> Result<Filled, (String, FsError)> {
        if self.at < self.buffer.len() {
            return Ok(Filled::Something);
        }
        self.at = 0;
        if let Some(stream) = self.stream.take() {
            // Where a line ends is known when its end was read.
            self.buffer.resize(if for_a_line && self.is_shared { 1 } else { READ_BYTES }, 0);
            let read = stream.read(&mut self.buffer);
            self.buffer.truncate(if let Passed::Bytes(count) = read { count } else { 0 });
            if read == Passed::Over {
                return Ok(Filled::End);
            }
            self.stream = Some(stream.clone());
            return Ok(if read == Passed::Nothing { Filled::Later(stream) } else { Filled::Something });
        }
        self.buffer.clear();
        let Some(file) = &mut self.file else {
            return Ok(Filled::End);
        };
        let wanted = (file.size - file.offset).min(READ_BYTES as u64) as usize;
        if wanted == 0 {
            return Ok(Filled::End);
        }
        self.buffer.resize(wanted, 0);
        let result = env.read_at(&file.path, file.offset, &mut self.buffer);
        let count = *result.as_ref().unwrap_or(&0);
        self.buffer.truncate(count);
        // Nothing comes when the file has become shorter in the meantime.
        // After an error, whoever goes on reading would get it again.
        file.offset = if count == 0 { file.size } else { file.offset + count as u64 };
        match result {
            Ok(0) => Ok(Filled::End),
            Ok(_) => Ok(Filled::Something),
            Err(error) => Err((file.shown.clone(), error)),
        }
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
}

impl Io {
    /// The streams of a line that is typed at the prompt.
    pub fn new() -> Self {
        Self {
            input: None,
            out: Target::Screen,
            err: Target::Screen,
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
