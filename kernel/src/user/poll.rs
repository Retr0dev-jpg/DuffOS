//! Waiting: for a pipe, and for several things at a time.
//!
//! Everything that a program can wait for has a list of those who do ([`WaitList`]): a pipe, a
//! socket, another program, a window, a stream of sound. A thread can stand in many of them at once.
//! So whoever waits for several things enters all their lists, looks at each of them, and sleeps
//! if none is so far. Whatever happens first wakes it, and it looks once more. That something
//! happens between the look and the sleep makes no difference: then it does not fall asleep.
//! Nobody looks every few milliseconds whether something has happened, and nobody sleeps
//! past what he waits for.
//!
//! Such a wait is over when the time is, when the program is ended, and when the user wants it to stop
//! what it is doing ([`stopped`]). The window of the program tells that to those who
//! wait here as well.

use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::{Error, FOREVER, PollRecord, poll as abi};

use super::Process;
use super::access::{bytes_in, check, copy_out, length};
use super::files::{self, Open};
use super::net::stopped;
use super::syscall::child_of;
use crate::audio::{self, Stream};
use crate::gui::window::Window;
use crate::net::sockets;
use crate::sync::WaitList;
use crate::{room, task, time};

/// Until when somebody waits.
#[derive(Clone, Copy)]
pub(super) struct Until {
    /// The tick, if it is not for ever.
    end: Option<u64>,
}

impl Until {
    /// For so many milliseconds, or for ever. The tick that has begun does not count, so it is not
    /// over too early.
    pub(super) fn after(timeout_ms: u64) -> Self {
        let ticks = match timeout_ms {
            0 => 0,
            _ => timeout_ms.div_ceil(time::MS_PER_TICK).saturating_add(1),
        };
        Self { end: (timeout_ms != FOREVER).then(|| time::ticks().saturating_add(ticks)) }
    }

    /// Sleeps until somebody wakes the calling task, or the time is over. Returns `false` if it was
    /// before that.
    fn sleep(self) -> bool {
        let Some(end) = self.end else {
            task::wait();
            return true;
        };
        let now = time::ticks();
        if now < end {
            task::wait_timeout(time::ms_of(end - now));
        }
        now < end
    }
}

/// Waits until `look` finds something. Those who bring that about wake the tasks in `list`.
pub(super) fn wait<T>(
    process: &Process,
    until: Until,
    list: &WaitList,
    look: impl FnMut() -> Option<T>,
) -> Result<T, Error> {
    wait_in(process, until, |each| each(list), look)
}

/// The same with several lists: `lists` does with each of them what it is told.
fn wait_in<T>(
    process: &Process,
    until: Until,
    lists: impl Fn(fn(&WaitList)),
    mut look: impl FnMut() -> Option<T>,
) -> Result<T, Error> {
    let main = process.windows.main();
    let with_all = |what: fn(&WaitList)| {
        lists(what);
        if let Some(main) = &main {
            what(main.told_to_stop());
        }
    };
    let found = loop {
        with_all(WaitList::enter);
        if let Some(found) = look() {
            break Ok(found);
        }
        if stopped(process) {
            break Err(Error::Interrupted);
        }
        if !until.sleep() {
            break Err(Error::TimedOut);
        }
    };
    with_all(WaitList::leave);
    found
}

/// Something that a program waits for, as it was found by its number. It stays what it is for
/// as long as the wait lasts, also if another thread of the program lets go of it meanwhile.
enum Thing {
    Handle(Arc<Open>),
    /// Looked up by its number each time, because the network has them all in one place.
    Socket(u32),
    Program(Arc<Process>),
    Window(Arc<Window>),
    /// All windows of the program, of which this is the main one.
    Windows(Arc<Window>),
    Sound(Arc<Stream>),
    /// There is nothing with that number.
    Nothing,
}

impl Thing {
    fn named(process: &Process, record: &PollRecord) -> Result<Self, Error> {
        if record.wanted & !(abi::READ | abi::WRITE | abi::ASKED) != 0 {
            return Err(Error::BadArgument);
        }
        let number = u64::from(record.number);
        let found = match record.kind {
            abi::HANDLE => files::of(process, number).map(Self::Handle),
            abi::SOCKET => Ok(Self::Socket(record.number)),
            abi::PROGRAM => child_of(process, number).map(Self::Program),
            abi::WINDOW if record.number == abi::ANY_WINDOW => {
                process.windows.main().map(Self::Windows).ok_or(Error::NoWindow)
            }
            abi::WINDOW => process.windows.named(number).map(Self::Window),
            abi::SOUND => audio::find(process, number).map(Self::Sound),
            _ => return Err(Error::BadArgument),
        };
        Ok(found.unwrap_or(Self::Nothing))
    }

