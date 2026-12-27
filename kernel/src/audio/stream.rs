//! The streams the programs have open. A program knows each by a number that no other
//! stream ever had.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use duffos_abi::Error;
use duffos_abi::sound::MAX_STREAMS;
use duffos_audio::stream::Stream as Sound;
use duffos_audio::tone::Note;
use duffos_audio::{level, tone};

use super::{MOST_STREAMS, heard, look_after};
use crate::arch::cpu;
use crate::sync::{SpinLock, WaitList};
use crate::user::Process;

/// So much room has to be free before a program that waits for it is woken, unless it
/// needs less: a quarter of the queue. It would come back for every 10 ms otherwise.
const ENOUGH_ROOM: usize = duffos_audio::stream::QUEUE / 4;

/// Something that a program plays.
pub struct Stream {
    pub number: u64,
    /// Zero for what the system plays itself.
    pub program: u32,
    /// What the program is called.
    pub name: String,
    /// The queue. Held for as long as a block is copied or mixed.
    pub(super) sound: SpinLock<Sound>,
    /// 0 to 100.
    level: AtomicU8,
    /// When it was opened or went on last, as a number that grows with each time that
    /// happens to one of them.
    turn: AtomicU64,
    /// The program has closed it, or is over: it goes when it has been played. Set with
    /// the lock of the queue held.
    is_closed: AtomicBool,
    /// Those who wait for room, and those who wait until everything was heard.
    pub writers: WaitList,
    pub listeners: WaitList,
}

/// All of them. The engine works with a copy of the list, and looks here again when
/// `changes` is another number.
struct List {
    streams: Vec<Arc<Stream>>,
    changes: u64,
}

static STREAMS: SpinLock<List> = SpinLock::new("sound-streams", List { streams: Vec::new(), changes: 0 });
static NEXT_NUMBER: AtomicU64 = AtomicU64::new(1);
static NEXT_TURN: AtomicU64 = AtomicU64::new(1);

impl Stream {
    /// That of a program, or one of the system itself.
    fn new(process: Option<&Process>, sound: Sound) -> Self {
        Self {
            number: NEXT_NUMBER.fetch_add(1, Ordering::Relaxed),
            program: process.map_or(0, Process::id),
            name: String::from(process.map_or("DuffOS", Process::name)),
            sound: SpinLock::new("sound-stream", sound),
            level: AtomicU8::new(100),
            turn: AtomicU64::new(NEXT_TURN.fetch_add(1, Ordering::Relaxed)),
            is_closed: AtomicBool::new(false),
            writers: WaitList::new(),
            listeners: WaitList::new(),
        }
    }

    /// Puts frames into the queue, as many as there is room for, and says how many.
    pub fn write(&self, frames: &[duffos_audio::Frame]) -> usize {
        self.sound.lock().write(frames)
    }

    /// Room for somebody who has `wanted` frames: for as many of them as fit, but none
    /// if that is little, unless it `may_be_little`.
    pub fn room_for(&self, wanted: usize, may_be_little: bool) -> Option<usize> {
        let room = self.sound.lock().room();
        let least = if may_be_little { 1 } else { wanted.min(ENOUGH_ROOM) };
        (room >= least).then_some(room.min(wanted))
    }

    /// Whether there is room that a program is woken for. `None` once it has closed the stream.
    pub fn has_room(&self) -> Option<bool> {
        let room = self.sound.lock().room();
        (!self.is_closed.load(Ordering::Acquire)).then_some(room >= ENOUGH_ROOM)
    }

    pub fn pause(&self) {
        let mut sound = self.sound.lock();
        // If another thread of the program has closed it meanwhile, nobody could have it
        // go on again, and it would stay for ever.
        if !self.is_closed.load(Ordering::Acquire) {
            sound.pause();
        }
    }

    pub fn go_on(&self) {
        self.turn.store(NEXT_TURN.fetch_add(1, Ordering::Relaxed), Ordering::Relaxed);
        self.sound.lock().go_on();
    }

    pub fn throw_away(&self) {
        self.sound.lock().throw_away();
    }

    /// Nothing more comes for now.
    pub fn end(&self) {
        self.sound.lock().end();
    }

    /// Whether everything was heard.
    pub fn is_over(&self) -> bool {
        self.sound.lock().is_over(heard())
    }

    pub fn set_level(&self, percent: u8) {
        self.level.store(percent, Ordering::Relaxed);
        self.sound.lock().set_level(level::gain(percent));
    }

    pub fn level(&self) -> u8 {
        self.level.load(Ordering::Relaxed)
    }

    pub fn is_paused(&self) -> bool {
        self.sound.lock().is_paused()
    }

    /// How far it is.
    pub fn state(&self) -> duffos_abi::StreamState {
        let sound = self.sound.lock();
        duffos_abi::StreamState {
            played: sound.played(),
            missed: sound.missed(),
            queued: sound.queued() as u32,
            ahead: sound.ahead(heard()).min(sound.played()) as u32,
            level: self.level().into(),
            flags: if sound.is_paused() { duffos_abi::sound::PAUSED } else { 0 },
        }
    }

    /// Nobody writes any more. What waits is still played, or fades out at once.
    fn close(&self, is_played: bool) {
        let mut sound = self.sound.lock();
        if !is_played || sound.is_paused() {
            sound.throw_away();
        }
        sound.end();
        self.is_closed.store(true, Ordering::Release);
        drop(sound);
        // Another thread of the program may wait for room.
        self.writers.wake_all_soon();
    }

