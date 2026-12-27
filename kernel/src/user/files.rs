//! What a program has open: its handles.
//!
//! A handle is a number, the lowest that is free, for one of the [`MAX_HANDLES`] places in
//! the table that a program has. 0, 1 and 2 are there from the start: what it reads, what it
//! writes, and where it says what went wrong. What a handle stands for ([`Open`]) has a place
//! that moves on when something is read or written, and which two handles have together if one is
//! a copy of the other. Threads that read through one handle get one piece each and none twice,
//! because the place is locked for as long as one of them reads.
//!
//! A program that starts another one can give it what it has open itself ([`give`]): the two
//! have it together then, with the place it is at, and it is closed when both have let go of it. The new
//! one gets nothing by that but what is behind this handle.
//!
//! Whether a program may use a file is asked when it opens it ([`open`]), like for every other
//! call that names one. From then on the handle is the right. What the kernel knows of the file
//! is in [`crate::fs::opened`].
//!
//! Nothing here waits for another program, but for the reader of what the program writes, and for
//! whoever has the other end of a pipe ([`super::pipe`]). A long request is done in pieces:
//! between two of them others get at the volume, and a program that somebody has ended ends.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;
use core::sync::atomic::Ordering;

use duffos_abi::handle::{self as abi, MAX_HANDLES};
use duffos_abi::start::NOTHING;
use duffos_abi::{Error, FOREVER, HandleState, poll};
use duffos_fs::FsError;
use duffos_fs::opened::{Keep, LockError, MOST_PARTS, Program};
use duffos_guard::rules::Need;

use super::access::{Named, check, copy_in, copy_out, length, record_out};
use super::pipe::{self, ReadEnd, WriteEnd};
use super::process::{OUTPUT_BYTES, WAIT_STEP_MS};
use super::syscall::date_time;
use super::telling::About;
use super::Process;
use crate::arch::cpu;
use crate::fs::opened::{self, How, Make, Opened};
use crate::klog::log_info;
use crate::sync::{Mutex, MutexGuard, WaitList};
use crate::{rights, room, task, time};

/// What is read or written in one request to a volume, and what is asked for if there is no
/// memory for that.
const PIECE_BYTES: usize = 1024 * 1024;
const SMALL_PIECE_BYTES: usize = 64 * 1024;
/// By how much a file grows at a time that is to be much longer, and the largest gap that is filled
/// together with what comes behind it. Others that use the volume wait for as long as it takes to
/// write so many zeros.
const STEP_BYTES: u64 = 4 * 1024 * 1024;
/// The largest place in a file: what answers one is no error.
const LAST_PLACE: u64 = i64::MAX as u64;

/// What a handle stands for.
enum Thing {
    /// Nothing: whoever reads is at the end.
    Nothing,
    /// What the program writes for whoever has started it ([`Process::output`]).
    Written,
    /// The same of another program, which has given this one its own.
    WrittenBy(Arc<Process>),
    File(Opened),
    /// The ends of a pipe.
    Reads(ReadEnd),
    Writes(WriteEnd),
}

/// Something that is open. Handles that are copies of each other have the same one.
pub(super) struct Open {
    thing: Thing,
    /// How it was opened, as the program has said it.
    flags: u32,
    /// Where it is in the file. Programs that have given each other the file have this together.
    position: Arc<Mutex<u64>>,
    /// It is a file that another program has opened and given to this one.
    is_given: bool,
}

impl Open {
    fn new(thing: Thing, flags: u32) -> Arc<Self> {
        Arc::new(Self { thing, flags, position: Arc::new(Mutex::new("file-position", 0)), is_given: false })
    }

    /// The same for the program that is given it. A file has to know who has it open.
    fn for_another(self: &Arc<Self>, program: Program<'_>) -> Result<Arc<Self>, FsError> {
        let Thing::File(file) = &self.thing else {
            return Ok(self.clone());
        };
        let thing = Thing::File(file.for_another(program)?);
        Ok(Arc::new(Self { thing, flags: self.flags, position: self.position.clone(), is_given: true }))
    }