    /// Those who are woken when it may be otherwise.
    fn waiting(&self, process: &Process, with: fn(&WaitList)) {
        match self {
            Self::Handle(open) => {
                if let Some(list) = open.waiting(process) {
                    with(list);
                }
            }
            Self::Socket(_) => with(sockets::waiting()),
            Self::Program(child) => with(&child.watchers),
            Self::Window(window) | Self::Windows(window) => with(window.waiting()),
            Self::Sound(stream) => with(&stream.writers),
            Self::Nothing => {}
        }
    }

    /// What of [`abi`] is so. `wanted` is what somebody waits for; what the thing cannot do has failed.
    /// If it is a window, `is_only` says that the program waits for no other one.
    fn found(&self, process: &Process, wanted: u32, is_only: bool) -> u32 {
        let read_if = |is_so: bool| match (wanted & !abi::READ, is_so) {
            (0, true) => abi::READ,
            (0, false) => 0,
            _ => abi::FAILED,
        };
        match self {
            Self::Handle(open) => open.found(process, wanted),
            Self::Socket(number) => sockets::found(process.id(), *number, wanted),
            Self::Program(child) => {
                // Asked first: what it wrote before it ended is there by then.
                let ended = if child.ended().is_some() { abi::ENDED } else { 0 };
                let written = child.output.as_ref().map(|output| !output.data.lock().is_empty());
                match written {
                    None if wanted & abi::READ != 0 => abi::FAILED | ended,
                    written => read_if(written == Some(true) || ended != 0) | ended,
                }
            }
            Self::Window(window) if window.is_closed() => abi::FAILED | abi::ENDED,
            Self::Window(window) => read_if(window.has_events(is_only)),
            Self::Windows(_) => read_if(process.windows.all().any(|window| window.has_events(false))),
            Self::Sound(stream) => match stream.has_room() {
                None => abi::FAILED | abi::ENDED,
                Some(_) if wanted & !abi::WRITE != 0 => abi::FAILED,
                Some(true) => abi::WRITE,
                Some(false) => 0,
            },
            Self::Nothing => abi::FAILED,
        }
    }
}

/// Waits until one of the things in the records at `address` happens, and marks those that have.
/// Answers how many that are.
pub(super) fn poll(process: &Process, address: u64, count: u64, timeout_ms: u64) -> Result<u64, Error> {
    let count = length(count)?;
    if count > abi::MOST {
        return Err(Error::BadArgument);
    }
    let bytes = count * size_of::<PollRecord>();
    check(process, address, bytes, true)?;
    let mut records: Vec<PollRecord> = room::list(count).map_err(|_| Error::NoMemory)?;
    let named = bytes_in(process, address, bytes as u64, bytes)?;
    let (named, _) = named.as_chunks::<{ size_of::<PollRecord>() }>();
    records.extend(named.iter().filter_map(|record| duffos_abi::from_bytes::<PollRecord>(record)));
    let mut things = room::list(count).map_err(|_| Error::NoMemory)?;
    for record in &records {
        things.push(Thing::named(process, record)?);
    }
    let windows = things.iter().filter(|thing| matches!(thing, Thing::Window(_) | Thing::Windows(_))).count();
    let lists = |with: fn(&WaitList)| things.iter().for_each(|thing| thing.waiting(process, with));
    let mut look = || {
        let mut happened = 0;
        for (record, thing) in records.iter_mut().zip(&things) {
            let found = thing.found(process, record.wanted, windows == 1);
            record.happened = found & (record.wanted | abi::ENDED | abi::FAILED);
            happened += u64::from(record.happened != 0);
        }
        (happened != 0).then_some(happened)
    };
    let happened = match wait_in(process, Until::after(timeout_ms), lists, &mut look) {
        Err(Error::TimedOut) => 0,
        happened => happened?,
    };
    let mut marked = room::list(bytes).map_err(|_| Error::NoMemory)?;
    records.iter().for_each(|record| marked.extend_from_slice(duffos_abi::bytes_of(record)));
    copy_out(process, address, &marked)?;
    Ok(happened)
}