    /// Wakes those who wait for what is there now. For the engine, after every look.
    pub(super) fn tell(&self) {
        if self.writers.is_anybody_there() && self.sound.lock().room() >= ENOUGH_ROOM {
            self.writers.wake_all_soon();
        }
        if self.listeners.is_anybody_there() && self.is_over() {
            self.listeners.wake_all_soon();
        }
    }
}

/// Opens a stream for a program.
pub fn open(process: &Process) -> Result<u64, Error> {
    let stream = Arc::new(Stream::new(Some(process), Sound::new().ok_or(Error::NoMemory)?));
    let number = stream.number;
    put(stream, |others| {
        let own = others.iter().filter(|other| other.program == process.id()).count();
        own < MAX_STREAMS && others.len() < MOST_STREAMS
    })?;
    look_after().inspect_err(|_| forget(number))?;
    Ok(number)
}

/// Puts a stream into the list, if it may be beside those that are there.
fn put(stream: Arc<Stream>, may_be: impl FnOnce(&[Arc<Stream>]) -> bool) -> Result<(), Error> {
    let mut list = STREAMS.lock();
    if !may_be(&list.streams) {
        return Err(Error::TooManyOpen);
    }
    list.streams.try_reserve(1).map_err(|_| Error::NoMemory)?;
    list.streams.push(stream);
    list.changes += 1;
    Ok(())
}

/// Plays notes of the system itself, if nothing else is to be heard now. Nobody waits for
/// them, and they are missing if there is no room for one stream more.
pub fn play_notes(notes: &[Note]) {
    let is_quiet = !all().iter().any(|stream| stream.sound.lock().is_active());
    let Some(mut sound) = Sound::new().filter(|_| is_quiet) else {
        return;
    };
    let mut frames = Vec::new();
    tone::play(notes, &mut frames);
    sound.write(&frames);
    sound.end();
    let stream = Arc::new(Stream::new(None, sound));
    stream.is_closed.store(true, Ordering::Release);
    let number = stream.number;
    if put(stream, |others| others.len() < MOST_STREAMS).is_ok() && look_after().is_err() {
        forget(number);
    }
}

/// The stream of a program with this number, unless it has closed it.
pub fn find(process: &Process, number: u64) -> Result<Arc<Stream>, Error> {
    let list = STREAMS.lock();
    let is_meant = |stream: &&Arc<Stream>| {
        stream.number == number && stream.program == process.id() && !stream.is_closed.load(Ordering::Acquire)
    };
    let stream = list.streams.iter().find(is_meant).ok_or(Error::BadHandle)?;
    cpu::speculation_barrier();
    Ok(stream.clone())
}

/// Closes a stream. What waits in it is played.
pub fn close(process: &Process, number: u64) -> Result<(), Error> {
    find(process, number)?.close(true);
    look_after()
}

/// Closes what a program had open that has ended, and returns how many streams that
/// were. What it had closed itself before is played to its end, if the program `has_left`
/// by itself; if somebody ended it, its sound ends as well.
pub fn close_all(process: &Process, has_left: bool) -> usize {
    let own: Vec<Arc<Stream>> = all().into_iter().filter(|stream| stream.program == process.id()).collect();
    let mut open = 0;
    for stream in &own {
        let was_closed = stream.is_closed.load(Ordering::Acquire);
        open += usize::from(!was_closed);
        stream.close(was_closed && has_left);
    }
    // If there is no task any more, the system is shutting down, and nothing is heard.
    if !own.is_empty() && look_after().is_err() {
        own.iter().for_each(|stream| forget(stream.number));
    }
    open
}

/// All streams, for a list. Those that are closed and still play are among them.
pub fn all() -> Vec<Arc<Stream>> {
    STREAMS.lock().streams.clone()
}

/// The programs that have a sound open, stopped or not: first the one that has begun or
/// gone on last.
pub fn players() -> Vec<u32> {
    let mut streams = all();
    streams.retain(|stream| !stream.is_closed.load(Ordering::Acquire));
    streams.sort_unstable_by_key(|stream| core::cmp::Reverse(stream.turn.load(Ordering::Relaxed)));
    streams.iter().map(|stream| stream.program).collect()
}

pub(super) fn is_none_open() -> bool {
    STREAMS.lock().streams.is_empty()
}

/// Takes a stream out of the list.
fn forget(number: u64) {
    let mut list = STREAMS.lock();
    let gone = list.streams.iter().position(|stream| stream.number == number).map(|place| list.streams.remove(place));
    list.changes += 1;
    drop(list);
    // Its queue goes back with interrupts on.
    drop(gone);
}

/// The copy of the list that the engine works with.
pub(super) struct Copy {
    pub streams: Vec<Arc<Stream>>,
    changes: u64,
}

impl Copy {
    pub const fn new() -> Self {
        Self { streams: Vec::new(), changes: 0 }
    }

    /// Takes over what has changed.
    pub fn refresh(&mut self) {
        let list = STREAMS.lock();
        if list.changes == self.changes {
            return;
        }
        let (streams, changes) = (list.streams.clone(), list.changes);
        drop(list);
        (self.streams, self.changes) = (streams, changes);
    }

    /// Wakes whoever waits for something that is so by now, and takes the streams out
    /// of the list that are closed and were heard to their end.
    pub fn look_after(&mut self) {
        self.streams.retain(|stream| {
            stream.tell();
            let is_done = stream.is_closed.load(Ordering::Acquire) && stream.is_over();
            if is_done {
                forget(stream.number);
            }
            !is_done
        });
    }
}