    /// The file, if it was opened for this. What is no file has neither a place nor a length.
    fn file(&self, flag: u32) -> Result<&Opened, Error> {
        match &self.thing {
            _ if self.flags & flag == 0 => Err(Error::BadHandle),
            Thing::File(file) => Ok(file),
            _ => Err(Error::BadArgument),
        }
    }

    /// Whose starter gets what is written here by `process`, if anybody does.
    fn writes_for<'a>(&'a self, process: &'a Process) -> Option<&'a Process> {
        match &self.thing {
            Thing::Written => Some(process),
            Thing::WrittenBy(other) => Some(other),
            _ => None,
        }
    }

    /// The tasks that are woken when `process` may be able to read or write here, if that is ever
    /// otherwise than it is now.
    pub(super) fn waiting<'a>(&'a self, process: &'a Process) -> Option<&'a WaitList> {
        match &self.thing {
            Thing::Nothing | Thing::File(_) => None,
            Thing::Reads(end) => Some(end.waiting()),
            Thing::Writes(end) => Some(end.waiting()),
            Thing::Written | Thing::WrittenBy(_) => {
                self.writes_for(process).and_then(|process| process.output.as_ref()).map(|output| &output.writers)
            }
        }
    }

    /// What of [`poll`] is so, for `process`, which waits for what `wanted` says. What it wants to do and
    /// cannot has failed.
    pub(super) fn found(&self, process: &Process, wanted: u32) -> u32 {
        let wants = |what: u32| wanted & what != 0;
        let can = |flag: u32| self.flags & flag != 0;
        let asks_a_pipe = matches!(self.thing, Thing::Writes(_));
        if wants(poll::READ) && !can(abi::READ) || wants(poll::WRITE) && !can(abi::WRITE) || wants(poll::ASKED) && !asks_a_pipe {
            return poll::FAILED;
        }
        match &self.thing {
            // Nobody waits for the end, or for a disk.
            Thing::Nothing | Thing::File(_) => poll::READ | poll::WRITE,
            Thing::Reads(end) => end.found(wants(poll::READ)),
            Thing::Writes(end) => end.found(wants(poll::WRITE)),
            Thing::Written | Thing::WrittenBy(_) => {
                let output = self.writes_for(process).and_then(|process| process.output.as_ref());
                if output.is_none_or(|output| output.has_room()) { poll::WRITE } else { 0 }
            }
        }
    }
}

/// What a program is given by the one that starts it.
pub(super) struct Given {
    /// What it finds under its first three handles, where that is not what every program has there.
    pub(super) handles: [Option<Arc<Open>>; 3],
    pub(super) environment: Option<Arc<Vec<u8>>>,
}

/// What stands behind the handle `number` of `process`, for the program that it starts, which is to find it
/// under its own handle `place`. `None` if it says that it gives nothing.
pub(super) fn give(process: &Arc<Process>, number: u32, place: u32) -> Result<Option<Arc<Open>>, Error> {
    if number == NOTHING {
        return Ok(None);
    }
    let open = of(process, number.into())?;
    if open.flags & if place == abi::INPUT { abi::READ } else { abi::WRITE } == 0 {
        return Err(Error::BadHandle);
    }
    match open.thing {
        // Whoever has started this program gets what that one writes.
        Thing::Written => Ok(Some(Open::new(Thing::WrittenBy(process.clone()), open.flags))),
        _ => Ok(Some(open)),
    }
}

/// One place in the table.
enum Slot {
    Free,
    /// For something that is being opened.
    Taken,
    Open(Arc<Open>),
}

/// The handles of a program.
pub(super) struct Handles(Vec<Slot>);

impl Handles {
    /// Those that a program has when it starts, with what it is given.
    pub(super) fn new(program: Program<'_>, given: Option<&Given>) -> Result<Mutex<Self>, FsError> {
        let written = Open::new(Thing::Written, abi::WRITE);
        let mut slots = [Open::new(Thing::Nothing, abi::READ), written.clone(), written];
        for (slot, open) in slots.iter_mut().zip(given.iter().flat_map(|given| &given.handles)) {
            if let Some(open) = open {
                *slot = open.for_another(program)?;
            }
        }
        Ok(Mutex::new("program-handles", Self(slots.into_iter().map(Slot::Open).collect())))
    }

