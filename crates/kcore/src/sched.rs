//! Which task runs next, and on which processor.
//!
//! Here is everything that the scheduler decides, for all processors together and
//! without touching one: the kernel says what has happened, and is told which task a
//! processor goes on with and which processors have to look for one. It carries that
//! out, and holds a lock around every call.
//!
//! # Levels
//!
//! A task has a [`Level`]. Whoever is of a higher one goes first, always: a program that
//! computes without a pause takes nothing from the desktop or from a driver, and
//! programs in the background only have what the others leave. Which level a program has
//! says [`Program`].
//!
//! Within a level the tasks take turns. A turn is some time of a processor, and not the
//! time until the clock ticks next:
//!
//! * Whoever has used up its turn goes to the end of the line, for a new one.
//! * Whoever waits for something in the middle of its turn, a disk for example, goes on
//!   with it as soon as that has happened, before the others of its level, and also
//!   takes the processor from one of them. If it had to stand in line with them, a
//!   program that reads a file beside three that compute would wait for all three after
//!   every piece. It gains no time by that: when its turn is used up, it stands in line.
//! * Whoever was interrupted goes on with what is left of its turn, before those who wait
//!   for a new one.
//! * Whoever has waited for something for as long as the others need for a turn each has
//!   missed nothing by beginning a new turn at once.
//!
//! # Nobody waits for ever
//!
//! Whoever has stood in line for [`Sched::set_times`]' patience, whatever its level, is
//! the next as soon as a processor changes hands, and has a whole turn that nobody
//! interrupts. After it the processor goes by the levels again for as long as a turn:
//! while a program in front computes, all others lose their patience at about the same
//! time, and the desktop is to wait for one of them and not for all.
//!
//! # Mutexes
//!
//! A task that waits for a mutex lends its level to the one that holds it, and so does
//! whoever lends to it. Otherwise the desktop could wait for a program in the background,
//! and that one for every program that computes. What is lent is worked out from who
//! waits for whom right now, so it is given back in the moment in which the mutex is.
//!
//! Who gets the mutex next: when it is let go of it is free, and the most urgent of those
//! who wait is woken. Somebody else can be faster, mostly the one that has just let go of
//! it and wants it again; if every one of them had to wait for the next in line to come
//! to its processor, all would go at the pace of the task switch. But whoever has missed it
//! [`MISSES`] times has it handed over the next time.
//!
//! # Processors
//!
//! All tasks stand in one line, whatever processor they ran on last. With one line for each
//! processor, a task of a high level could wait behind another one while a processor next
//! to it computes for the background. After every step the first in line are compared
//! with what the processors run, and those that have to look are named
//! ([`Sched::to_look`]): one that has nothing to do, or the one with the least urgent
//! task. Among several that wait for their next turn a processor prefers one that it
//! has run last, whose memory it may still have at hand.

mod program;
mod queues;
#[cfg(test)]
mod tests;

use core::cmp::Reverse;

use crate::holder::Holder;

pub use program::Program;
pub use queues::{Place, Queues};

/// How urgent a task is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Level {
    /// Work that nobody waits for. It has what the others leave.
    Background,
    /// Programs.
    Normal,
    /// The program whose window the user works in.
    Front,
    /// The desktop, the drivers, and the task that looks after the system.
    System,
    /// Sound, which is heard if it comes too late.
    Urgent,
}

impl Level {
    /// All of them, the least urgent first.
    pub const ALL: [Self; 5] = [Self::Background, Self::Normal, Self::Front, Self::System, Self::Urgent];

    /// The level with the number `number`.
    pub fn from_number(number: u64) -> Option<Self> {
        Self::ALL.get(usize::try_from(number).ok()?).copied()
    }
}

/// How often a task finds a mutex taken before it has it handed over.
pub const MISSES: u32 = 3;

/// Among so many of those who come next a processor looks for one that it ran last.
const NEAR: usize = 4;

/// Which processor does something, and when: the time on any clock that is the same for all
/// of them.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub cpu: usize,
    pub now: u64,
}

/// What a task is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Waiting for a processor.
    Ready,
    /// On a processor.
    Running,
    /// Waiting for [`Sched::wake`] or for its time to be up.
    Blocked,
    /// Waiting for [`Sched::release`] or for its time to be up, whoever wakes it.
    Held,
    /// Waiting for a mutex or for its time to be up, whoever wakes or releases it.
    Locked,
    /// Over, and still in the table.
    Finished,
}

