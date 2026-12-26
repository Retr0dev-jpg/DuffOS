//! Files that stay open.

use core::ops::Range;

use duffos_abi::handle::{self, ANY, CURRENT};
use duffos_abi::{DateTime, Error, FOREVER, HandleState, call};

use crate::sys;

/// How a file is opened: for what, and what becomes of one that is there or is not.
///
/// ```ignore
/// let log = Options::new().append().create().open("/Home/log.txt")?;
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    flags: u32,
}

impl Options {
    /// For nothing, which cannot be opened yet.
    pub const fn new() -> Self {
        Self { flags: 0 }
    }

    const fn with(self, flags: u32) -> Self {
        Self { flags: self.flags | flags }
    }

    /// It can be read.
    pub const fn read(self) -> Self {
        self.with(handle::READ)
    }

    /// It can be written.
    pub const fn write(self) -> Self {
        self.with(handle::WRITE)
    }

    /// It can be written, and everything goes to its end, whoever else has made it longer by
    /// then and wherever the handle is.
    pub const fn append(self) -> Self {
        self.with(handle::WRITE | handle::APPEND)
    }

    /// If it is not there it is made. That takes [`Self::write`].
    pub const fn create(self) -> Self {
        self.with(handle::CREATE)
    }

    /// It is made, and if it is there that is [`Error::AlreadyExists`]: of all who want to
    /// make it at the same time one succeeds. That takes [`Self::write`].
    pub const fn create_new(self) -> Self {
        self.with(handle::NEW)
    }

    /// What is in it is thrown away. That takes [`Self::write`].
    pub const fn empty(self) -> Self {
        self.with(handle::EMPTY)
    }

    /// It is removed when nobody has it open any more, also if the program is ended. After
    /// a power cut it is still there.
    pub const fn remove_when_closed(self) -> Self {
        self.with(handle::REMOVE_WHEN_CLOSED)
    }

    /// Opens the file.
    pub fn open(self, path: &str) -> Result<File, Error> {
        let (path_at, path_len) = sys::span(path.as_bytes());
        // SAFETY: the kernel only reads the path.
        let handle = unsafe { sys::ask(call::FILE_OPEN, [path_at, path_len, self.flags.into(), 0, 0, 0]) }?;
        Ok(File { handle: handle as u32 })
    }
}

/// Where [`File::seek`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seek {
    /// So many bytes from the start.
    Start(u64),
    /// So many bytes on from where the handle is, or back.
    Here(i64),
    /// So many bytes behind the end, or in front of it.
    End(i64),
}

/// How a part of a file is kept from other programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// They may read there, and keep it in this way as well. Nobody else writes.
    Shared,
    /// They can neither read nor write there. Only who can write the file may ask for this.
    Alone,
}

/// What there is to know of an open file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// How long it is.
    pub size: u64,
    /// Where the handle is.
    pub position: u64,
    /// When it was last changed, if that is recorded.
    pub modified: Option<DateTime>,
    /// The volume it is on, by its number.
    pub volume: u32,
    /// The number of the file. Everybody who has it open has the same one.
    pub number: u64,
}

/// A file that is open. It is closed when this is dropped, and when the program ends.
///
/// Whether the program may use it was decided when it was opened. As long as it is open nobody
/// removes it, gives it or a folder it is in another name or puts another file in its place,
/// not even this program, and its volume is not closed: all that is [`Error::InUse`]. A
/// disk can still be pulled out; then everything here is [`Error::DiskRemoved`].
///
/// All threads of a program can use one at once. The place the file is at moves on by what one
/// of them has read or written before the next one begins, so none gets a byte that another one
/// has.
#[derive(Debug, PartialEq, Eq)]
pub struct File {
    handle: u32,
}

impl File {
    /// Opens a file that is there, for reading.
    pub fn open(path: &str) -> Result<Self, Error> {
        Options::new().read().open(path)
    }

    /// Makes a file, or empties the one that is there, for reading and writing.
    pub fn create(path: &str) -> Result<Self, Error> {
        Options::new().read().write().create().empty().open(path)
    }

    /// The number the system knows it by.
    pub fn handle(&self) -> u32 {
        self.handle
    }

    fn ask(&self, number: u64, [first, second, third]: [u64; 3]) -> Result<u64, Error> {
        sys::ask_plain(number, [self.handle.into(), first, second, third, 0, 0])
    }

    fn read_from(&self, at: u64, buffer: &mut [u8]) -> Result<usize, Error> {
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which the caller
        // lent for it.
        let read = unsafe { sys::ask(call::HANDLE_READ, [self.handle.into(), buffer_at, buffer_len, at, FOREVER, 0]) }?;
        Ok(read as usize)
    }

    fn write_to(&self, at: u64, data: &[u8]) -> Result<usize, Error> {
        let (data_at, data_len) = sys::span(data);
        // SAFETY: the kernel only reads the data.
        let written = unsafe { sys::ask(call::HANDLE_WRITE, [self.handle.into(), data_at, data_len, at, FOREVER, 0]) }?;
        Ok(written as usize)
    }