    /// Takes the lowest number that is free.
    fn take(&mut self) -> Result<usize, Error> {
        let number = self.0.iter().position(|slot| matches!(slot, Slot::Free)).unwrap_or(self.0.len());
        if number >= MAX_HANDLES as usize {
            return Err(Error::TooManyOpen);
        }
        self.put(number, Slot::Taken)?;
        Ok(number)
    }

    /// Puts something into a place, and returns what was there.
    fn put(&mut self, number: usize, new: Slot) -> Result<Slot, Error> {
        if number >= self.0.len() {
            self.0.try_reserve(number + 1 - self.0.len()).map_err(|_| Error::NoMemory)?;
            self.0.resize_with(number + 1, || Slot::Free);
        }
        Ok(mem::replace(&mut self.0[number], new))
    }

    /// What is open under a number that a program has named.
    fn get(&self, number: u64) -> Result<&Arc<Open>, Error> {
        let slot = usize::try_from(number).ok().filter(|number| *number < self.0.len()).ok_or(Error::BadHandle)?;
        cpu::speculation_barrier();
        match &self.0[slot] {
            Slot::Open(open) => Ok(open),
            Slot::Free | Slot::Taken => Err(Error::BadHandle),
        }
    }
}

/// The program that has a file open on the volume with this number, if there is one.
pub fn open_on(volume: u32) -> Option<String> {
    opened::on(volume)
}

/// What is open under this number. It stays open for as long as the caller has it, also if
/// another thread closes the handle meanwhile.
pub(super) fn of(process: &Process, number: u64) -> Result<Arc<Open>, Error> {
    process.handles.lock().get(number).cloned()
}

/// How a file is opened with these flags.
fn how(flags: u32) -> Result<How, Error> {
    let has = |flag: u32| flags & flag != 0;
    let all = abi::READ | abi::WRITE | abi::CREATE | abi::NEW | abi::EMPTY | abi::APPEND | abi::REMOVE_WHEN_CLOSED;
    let (reads, writes) = (has(abi::READ), has(abi::WRITE));
    let is_for_writing = has(abi::CREATE | abi::NEW | abi::EMPTY | abi::APPEND);
    if flags & !all != 0 || !(reads || writes) || is_for_writing && !writes {
        return Err(Error::BadArgument);
    }
    let makes = match (has(abi::NEW), has(abi::CREATE)) {
        (true, _) => Some(Make::New),
        (false, true) => Some(Make::IfMissing),
        (false, false) => None,
    };
    Ok(How { reads, writes, makes, empties: has(abi::EMPTY), passes: has(abi::REMOVE_WHEN_CLOSED) })
}

/// Opens a file, if the program may do with it what it wants to.
pub(super) fn open(process: &Process, path: &Named, flags: u64) -> Result<u64, Error> {
    let flags = u32::try_from(flags).map_err(|_| Error::BadArgument)?;
    let how = how(flags)?;
    let number = process.handles.lock().take()?;
    let needs = [(Need::Read, how.reads), (Need::Write, how.writes), (Need::Change, how.passes)];
    let opened = rights::with_files(process, |judge| {
        let mut disk = String::new();
        for (need, _) in needs.iter().filter(|(_, is_needed)| *is_needed) {
            disk = judge.file(path, *need)?;
        }
        let result = match judge.files().open(&disk, &how) {
            Err(FsError::NotFound) if how.makes.is_some() && judge.makes_data_folder(&disk)? => {
                judge.files().open(&disk, &how)
            }
            result => result,
        };
        judge.note_who_has(result, &[&disk])
    });
    let (slot, answer) = match opened {
        Ok(file) => {
            let kept = flags & (abi::READ | abi::WRITE | abi::APPEND | abi::REMOVE_WHEN_CLOSED);
            (Slot::Open(Open::new(Thing::File(file), kept)), Ok(number as u64))
        }
        Err(error) => (Slot::Free, Err(error)),
    };
    // Another thread may have made a copy of something with this number meanwhile. It is closed
    // when nobody holds the table any more.
    let before = process.handles.lock().put(number, slot);
    before.map(drop)?;
    answer
}