/// What a task waits for in [`Sched::wait`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// [`Sched::wake`].
    Wake,
    /// [`Sched::release`].
    Release,
}

/// How soon a task that is woken needs a processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// At once, if it goes before what a processor runs.
    Now,
    /// As soon as one has nothing to do or looks for another reason, at the next tick at
    /// the latest. For something that is likely to come again and again within a moment.
    Soon,
}

/// A processor goes on with another task. `None` stands for its idle task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    /// The one that leaves.
    pub previous: Option<usize>,
    /// The one that takes over.
    pub next: Option<usize>,
}

/// What comes of [`Sched::wait_for`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Awaited {
    /// The mutex has become free, and the task has it.
    Taken,
    /// The task waits, and the processor goes on with what this says.
    Waits(Option<Change>),
}

/// Who goes before whom: the level, and in one level whoever goes on after a wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// A processor that has nothing to do.
    Idle,
    Of(Level, bool),
    /// The turn of somebody who has waited for too long.
    Untouchable,
}

#[derive(Clone, Copy)]
struct Task {
    state: State,
    /// Its own level.
    level: Level,
    /// The highest level of those who wait for a mutex that it holds.
    lent: Option<Level>,
    /// The processor it runs on, or ran on last.
    cpu: usize,
    /// It runs on that one only.
    pinned: bool,
    /// What is left of its turn. Less than nothing if it had the processor for longer.
    left: i64,
    /// While it runs: it goes on after a wait, or has waited for too long.
    woken: bool,
    untouchable: bool,
    /// While it stands in line: no processor was told, see [`Need::Soon`].
    soon: bool,
    /// When it began to wait for what it waits for.
    stopped_at: u64,
    /// The tick at which its wait ends.
    until: Option<u64>,
    /// A wake-up arrived while it was not waiting for one. Its next wait returns at once,
    /// so that a wake-up between "nothing to do" and the wait is not lost.
    wake_pending: bool,
    /// The same for a release.
    release_pending: bool,
    /// The mutex it waits for, and how often it has missed that.
    mutex: usize,
    misses: u32,
    /// The one that keeps the mutex from it: who holds it, or was woken to take it.
    behind: Option<usize>,
}

impl Task {
    const NONE: Self = Self {
        state: State::Finished,
        level: Level::Background,
        lent: None,
        cpu: 0,
        pinned: false,
        left: 0,
        woken: false,
        untouchable: false,
        soon: false,
        stopped_at: 0,
        until: None,
        wake_pending: false,
        release_pending: false,
        mutex: 0,
        misses: 0,
        behind: None,
    };

    /// The level it runs at.
    fn runs_at(&self) -> Level {
        self.lent.map_or(self.level, |lent| lent.max(self.level))
    }

    /// Where it stands in line after a wait: in front, if something of its turn is left.
    fn place(&self, need: Need) -> Place {
        match need {
            _ if self.left <= 0 => Place::New,
            Need::Now => Place::Woken,
            Need::Soon => Place::Begun,
        }
    }
}

#[derive(Clone, Copy)]
struct Cpu {
    /// The task it runs; `None` for its idle task.
    current: Option<usize>,
    /// Up to when what that one has used of its turn is in the books.
    charged: u64,
    /// Its turn was over at the last tick.
    over: bool,
    /// Up to when it goes by the levels alone, because it has just taken somebody who had
    /// waited for too long.
    strict_until: u64,
}

/// The books about all tasks and processors: room for `TASKS` and `CPUS` of them.
pub struct Sched<const TASKS: usize, const CPUS: usize> {
    queues: Queues<TASKS>,
    tasks: [Task; TASKS],
    /// The end of the slots that have ever had a task. The lowest free one is given out
    /// first, so whoever looks at all tasks need not go through a table that is mostly
    /// empty.
    end: usize,
    cpus: [Cpu; CPUS],
    /// The processors that take tasks, a bit for each.
    in_use: u64,
    /// Those that are to look for another task and have not yet, and those among them of
    /// which [`Self::to_look`] has told.
    looks: u64,
    told: u64,
    /// How long a turn is, and after how long in line a task has one in any case.
    turn: u64,
    patience: u64,
}