    /// Reads from where the file is, and moves on by that. Returns the number of bytes read,
    /// which is zero only at the end of the file or for an empty buffer.
    pub fn read(&self, buffer: &mut [u8]) -> Result<usize, Error> {
        self.read_from(CURRENT, buffer)
    }

    /// Reads from a place of the file, and leaves it where it is.
    pub fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, Error> {
        self.read_from(offset, buffer)
    }

    /// Writes where the file is, and moves on by that. Returns how many of the bytes were
    /// written: fewer if something went wrong on the way, which the next call says.
    pub fn write(&self, data: &[u8]) -> Result<usize, Error> {
        self.write_to(CURRENT, data)
    }

    /// Writes at a place of the file, and leaves it where it is. If the file ends before that
    /// place, zeros come in between.
    pub fn write_at(&self, offset: u64, data: &[u8]) -> Result<usize, Error> {
        self.write_to(offset, data)
    }

    /// Writes all of this where the file is.
    pub fn write_all(&self, data: &[u8]) -> Result<(), Error> {
        let mut done = 0;
        while done < data.len() {
            done += self.write(&data[done..])?;
        }
        Ok(())
    }

    /// Writes all of this at a place of the file.
    pub fn write_all_at(&self, offset: u64, data: &[u8]) -> Result<(), Error> {
        let mut done = 0;
        while done < data.len() {
            done += self.write_at(offset + done as u64, &data[done..])?;
        }
        Ok(())
    }

    /// Goes to another place, which can lie behind the end. Returns where that is, from the
    /// start.
    pub fn seek(&self, to: Seek) -> Result<u64, Error> {
        let (distance, from) = match to {
            Seek::Start(place) => (place, handle::FROM_START),
            Seek::Here(distance) => (distance as u64, handle::FROM_HERE),
            Seek::End(distance) => (distance as u64, handle::FROM_END),
        };
        self.ask(call::HANDLE_SEEK, [distance, from.into(), 0])
    }

    /// How long the file is, where the handle is, and what else there is to know.
    pub fn state(&self) -> Result<State, Error> {
        let mut state = HandleState::default();
        let (state_at, state_len) = ((&raw mut state) as u64, size_of::<HandleState>() as u64);
        // SAFETY: the kernel writes at most one `HandleState` to the address, which is that of
        // one of this function's.
        unsafe { sys::ask(call::HANDLE_STATE, [self.handle.into(), state_at, state_len, 0, 0, 0]) }?;
        Ok(State {
            size: state.size,
            position: state.position,
            modified: (state.changed.valid != 0).then_some(state.changed),
            volume: state.volume,
            number: state.file,
        })
    }

    /// Gives it another length: what is behind it goes, what is missing is filled with zeros.
    pub fn set_len(&self, size: u64) -> Result<(), Error> {
        self.ask(call::HANDLE_SIZE, [size, 0, 0]).map(|_| ())
    }

    /// Waits until everything that was written is on the medium, where a power cut does not
    /// take it away again. It can take a moment.
    pub fn sync(&self) -> Result<(), Error> {
        self.ask(call::HANDLE_SYNC, [0; 3]).map(|_| ())
    }

    fn keep(&self, bytes: Range<u64>, kind: u32) -> Result<(), Error> {
        // No length at all is one without an end.
        let length = match bytes.end {
            u64::MAX => 0,
            end => end.checked_sub(bytes.start).filter(|length| *length != 0).ok_or(Error::BadArgument)?,
        };
        self.ask(call::HANDLE_LOCK, [bytes.start, length, kind.into()]).map(|_| ())
    }

    /// Keeps a part of the file from other programs; one that ends at `u64::MAX` goes on
    /// to the end, however long the file gets. [`Error::InUse`] if another program has some of it
    /// already: this never waits. The threads of this program do not keep each other from
    /// anything.
    ///
    /// The part is free again after [`Self::unlock`], when the program has closed the file as often
    /// as it has opened it, and when it ends.
    pub fn lock(&self, bytes: Range<u64>, keep: Keep) -> Result<(), Error> {
        self.keep(bytes, if keep == Keep::Shared { handle::SHARED } else { handle::ALONE })
    }

    /// Lets others use a part of the file again. It need not be one that was kept as a whole.
    pub fn unlock(&self, bytes: Range<u64>) -> Result<(), Error> {
        self.keep(bytes, handle::FREE)
    }

    /// The same open file once more: what one of the two reads or writes moves the place that both
    /// are at.
    pub fn copy(&self) -> Result<Self, Error> {
        let handle = self.ask(call::HANDLE_COPY, [ANY, 0, 0])?;
        Ok(Self { handle: handle as u32 })
    }
}

impl Drop for File {
    fn drop(&mut self) {
        // It is open, so there is nothing that could go wrong.
        let _ = self.ask(call::HANDLE_CLOSE, [0; 3]);
    }
}