/// Makes a pipe, and writes the numbers of its two ends to `address`.
pub(super) fn pipe(process: &Process, address: u64, flags: u64) -> Result<u64, Error> {
    if flags & !abi::LIKE_A_TERMINAL != 0 {
        return Err(Error::BadArgument);
    }
    check(process, address, size_of::<[u32; 2]>(), true)?;
    let (reads, writes) = pipe::make(process, flags & abi::LIKE_A_TERMINAL != 0)?;
    let [reads, writes] = [Open::new(Thing::Reads(reads), abi::READ), Open::new(Thing::Writes(writes), abi::WRITE)];
    let numbers = {
        let mut handles = process.handles.lock();
        let first = handles.take()?;
        match handles.take() {
            Ok(second) => {
                handles.put(first, Slot::Open(reads))?;
                handles.put(second, Slot::Open(writes))?;
                [first, second]
            }
            Err(error) => {
                handles.put(first, Slot::Free)?;
                return Err(error);
            }
        }
    };
    let [first, second] = numbers.map(|number| (number as u32).to_le_bytes());
    copy_out(process, address, &[first, second].concat())?;
    Ok(0)
}

/// Turns the error of a file that is open into the code for the program, and keeps its words.
fn refused(process: &Process, file: &Opened, error: FsError) -> Error {
    rights::refused_by(process, error, file.who_has(process.id()))
}

/// Where something is read or written.
enum Place<'a> {
    /// Where the handle is, which nobody else moves meanwhile.
    Here(MutexGuard<'a, u64>),
    There(u64),
}

impl<'a> Place<'a> {
    fn of(open: &'a Open, at: u64) -> Self {
        if at == abi::CURRENT { Place::Here(open.position.lock()) } else { Place::There(at) }
    }

    fn get(&self) -> u64 {
        match self {
            Place::Here(place) => **place,
            Place::There(place) => *place,
        }
    }

    fn set(&mut self, new: u64) {
        match self {
            Place::Here(place) => **place = new,
            Place::There(place) => *place = new,
        }
    }
}

/// Room for one piece of `bytes`.
fn piece(bytes: usize) -> Result<Vec<u8>, Error> {
    room::zeros(bytes.min(PIECE_BYTES))
        .or_else(|_| room::zeros(bytes.min(SMALL_PIECE_BYTES)))
        .map_err(|_| Error::NoMemory)
}

/// What a request in pieces comes to: what was done counts, and what went wrong after that the
/// next one finds out.
fn as_far_as_it_went(done: usize, result: Result<(), Error>) -> Result<u64, Error> {
    match result {
        Err(error) if done == 0 => Err(error),
        _ => Ok(done as u64),
    }
}

/// Fails if nothing can be there.
fn in_a_file(place: u64, bytes: usize) -> Result<u64, Error> {
    place.checked_add(bytes as u64).filter(|end| *end <= LAST_PLACE).ok_or(Error::BadArgument)
}

/// Reads into the memory of the program at `address`, `bytes` at most. The time counts for a pipe.
pub(super) fn read(
    process: &Process,
    number: u64,
    [address, bytes]: [u64; 2],
    at: u64,
    timeout_ms: u64,
) -> Result<u64, Error> {
    let open = of(process, number)?;
    let wanted = length(bytes)?;
    match &open.thing {
        // What is no file has no place.
        Thing::Nothing | Thing::Reads(_) if at != abi::CURRENT => return Err(Error::BadArgument),
        Thing::Nothing => return Ok(0),
        Thing::Reads(end) => return end.read(process, address, wanted, timeout_ms),
        _ => {}
    }
    let file = open.file(abi::READ)?;
    check(process, address, wanted, true)?;
    let mut place = Place::of(&open, at);
    in_a_file(place.get(), wanted)?;
    let mut piece = piece(wanted)?;
    let mut done = 0;
    let mut go_on = || {
        while done < wanted {
            if process.is_killed() {
                return Err(Error::Interrupted);
            }
            let ask = (wanted - done).min(piece.len());
            let count = file
                .read_at(process.id(), place.get(), &mut piece[..ask])
                .map_err(|error| refused(process, file, error))?;
            copy_out(process, address + done as u64, &piece[..count])?;
            done += count;
            place.set(place.get() + count as u64);
            if count < ask {
                // The end of the file.
                break;
            }
        }
        Ok(())
    };
    let result = go_on();
    as_far_as_it_went(done, result)
}