impl<const TASKS: usize, const CPUS: usize> Sched<TASKS, CPUS> {
    /// No tasks, and no processor in use.
    pub const fn new() -> Self {
        assert!(CPUS <= u64::BITS as usize);
        Self {
            queues: Queues::new(),
            tasks: [Task::NONE; TASKS],
            end: 0,
            cpus: [Cpu { current: None, charged: 0, over: false, strict_until: 0 }; CPUS],
            in_use: 0,
            looks: 0,
            told: 0,
            turn: 0,
            patience: 0,
        }
    }

    /// Says how long a turn is, and after how long in line a task has one whatever its
    /// level. Returns what the second was before.
    pub fn set_times(&mut self, turn: u64, patience: u64) -> u64 {
        self.turn = turn;
        core::mem::replace(&mut self.patience, patience)
    }

    // --- Processors ---------------------------------------------------------------

    /// The processor takes tasks from here on. It runs its idle task.
    pub fn begin(&mut self, at: At) {
        self.in_use |= 1 << at.cpu;
        self.looks |= 1 << at.cpu;
        self.cpus[at.cpu] = Cpu { current: None, charged: at.now, over: false, strict_until: 0 };
        self.settle(at);
    }

    /// The processor `cpu` takes no more tasks. The one it runs goes on elsewhere as soon as
    /// it looks, which it has to be told in another way than by [`Self::to_look`].
    pub fn withdraw(&mut self, at: At, cpu: usize) {
        self.in_use &= !(1 << cpu);
        self.has_looked(cpu);
        // It may have been told of somebody.
        self.settle(at);
    }

    /// Whether the processor `cpu` has to look for another task ([`Self::look`]).
    pub fn has_to_look(&self, cpu: usize) -> bool {
        self.looks & 1 << cpu != 0
    }

    /// The processors that have to look for another task, a bit for each. Each is named
    /// once.
    pub fn to_look(&mut self) -> u64 {
        let new = self.looks & !self.told;
        self.told |= new;
        new
    }

    // --- Tasks ----------------------------------------------------------------------

    /// The code that runs on the processor becomes the task in the slot `slot`, for this
    /// processor alone.
    pub fn adopt(&mut self, at: At, slot: usize, level: Level) {
        self.end = self.end.max(slot + 1);
        self.tasks[slot] =
            Task { state: State::Running, level, cpu: at.cpu, pinned: true, left: self.turn as i64, ..Task::NONE };
        self.cpus[at.cpu] = Cpu { current: Some(slot), charged: at.now, over: false, strict_until: 0 };
    }

    /// There is a new task in the slot `slot`, which was free. It runs on any processor, or
    /// on `only` alone.
    pub fn add(&mut self, at: At, slot: usize, level: Level, only: Option<usize>) {
        self.end = self.end.max(slot + 1);
        self.tasks[slot] = Task {
            state: State::Ready,
            level,
            cpu: only.unwrap_or(at.cpu),
            pinned: only.is_some(),
            left: self.turn as i64,
            ..Task::NONE
        };
        self.queues.push(slot, level, Place::New, at.now);
        self.settle(at);
    }

    /// What the task in the slot `slot` is doing.
    pub fn state(&self, slot: usize) -> State {
        self.tasks[slot].state
    }

    /// The level of the task in the slot `slot`, without what it is lent.
    pub fn level(&self, slot: usize) -> Level {
        self.tasks[slot].level
    }

    /// Gives the task in the slot `slot` another level.
    pub fn set_level(&mut self, at: At, slot: usize, level: Level) {
        let before = self.tasks[slot].runs_at();
        self.tasks[slot].level = level;
        self.follow_level(slot, before);
        self.settle(at);
    }

    // --- What the task on a processor does --------------------------------------------

    /// The clock has ticked for the processor. If the turn of its task is over, that one
    /// makes room when the processor looks, which it does after every tick.
    pub fn tick(&mut self, at: At) {
        self.charge(at);
        let cpu = &mut self.cpus[at.cpu];
        // To the nearest tick: a turn that ends in the middle of one would mostly end
        // half a tick too late otherwise.
        cpu.over = cpu.current.is_some_and(|slot| self.tasks[slot].left < self.turn as i64 / 2);
        self.looks |= self.in_use & 1 << at.cpu;
    }

    /// The processor looks whether it has to go on with another task. The present one
    /// makes room for a more urgent one at once, and for the others when its turn is over;
    /// but for nobody whom a processor takes that has nothing to do.
    pub fn look(&mut self, at: At) -> Option<Change> {
        self.has_looked(at.cpu);
        self.charge(at);
        let previous = self.cpus[at.cpu].current;
        if let Some(slot) = previous {
            let is_over = core::mem::take(&mut self.cpus[at.cpu].over) || self.tasks[slot].left <= 0;
            let is_used = self.in_use & 1 << at.cpu != 0;
            let first = self.first_that_is_left(at.cpu);
            if !is_used && self.tasks[slot].left > 0
                || !is_over && first.is_some_and(|rank| rank > self.rank_on(at.cpu))
            {
                let task = &mut self.tasks[slot];
                let place = if task.woken { Place::Woken } else { Place::Begun };
                task.state = State::Ready;
                self.queues.push(slot, task.runs_at(), place, at.now);
            } else if !is_used || is_over && first.is_some() {
                self.stand_in_line(at, slot, self.tasks[slot].runs_at());
            } else {
                if is_over {
                    self.begin_turn(slot);
                    let task = &mut self.tasks[slot];
                    (task.woken, task.untouchable) = (false, false);
                    self.settle(at);
                }
                return None;
            }
        }
        self.go_on(at, previous)
    }

    /// The task on the processor lets the others go first: those of its level, and if that is
    /// a higher one, also all others down to [`Level::Normal`]. A wake-up brings it back to
    /// its place, with what is left of its turn: only whoever has stood in line until it
    /// was the next has a new one. Otherwise a task that does this again and again, and is
    /// needed again each time, would never come to the end of its turn.
    pub fn yield_turn(&mut self, at: At) -> Option<Change> {
        self.has_looked(at.cpu);
        self.charge(at);
        let previous = self.cpus[at.cpu].current;
        if let Some(slot) = previous {
            self.stand_in_line(at, slot, self.tasks[slot].runs_at().min(Level::Normal));
        }
        self.go_on(at, previous)
    }

    /// The task on the processor waits for `what`, or until the tick `until`. If it has
    /// happened since the last time that it waited for it, it does not begin.
    pub fn wait(&mut self, at: At, what: Wait, until: Option<u64>) -> Option<Change> {
        let slot = self.cpus[at.cpu].current?;
        let task = &mut self.tasks[slot];
        let (pending, state) = match what {
            Wait::Wake => (&mut task.wake_pending, State::Blocked),
            Wait::Release => (&mut task.release_pending, State::Held),
        };
        if core::mem::take(pending) {
            return None;
        }
        self.stop(at, slot, state, until);
        self.go_on(at, Some(slot))
    }

    /// The task on the processor is over.
    pub fn finish(&mut self, at: At) -> Option<Change> {
        let slot = self.cpus[at.cpu].current?;
        self.stop(at, slot, State::Finished, None);
        self.go_on(at, Some(slot))
    }

    // --- What happens to a task that waits ----------------------------------------------

    /// Ends the wait for a wake-up of the task in the slot `slot`. If it does not wait for one,
    /// its next one does not begin.
    pub fn wake(&mut self, at: At, slot: usize, need: Need) {
        let task = &mut self.tasks[slot];
        match task.state {
            State::Finished => {}
            State::Blocked => self.make_ready(at, slot, need),
            State::Ready => {
                task.wake_pending = true;
                // It has let others go first, or nobody was told of it. Now it is needed.
                let level = task.runs_at();
                let has_let_others_go = self.queues.line_of(slot).is_some_and(|(stands_at, _)| stands_at < level);
                if has_let_others_go || task.soon && need == Need::Now {
                    task.soon = need == Need::Soon;
                    let place = task.place(need);
                    self.move_to(slot, level, place);
                    self.settle(at);
                }
            }
            State::Running | State::Held | State::Locked => task.wake_pending = true,
        }
    }

    /// Ends the wait for a release of the task in the slot `slot`. If it does not wait for one,
    /// its next one does not begin.
    pub fn release(&mut self, at: At, slot: usize) {
        match self.tasks[slot].state {
            State::Finished => {}
            State::Held => self.make_ready(at, slot, Need::Now),
            _ => self.tasks[slot].release_pending = true,
        }
    }