/// Writes `bytes` that lie at `address` in the memory of the program. The time counts for what waits
/// for a reader.
pub(super) fn write(
    process: &Process,
    number: u64,
    [address, bytes]: [u64; 2],
    at: u64,
    timeout_ms: u64,
) -> Result<u64, Error> {
    let open = of(process, number)?;
    let wanted = length(bytes)?;
    match (&open.thing, open.writes_for(process)) {
        (Thing::Writes(_), _) | (_, Some(_)) if at != abi::CURRENT => return Err(Error::BadArgument),
        (Thing::Writes(end), _) => return end.write(process, address, wanted, timeout_ms),
        (_, Some(writer)) => return write_out(process, writer, [address, wanted as u64], timeout_ms),
        _ => {}
    }
    let file = open.file(abi::WRITE)?;
    check(process, address, wanted, false)?;
    let mut place = Place::of(&open, at);
    in_a_file(place.get(), wanted)?;
    let mut piece = piece(wanted)?;
    let mut done = 0;
    let mut go_on = || {
        while done < wanted {
            if process.is_killed() {
                return Err(Error::Interrupted);
            }
            let length = (wanted - done).min(piece.len());
            copy_in(process, address + done as u64, &mut piece[..length])?;
            let data = &piece[..length];
            let end = if open.flags & abi::APPEND != 0 {
                file.append(process.id(), data).map_err(|error| refused(process, file, error))?
            } else {
                let at = place.get();
                write_there(process, file, at, data)?;
                at + length as u64
            };
            done += length;
            place.set(end);
        }
        Ok(())
    };
    let result = go_on();
    as_far_as_it_went(done, result)
}

/// Writes at `place`. If that is far behind the end the file is made longer first. Either all of it
/// is there afterwards, or the file is as long as it was.
fn write_there(process: &Process, file: &Opened, place: u64, data: &[u8]) -> Result<(), Error> {
    let refused = |error| refused(process, file, error);
    let (by, end) = (process.id(), place + data.len() as u64);
    // How long it was before that.
    let mut before = None;
    loop {
        match file.write_at(by, place, data, STEP_BYTES) {
            Err(FsError::BeyondEnd) => {}
            result => {
                if let (Err(_), Some(size)) = (&result, before) {
                    // If this fails as well there is nothing left to be done about it.
                    let _ = file.set_len(by, place, size);
                }
                return result.map_err(refused);
            }
        }
        // This comes back if somebody else makes the file shorter again and again.
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        let size = file.metadata().map_err(refused)?.size;
        // Nobody waits for gigabytes of zeros if there is no room for what comes behind them.
        file.has_room(end, end.saturating_sub(size)).map_err(refused)?;
        lengthen(process, file, size, place)?;
        before = Some(size).filter(|size| *size < place);
    }
}

/// Makes a file with `from` bytes `to` bytes long, a step at a time. If that comes to nothing
/// the file is as it was. Nothing happens if somebody else gives it another length meanwhile and
/// it is long enough by that.
fn lengthen(process: &Process, file: &Opened, from: u64, to: u64) -> Result<(), Error> {
    let by = process.id();
    let refused = |error| refused(process, file, error);
    file.has_room(to, to.saturating_sub(from)).map_err(refused)?;
    let mut size = from;
    while size < to {
        let next = ((size / STEP_BYTES + 1) * STEP_BYTES).min(to);
        let result = if process.is_killed() {
            Err(Error::Interrupted)
        } else {
            file.set_len(by, size, next).map_err(refused)
        };
        match result {
            Ok(true) => size = next,
            Ok(false) => size = file.metadata().map_err(refused)?.size,
            Err(error) => {
                if size != from {
                    // If this fails as well there is nothing left to be done about it.
                    let _ = file.set_len(by, size, from);
                }
                return Err(error);
            }
        }
    }
    Ok(())
}