    /// Ends all waits whose time is up at the tick `tick`.
    pub fn end_waits(&mut self, at: At, tick: u64) {
        for slot in 0..self.end {
            let task = self.tasks[slot];
            if task.until.is_some_and(|until| until <= tick) {
                self.make_ready(at, slot, Need::Now);
                if let (State::Locked, Some(holder)) = (task.state, task.behind) {
                    self.reckon_lent(holder);
                    self.settle(at);
                }
            }
        }
    }

    /// The tick at which the first wait is over that has an end, if there is nothing to do up
    /// to then unless something happens: no processor runs a task or is to look for one, and
    /// nobody stands in line. A tick that never comes if no wait has an end. `None` if there is
    /// something to do.
    pub fn quiet_until(&self) -> Option<u64> {
        let rests = |cpu: usize| self.in_use & 1 << cpu == 0 || self.cpus[cpu].current.is_none();
        let is_quiet = self.looks == 0 && self.queues.is_empty() && (0..CPUS).all(rests);
        is_quiet.then(|| self.tasks[..self.end].iter().filter_map(|task| task.until).min().unwrap_or(u64::MAX))
    }

    // --- Mutexes ------------------------------------------------------------------------

    /// The task on the processor has found the mutex of `holder` taken, for the
    /// `misses`th time after the first, and waits for it, or until the tick `until`.
    /// When it runs again, it has the mutex, or tries again to take it.
    pub fn wait_for(&mut self, at: At, holder: &Holder, misses: u32, until: Option<u64>) -> Awaited {
        let Some(slot) = self.cpus[at.cpu].current else {
            return Awaited::Waits(None);
        };
        let Some(other) = holder.await_or_take(slot) else {
            return Awaited::Taken;
        };
        let since = if misses == 0 { at.now } else { self.tasks[slot].stopped_at };
        self.stop(at, slot, State::Locked, until);
        let task = &mut self.tasks[slot];
        task.stopped_at = since;
        task.misses = misses;
        task.mutex = holder.id();
        self.stand_behind(holder.id(), one_of::<TASKS>(Some(other)));
        let change = self.go_on(at, Some(slot));
        self.settle(at);
        Awaited::Waits(change)
    }

    /// The task in the slot `slot` does not want the mutex of `holder` any more, for which it
    /// has waited. Whoever waits behind it does not any more.
    pub fn give_up(&mut self, at: At, holder: &Holder, slot: usize) {
        if self.waiting_for(holder.id()).any(|other| self.tasks[other].behind == Some(slot)) {
            self.stand_behind(holder.id(), one_of::<TASKS>(holder.task()));
            self.settle(at);
        }
    }

    /// The mutex of `holder` is let go of by whoever holds it, after [`Holder::let_go`] has
    /// found out that there are tasks that wait. The most urgent one is woken.
    ///
    /// Without `hands_over` it is free in any case. That is for a moment after which those who
    /// wait may never run again: whoever got it then would keep it for good.
    pub fn let_go(&mut self, at: At, holder: &Holder, hands_over: bool) {
        let has_waited_long = |slot: usize| at.now.saturating_sub(self.tasks[slot].stopped_at) >= self.patience;
        let next = self.waiting_for(holder.id()).max_by_key(|&slot| {
            let task = &self.tasks[slot];
            let long = has_waited_long(slot);
            (long, if long { None } else { Some(task.runs_at()) }, Reverse(task.stopped_at))
        });
        let Some(next) = next else {
            // All have given up.
            holder.pass(None, false);
            return;
        };
        let is_its_turn = self.tasks[next].misses >= MISSES || has_waited_long(next);
        // Mostly the one that lets go of it. But somebody can have been faster than the one
        // that was woken the last time, behind whom they still wait.
        let previous = self.tasks[next].behind;
        self.put_in_line(at, next, Need::Soon);
        let others = self.waiting_for(holder.id()).next().is_some();
        holder.pass((hands_over && is_its_turn).then_some(next), others);
        self.stand_behind(holder.id(), Some(next));
        if let Some(previous) = previous {
            self.reckon_lent(previous);
        }
        self.settle(at);
    }

    /// Those who wait for the mutex `mutex`.
    fn waiting_for(&self, mutex: usize) -> impl Iterator<Item = usize> {
        (0..self.end).filter(move |&slot| self.tasks[slot].state == State::Locked && self.tasks[slot].mutex == mutex)
    }