/// Moves a handle: by `distance`, a number with a sign, from the start, from where it is, or
/// from the end.
pub(super) fn seek(process: &Process, number: u64, distance: u64, from: u64) -> Result<u64, Error> {
    let open = of(process, number)?;
    let file = open.file(abi::READ | abi::WRITE)?;
    let mut position = open.position.lock();
    let base = match u32::try_from(from) {
        Ok(abi::FROM_START) => 0,
        Ok(abi::FROM_HERE) => *position,
        Ok(abi::FROM_END) => file.metadata().map_err(|error| refused(process, file, error))?.size,
        _ => return Err(Error::BadArgument),
    };
    let new = base.checked_add_signed(distance as i64).filter(|place| *place <= LAST_PLACE);
    let new = new.ok_or(Error::BadArgument)?;
    *position = new;
    Ok(new)
}

/// Says what a handle stands for.
pub(super) fn state(process: &Process, number: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let open = of(process, number)?;
    let mut state = HandleState { flags: open.flags, ..HandleState::default() };
    let mut pipe = |(is_terminal, bytes): (bool, usize)| {
        state.kind = if is_terminal { abi::TERMINAL } else { abi::PIPE };
        state.size = bytes as u64;
    };
    match &open.thing {
        Thing::Nothing => state.kind = abi::NOTHING,
        Thing::Written | Thing::WrittenBy(_) => state.kind = abi::WRITTEN,
        Thing::Reads(end) => pipe(end.state()),
        Thing::Writes(end) => pipe(end.state()),
        Thing::File(file) => {
            let found = file.metadata().map_err(|error| refused(process, file, error))?;
            state.kind = abi::FILE;
            state.size = found.size;
            state.position = *open.position.lock();
            state.changed = date_time(found.modified);
            state.volume = file.volume();
            state.file = file.number();
        }
    }
    record_out(process, &state, buffer, buffer_len)
}

/// Gives a file another length.
pub(super) fn set_size(process: &Process, number: u64, size: u64) -> Result<u64, Error> {
    let open = of(process, number)?;
    let file = open.file(abi::WRITE)?;
    in_a_file(size, 0)?;
    loop {
        let now = file.metadata().map_err(|error| refused(process, file, error))?.size;
        if size > now {
            lengthen(process, file, now, size)?;
            return Ok(0);
        }
        if size == now || file.set_len(process.id(), now, size).map_err(|error| refused(process, file, error))? {
            return Ok(0);
        }
        // Somebody else has changed it in this moment.
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
    }
}

pub(super) fn sync(process: &Process, number: u64) -> Result<u64, Error> {
    let open = of(process, number)?;
    let file = open.file(abi::READ | abi::WRITE)?;
    file.sync().map_err(|error| refused(process, file, error))?;
    Ok(0)
}

/// Keeps others from a part of a file. Who can only read it cannot have it alone: he could keep
/// everybody from a file that he may not change.
pub(super) fn lock(process: &Process, number: u64, start: u64, length: u64, kind: u64) -> Result<u64, Error> {
    let open = of(process, number)?;
    let (keep, flag) = match u32::try_from(kind) {
        Ok(abi::FREE) => (None, abi::READ | abi::WRITE),
        Ok(abi::SHARED) => (Some(Keep::Shared), abi::READ | abi::WRITE),
        Ok(abi::ALONE) => (Some(Keep::Alone), abi::WRITE),
        _ => return Err(Error::BadArgument),
    };
    let file = open.file(flag)?;
    let end = if length == 0 { Some(u64::MAX) } else { start.checked_add(length) };
    let end = end.filter(|end| start < *end).ok_or(Error::BadArgument)?;
    file.lock(process.id(), start..end, keep).map_err(|error| match error {
        LockError::InUse => refused(process, file, FsError::InUse),
        LockError::TooMany => Error::TooManyOpen,
        LockError::NoMemory => Error::NoMemory,
    })?;
    Ok(0)
}

/// Makes a second handle for the same thing, with this number or the lowest that is free.
pub(super) fn copy(process: &Process, number: u64, to: u64) -> Result<u64, Error> {
    let (to, before) = {
        let mut handles = process.handles.lock();
        let open = handles.get(number)?.clone();
        let to = match to {
            abi::ANY => handles.take()?,
            to if to == number => return Ok(number),
            to => usize::try_from(to).ok().filter(|to| *to < MAX_HANDLES as usize).ok_or(Error::BadHandle)?,
        };
        cpu::speculation_barrier();
        (to, handles.put(to, Slot::Open(open))?)
    };
    // To close what was there can take a disk, and others need the table meanwhile.
    drop(before);
    Ok(to as u64)
}

pub(super) fn close(process: &Process, number: u64) -> Result<u64, Error> {
    let before = {
        let mut handles = process.handles.lock();
        handles.get(number)?;
        handles.put(number as usize, Slot::Free)?
    };
    drop(before);
    Ok(0)
}

/// Closes everything that a program has open whose last thread is leaving. The log says so of the files
/// that it has opened itself. One that it was given to read or to write it has from its start to its
/// end, and nobody expects it to close that.
pub(super) fn closed(process: &Process) {
    let slots = mem::take(&mut process.handles.lock().0);
    let mut files: Vec<Arc<Open>> = Vec::new();
    for slot in slots {
        if let Slot::Open(open) = slot
            && matches!(open.thing, Thing::File(_))
            && !open.is_given
            && !files.iter().any(|other| Arc::ptr_eq(other, &open))
        {
            files.push(open);
        }
    }
    if !files.is_empty() && !process.quiet {
        process.tells(About::Programs, || {
            log_info!(
                "Closed {} that {} (program {}) had open",
                if files.len() == 1 { String::from("the file") } else { format!("the {} files", files.len()) },
                process.name,
                process.id
            );
        });
    }
}

/// Writes `bytes` for whoever has started `writer`: as much as there is room for, and waits for room for the
/// rest, for `timeout_ms` at most. Returns how many bytes were taken. Without a reader they go nowhere, and
/// are taken all the same. It is `process` that writes: mostly the same program.
pub(super) fn pipe_write(process: &Process, writer: &Process, bytes: &[u8], started: u64, timeout_ms: u64) -> usize {
    let Some(pipe) = &writer.output else {
        return bytes.len();
    };
    let mut done = 0;
    loop {
        pipe.writers.enter();
        if pipe.abandoned.load(Ordering::Acquire) {
            // Nobody reads any more, or the reader is told that this was all.
            done = bytes.len();
            break;
        }
        let taken = {
            let mut data = pipe.data.lock();
            let taken = OUTPUT_BYTES.saturating_sub(data.len()).min(bytes.len() - done);
            // Room for this much was set aside when the pipe was made.
            data.extend(&bytes[done..done + taken]);
            taken
        };
        done += taken;
        if taken > 0 {
            writer.watchers.wake_all_soon();
        }
        let waited = time::ms_of(time::ticks().saturating_sub(started));
        if done == bytes.len() || process.is_killed() || timeout_ms != FOREVER && waited >= timeout_ms {
            break;
        }
        task::wait_timeout(WAIT_STEP_MS);
    }
    pipe.writers.leave();
    done
}

/// Writes what lies in the memory of `process` for whoever has started `writer`.
fn write_out(process: &Process, writer: &Process, [address, bytes]: [u64; 2], timeout_ms: u64) -> Result<u64, Error> {
    let length = length(bytes)?;
    check(process, address, length, false)?;
    let started = time::ticks();
    let mut buffer = [0u8; 512];
    let mut done = 0;
    while done < length {
        let piece = (length - done).min(buffer.len());
        copy_in(process, address + done as u64, &mut buffer[..piece])?;
        let taken = pipe_write(process, writer, &buffer[..piece], started, timeout_ms);
        done += taken;
        if taken < piece {
            break;
        }
    }
    Ok(done as u64)
}

// The numbers of the contract are those of the crate.
const _: () = assert!(abi::MAX_PARTS as usize == MOST_PARTS && MAX_HANDLES > abi::ERRORS);