    /// Everybody who waits for the mutex `mutex` does so behind `behind` from here on, and
    /// lends to that one.
    fn stand_behind(&mut self, mutex: usize, behind: Option<usize>) {
        for slot in 0..self.end {
            let task = &mut self.tasks[slot];
            if task.state != State::Locked || task.mutex != mutex {
                continue;
            }
            let before = core::mem::replace(&mut task.behind, behind);
            if let Some(before) = before.filter(|_| before != behind) {
                self.reckon_lent(before);
            }
        }
        if let Some(behind) = behind {
            self.reckon_lent(behind);
        }
    }

    /// Works out what the task in the slot `slot` is lent, and what follows from that for
    /// those that it waits for itself.
    fn reckon_lent(&mut self, slot: usize) {
        let lent = (0..self.end)
            .map(|other| &self.tasks[other])
            .filter(|task| task.state == State::Locked && task.behind == Some(slot))
            .map(Task::runs_at)
            .max();
        let before = self.tasks[slot].runs_at();
        self.tasks[slot].lent = lent;
        self.follow_level(slot, before);
    }

    /// The task in the slot `slot` ran at the level `before`, and may run at another one now.
    fn follow_level(&mut self, slot: usize, before: Level) {
        let task = self.tasks[slot];
        let level = task.runs_at();
        if level == before {
            return;
        }
        match task.state {
            State::Ready => {
                let Some((stands_at, place)) = self.queues.line_of(slot) else {
                    return;
                };
                // One that has let others go first does so no longer if it is needed more.
                self.move_to(slot, if level > before { level } else { stands_at.min(level) }, place);
            }
            // It may have to make room.
            State::Running if level < before => self.looks |= self.in_use & 1 << task.cpu,
            State::Locked => {
                if let Some(behind) = task.behind {
                    self.reckon_lent(behind);
                }
            }
            _ => {}
        }
    }

    // --- The parts ------------------------------------------------------------------------

    /// The processor is looking for a task this very moment.
    fn has_looked(&mut self, cpu: usize) {
        self.looks &= !(1 << cpu);
        self.told &= !(1 << cpu);
    }

    /// Takes the time since it was last asked off the turn of the task that runs.
    fn charge(&mut self, at: At) {
        let cpu = &mut self.cpus[at.cpu];
        let ran = at.now.saturating_sub(core::mem::replace(&mut cpu.charged, at.now));
        if let Some(slot) = cpu.current {
            let task = &mut self.tasks[slot];
            task.left = task.left.saturating_sub_unsigned(ran);
        }
    }

    /// Begins a new turn for the task in the slot `slot`. What it had too much of in the last
    /// one is taken off.
    fn begin_turn(&mut self, slot: usize) {
        let turn = self.turn as i64;
        let task = &mut self.tasks[slot];
        task.left = task.left.max(-turn).saturating_add(turn).clamp(1, turn.max(1));
    }

    /// The task on the processor goes to the end of the line of `level`, for a new turn.
    fn stand_in_line(&mut self, at: At, slot: usize, level: Level) {
        self.tasks[slot].state = State::Ready;
        self.queues.push(slot, level, Place::New, at.now);
    }

    /// The task on the processor waits, or is over.
    fn stop(&mut self, at: At, slot: usize, state: State, until: Option<u64>) {
        self.has_looked(at.cpu);
        self.charge(at);
        let task = &mut self.tasks[slot];
        task.state = state;
        task.until = until;
        task.stopped_at = at.now;
    }

    /// The task in the slot `slot` has waited, and needs a processor.
    fn make_ready(&mut self, at: At, slot: usize, need: Need) {
        self.put_in_line(at, slot, need);
        self.tasks[slot].soon = need == Need::Soon;
        self.settle(at);
    }

    /// The task in the slot `slot` has waited, and stands in line.
    fn put_in_line(&mut self, at: At, slot: usize, need: Need) {
        // About how long it takes until all who stand in line now have had a turn, and
        // those who run as well.
        let level = self.tasks[slot].runs_at();
        let processors = (self.in_use.count_ones() as usize).max(1);
        let round = self.turn.saturating_mul((self.queues.count(level) / processors + 1) as u64);
        let task = &mut self.tasks[slot];
        task.state = State::Ready;
        task.until = None;
        task.soon = false;
        task.behind = None;
        if at.now.saturating_sub(task.stopped_at) >= round {
            task.left = self.turn as i64;
        }
        self.queues.push(slot, level, task.place(need), at.now);
    }

    /// The task in the slot `slot` stands in another line from here on. How long it has
    /// waited counts there as well.
    fn move_to(&mut self, slot: usize, level: Level, place: Place) {
        let since = self.queues.since(slot);
        self.queues.remove(slot);
        self.queues.push(slot, level, place, since);
    }

    /// The processor goes on with the first in line, after `previous`, which has left or
    /// stands in line itself.
    fn go_on(&mut self, at: At, previous: Option<usize>) -> Option<Change> {
        let next = self.take_next(at, previous);
        let cpu = &mut self.cpus[at.cpu];
        cpu.current = next;
        cpu.over = false;
        self.settle(at);
        (next != previous).then_some(Change { previous, next })
    }

    /// Takes the one that comes next out of the line, for the processor. `previous` is the one
    /// that it has run up to now.
    fn take_next(&mut self, at: At, previous: Option<usize>) -> Option<usize> {
        if self.in_use & 1 << at.cpu == 0 {
            return None;
        }
        let waited = |slot: usize| at.now.saturating_sub(self.queues.since(slot));
        let fits = |slot: usize| self.fits(slot, at.cpu);
        let too_long = if at.now < self.cpus[at.cpu].strict_until {
            None
        } else {
            self.queues.oldest(fits).filter(|&slot| waited(slot) >= self.patience)
        };
        let (slot, place) = match too_long {
            Some(slot) => (slot, Place::New),
            None => {
                let (_, first) = self.first(at.cpu)?;
                let (level, place) = self.queues.line_of(first)?;
                // One whose memory is at hand, unless the first one has been passed over for
                // long enough. Not the one that has just had its turn.
                let is_near = |slot: usize| self.tasks[slot].cpu == at.cpu && Some(slot) != previous;
                let near = if waited(first) < self.turn.saturating_mul(2) {
                    self.queues.line(level, place).filter(|&slot| fits(slot)).take(NEAR).find(|&slot| is_near(slot))
                } else {
                    None
                };
                (near.unwrap_or(first), place)
            }
        };
        self.queues.remove(slot);
        if place == Place::New {
            self.begin_turn(slot);
        }
        let turn = self.turn as i64;
        let task = &mut self.tasks[slot];
        task.state = State::Running;
        task.cpu = at.cpu;
        task.soon = false;
        task.woken = place == Place::Woken;
        task.untouchable = too_long.is_some();
        if task.untouchable {
            task.left = turn;
            // Its turn, and one for the levels.
            self.cpus[at.cpu].strict_until = at.now.saturating_add(self.turn.saturating_mul(2));
        }
        Some(slot)
    }

    /// Whether the processor `cpu` may run the task in the slot `slot`.
    fn fits(&self, slot: usize, cpu: usize) -> bool {
        !self.tasks[slot].pinned || self.tasks[slot].cpu == cpu
    }

    /// The first in line for the processor `cpu`, and its rank.
    fn first(&self, cpu: usize) -> Option<(Rank, usize)> {
        let slot = self.queues.all().find(|&slot| self.fits(slot, cpu))?;
        Some((self.rank_in_line(slot), slot))
    }

    /// The rank of the first in line for the processor `cpu`, without those whom other
    /// processors take that have nothing to do and have been told so.
    fn first_that_is_left(&self, cpu: usize) -> Option<Rank> {
        let mut free = numbers(self.in_use & self.looks & !(1 << cpu))
            .filter(|&other| self.cpus[other].current.is_none())
            .fold(0u64, |set, other| set | 1 << other);
        for slot in self.queues.all() {
            if let Some(other) = numbers(free).find(|&other| self.fits(slot, other)) {
                free &= !(1 << other);
            } else if self.fits(slot, cpu) {
                return Some(self.rank_in_line(slot));
            }
        }
        None
    }

    /// The rank of a task that stands in line.
    fn rank_in_line(&self, slot: usize) -> Rank {
        self.queues.line_of(slot).map_or(Rank::Idle, |(level, place)| Rank::Of(level, place == Place::Woken))
    }

    /// The rank of what the processor `cpu` runs.
    fn rank_on(&self, cpu: usize) -> Rank {
        match self.cpus[cpu].current.map(|slot| &self.tasks[slot]) {
            None => Rank::Idle,
            Some(task) if task.untouchable => Rank::Untouchable,
            Some(task) => Rank::Of(task.runs_at(), task.woken),
        }
    }

    /// Finds a processor for everybody who stands in line and goes before what one of them runs,
    /// and notes that it has to look. Those that have to look already are reckoned with.
    fn settle(&mut self, at: At) {
        if self.queues.is_empty() {
            return;
        }
        let mut busy_with_one = 0;
        let mut looks = self.looks;
        for slot in self.queues.all() {
            let task = &self.tasks[slot];
            let rank = self.rank_in_line(slot);
            let mut found: Option<((bool, bool, Rank), usize)> = None;
            // First the one it ran on last, then this one, which needs no interrupt, and
            // then any.
            let set = self.in_use & !busy_with_one;
            let first = [task.cpu, at.cpu].into_iter().filter(|cpu| set & 1 << cpu != 0);
            for cpu in first.chain(numbers(set)).filter(|&cpu| self.fits(slot, cpu)) {
                let runs = self.rank_on(cpu);
                let is_told = looks & 1 << cpu != 0;
                if runs >= rank || task.soon && runs != Rank::Idle && !is_told {
                    continue;
                }
                // Best one that has nothing to do: nobody has to make room there, and to move
                // the one that would have to costs more than to wake a processor. Then one that
                // looks anyway, then the one with the least urgent task.
                let cost = (runs != Rank::Idle, !is_told, runs);
                if found.is_none_or(|(least, _)| cost < least) {
                    found = Some((cost, cpu));
                }
            }
            match found {
                Some((_, cpu)) => {
                    busy_with_one |= 1 << cpu;
                    looks |= 1 << cpu;
                }
                // Those behind it do not go before anybody either, but for one that this one
                // was not allowed to run on, or did not need to.
                None if !task.pinned && !task.soon => break,
                None => {}
            }
        }
        self.looks = looks;
    }

    /// Looks through the books for something that cannot be, and says what it is. For
    /// tests.
    pub fn mistake(&self) -> Option<&'static str> {
        if self.tasks[self.end..].iter().any(|task| task.state != State::Finished) {
            return Some("there is a task where nobody looks for one");
        }
        for slot in 0..self.end {
            let task = &self.tasks[slot];
            let runs = (0..CPUS).filter(|&cpu| self.cpus[cpu].current == Some(slot)).count();
            if runs != usize::from(task.state == State::Running) {
                return Some("a task runs that should not, or not where it should");
            }
            if (task.state == State::Ready) != self.queues.line_of(slot).is_some() {
                return Some("a task stands in line that should not, or the other way round");
            }
            let lent = (0..self.end)
                .map(|other| &self.tasks[other])
                .filter(|other| other.state == State::Locked && other.behind == Some(slot))
                .map(Task::runs_at)
                .max();
            if task.lent != lent {
                return Some("a task has a level that nobody lends it");
            }
        }
        for cpu in numbers(self.in_use & !self.looks) {
            let runs = self.rank_on(cpu);
            let passed_over = self.queues.all().any(|slot| {
                self.fits(slot, cpu)
                    && self.rank_in_line(slot) > runs
                    && (runs == Rank::Idle || !self.tasks[slot].soon)
                    && !self.has_another(slot, cpu)
            });
            if passed_over {
                return Some("a task waits for a processor that has less urgent things to do and does not know");
            }
        }
        None
    }

    /// Whether a processor other than `cpu` is about to look, which can take the task in the slot
    /// `slot`.
    fn has_another(&self, slot: usize, cpu: usize) -> bool {
        numbers(self.in_use & self.looks)
            .any(|other| other != cpu && self.fits(slot, other) && self.rank_on(other) < self.rank_in_line(slot))
    }
}

/// The task in the slot `slot`, if it is one of the `TASKS` that this knows. The holder of
/// a mutex can also be an interrupt handler that has come while a processor had nothing to
/// do. It lets go of it in a moment and needs no level for that.
fn one_of<const TASKS: usize>(slot: Option<usize>) -> Option<usize> {
    slot.filter(|&slot| slot < TASKS)
}

/// The numbers of the bits that are set, the lowest first.
fn numbers(mut set: u64) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let number = (set != 0).then(|| set.trailing_zeros() as usize)?;
        set &= set - 1;
        Some(number)
    })
}

impl<const TASKS: usize, const CPUS: usize> Default for Sched<TASKS, CPUS> {
    fn default() -> Self {
        Self::new()
    }
}
