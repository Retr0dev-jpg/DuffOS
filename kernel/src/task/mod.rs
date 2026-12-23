//! Kernel tasks and the scheduler.
//!
//! A task is a thread of the kernel with a stack of its own. The code that
//! boots the system becomes the first task; the desktop and each of its
//! programs run in tasks of their own, so that a program that is busy (or
//! waiting for the disk) does not stop the others.
//!
//! A program outside the kernel is a task as well: one that owns an address
//! space and spends its time in ring 3. Whenever it enters the kernel, by a
//! system call or because an interrupt arrives, the CPU changes to the
//! task's kernel stack, and from there on it is a task like any other. So
//! the switch below serves both kinds; all it does for programs is to load
//! the address space of the task that takes over and to tell the CPU where
//! that task's kernel stack is.
//!
//! The other tasks have no address space of their own and need none: every
//! one maps the kernel alike, so they run in the one they find. A change of
//! address space makes the CPU forget how all memory is mapped, and this way
//! that happens only when a program takes over from another program, not
//! each time the kernel does something in between or the CPU has a rest.
//!
//! Scheduling is round robin: every timer tick, and whenever an interrupt
//! wakes a task up, the next task that is ready gets the CPU. A task that
//! has nothing to do calls [`wait`] and is not considered again until
//! [`wake`] is called for it. When no task is ready, the idle task halts the
//! CPU until the next interrupt. Each processor has an idle task of its own.
//! Those have places of their own in the table, after all others.
//!
//! A driver that waits for its device uses [`hold`] and [`release`] instead, by
//! way of [`crate::sync::Signal`]: it does so inside a task that others wake up
//! for reasons of their own, and that has to hear of them afterwards.
//!
//! The tasks are kept in one table for all processors, behind a lock that
//! masks interrupts, and a task switch always happens with interrupts
//! masked. Which task a processor runs, and which one it runs when there is
//! nothing to do, stands in the record of that processor
//! ([`crate::arch::percpu`]). The rules that two of them need:
//!
//! * What becomes of the task that gives up its processor, and which one comes
//!   after it, is decided with the lock held once. If it were let go of in
//!   between, somebody could wake the task up and another processor choose it,
//!   and then this one would have a say in what is no longer its business.
//! * A task that can run is not always one whose stack is free: the processor
//!   that has just decided to leave it still stands on it. So a processor
//!   waits until that one has gone, which the switch itself says
//!   ([`switch::Context`]).
//!
//! All tasks that can run stand in one line for all processors. A task that
//! becomes ready is offered to one that has nothing to do, first of all to the
//! one it ran on last, whose caches may still have what it needs
//! ([`Scheduler::offer`]). If all are busy, the one that made it ready changes to
//! the next task in line. A few tasks are tied to a processor: the idle tasks, and
//! the one that boots the system and turns the computer off, because firmware
//! expects to be asked from the first processor.
//!
//! The kernel is built without floating-point or vector instructions, so the
//! registers that the calling convention makes the callee preserve are the
//! whole state of a task that is not a program. Programs may have numbers in
//! the others, too, and those change hands at the same moment
//! ([`crate::arch::fpu`]).
//!
//! The switch itself is in `switch.rs`, what proves at boot that it works in
//! `selftest.rs`.

mod selftest;
mod switch;

use alloc::boxed::Box;
use core::fmt;
use core::sync::atomic::{AtomicUsize, Ordering};

use duffos_lang::{Plain, Say, Speaker, say};

use crate::arch::cpu::{self, IrqGuard};
use crate::arch::fpu::Area;
use crate::arch::percpu::{self, MAX_CPUS, PerCpu};
use crate::arch::smp;
use crate::mm::paging::MapError;
use crate::mm::stacks::{self, KernelStack};
use crate::mm::tlb::SpaceId;
use crate::sync::{self, SpinLock};
use crate::time;
use crate::util::FixedString;

pub use selftest::self_test;
use switch::{CONTEXTS, Switch, switch_to, task_start};

/// Most tasks that can exist at the same time, without the idle tasks.
pub const MAX_TASKS: usize = 24;
/// Places in the table: those tasks, and after them the idle task of every
/// processor, in the order of their numbers.
pub const TASK_SLOTS: usize = MAX_TASKS + MAX_CPUS;
/// Size of a task stack in pages (128 KiB).
pub const STACK_PAGES: usize = 32;

/// Names a task. The number is the task's slot in the scheduler's table; a
/// slot is used again after its task has ended and been joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskId(usize);

impl TaskId {
    /// The task that booted the system.
    pub const KERNEL: TaskId = TaskId(0);

    /// The task's slot in the scheduler's table.
    pub const fn index(self) -> usize {
        self.0
    }

    /// The task in the given slot of the scheduler's table.
    pub const fn from_index(index: usize) -> Self {
        Self(index)
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// Waiting for its turn.
    Ready,
    /// On a CPU.
    Running,
    /// Waiting for [`wake`] or for its timeout.
    Blocked,
    /// Waiting for [`release`] or for its timeout, whoever wakes it.
    Held,
    /// Returned from its entry function; waiting for [`join`].
    Finished,
}

/// What a task runs.
type Entry = Box<dyn FnOnce() + Send + 'static>;

/// The name of a task, as the Task Manager and the panic screen show it.
pub type TaskName = FixedString<32>;

/// Where a program starts: what the CPU is given when the task leaves the
/// kernel for the first time.
#[derive(Clone, Copy, Debug)]
pub struct UserEntry {
    /// Address of the first instruction.
    pub rip: u64,
    /// The stack pointer.
    pub rsp: u64,
    /// What the program finds in its first argument register.
    pub argument: u64,
}

struct Task {
    name: TaskName,
    state: State,
    /// The processor it runs on, or ran on last.
    cpu: usize,
    /// It runs on that one only.
    pinned: bool,
    /// `None` for the boot task, which keeps the stack it booted on.
    stack: Option<KernelStack>,
    /// Taken by the task when it runs for the first time.
    entry: Option<Entry>,
    /// The address space of a program; `None` for all other tasks, which run
    /// with the one they find loaded.
    space: Option<SpaceId>,
    /// For a program: where its vector registers are while it does not run.
    registers: Option<Area>,
    /// For a program: where it starts in ring 3 once `entry` has returned.
    user: Option<UserEntry>,
    /// A wake-up arrived while the task was not waiting. Its next wait
    /// returns at once, so a wake-up between "nothing to do" and "wait" is
    /// not lost.
    wake_pending: bool,
    /// The same for a [`release`] that arrived while the task was not held.
    release_pending: bool,
    /// The tick at which a wait with a timeout ends.
    wake_at: Option<u64>,
    /// How long the task has had the CPU, in cycles of the time-stamp
    /// counter, up to the last time it was switched away from.
    cpu_time: u64,
}

impl Task {
    /// The end of a wait in the state `waiting` came while the task did not wait
    /// like that.
    fn expect(&mut self, waiting: State) {
        match self.state {
            State::Finished => {}
            _ if waiting == State::Held => self.release_pending = true,
            _ => self.wake_pending = true,
        }
    }

    fn new(name: &str, state: State) -> Self {
        Self {
            name: TaskName::from(name),
            state,
            cpu: 0,
            pinned: false,
            stack: None,
            entry: None,
            space: None,
            registers: None,
            user: None,
            wake_pending: false,
            release_pending: false,
            wake_at: None,
            cpu_time: 0,
        }
    }
}

struct Scheduler {
    /// The first [`MAX_TASKS`] stand in line. The idle tasks behind them only have
    /// their books here.
    tasks: [Option<Box<Task>>; TASK_SLOTS],
    /// The slot of the task whose turn began last, on whichever processor. The
    /// search for the next one goes on behind it.
    turn: usize,
}

static SCHEDULER: SpinLock<Scheduler> = SpinLock::new(
    "scheduler",
    Scheduler {
        tasks: [const { None }; TASK_SLOTS],
        turn: 0,
    },
);

/// Counts all task switches.
static SWITCHES: AtomicUsize = AtomicUsize::new(0);

/// Why a task could not be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskError {
    /// All [`MAX_TASKS`] slots are taken.
    TooManyTasks,
    /// No memory for the stack.
    Stack(MapError),
    /// No memory for the vector registers of a program.
    Registers,
}

impl Say for TaskError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            TaskError::TooManyTasks => say!(to, "all {most} task slots are in use", most = Plain(MAX_TASKS)),
            TaskError::Stack(error) => say!(to, "no stack ({error})", error = error),
            TaskError::Registers => say!(to, "no memory for its vector registers"),
        }
    }
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl Scheduler {
    /// The task that the processor `cpu` runs.
    fn current_task(&mut self, cpu: &PerCpu) -> Option<&mut Task> {
        self.tasks[cpu.current.load(Ordering::Relaxed)].as_deref_mut()
    }

    /// Puts a task into a free slot. `rsp` is the stack pointer the first
    /// switch to it takes over.
    fn add(&mut self, task: Box<Task>, rsp: u64) -> Result<usize, Box<Task>> {
        match self.tasks[..MAX_TASKS].iter().position(Option::is_none) {
            Some(slot) => {
                self.put(slot, task, rsp);
                Ok(slot)
            }
            None => Err(task),
        }
    }

    /// Puts a task into the slot `slot`, which is free.
    fn put(&mut self, slot: usize, task: Box<Task>, rsp: u64) {
        let kernel_stack = task.stack.map_or(0, |stack| stack.top);
        CONTEXTS[slot].prepare(rsp, kernel_stack, task.space, task.registers.as_ref());
        self.tasks[slot] = Some(task);
    }

    /// The next task in line for the processor `number`, on which the one in the
    /// slot `current` runs.
    fn next_in_line(&self, number: usize, current: usize) -> Option<usize> {
        (1..=MAX_TASKS)
            .map(|offset| (self.turn + offset) % MAX_TASKS)
            .filter(|&slot| slot != current)
            .find(|&slot| {
                self.tasks[slot]
                    .as_deref()
                    .is_some_and(|task| task.state == State::Ready && (!task.pinned || task.cpu == number))
            })
    }

    /// Decides which task the processor `cpu`, which is the one that asks,
    /// runs next. If it is another one than now, returns what the switch to it
    /// needs. What becomes of the task that runs now has been written into its
    /// state before, under the same hold of the lock.
    fn choose(&mut self, cpu: &PerCpu) -> Option<Switch> {
        cpu.reschedule.store(false, Ordering::Relaxed);
        let number = percpu::index();
        let current = cpu.current.load(Ordering::Relaxed);
        let idle = cpu.idle.load(Ordering::Relaxed).checked_sub(1)?;
        // The current one goes on if nobody else is in line. The idle task only
        // runs if nothing else can, or if the processor is to halt.
        let goes_on = self.tasks[current].as_deref().is_some_and(|task| task.state == State::Running);
        let next = if cpu.state() == percpu::State::Parking {
            idle
        } else {
            match self.next_in_line(number, current) {
                Some(next) => next,
                None if goes_on => current,
                None => idle,
            }
        };
        if next < MAX_TASKS {
            self.turn = next;
        }
        if next == current {
            return None;
        }

        let now = time::stamp();
        let ran = now.saturating_sub(cpu.switched_at.load(Ordering::Relaxed));
        cpu.switched_at.store(now, Ordering::Relaxed);
        let previous = self.tasks[current].as_deref_mut()?;
        previous.cpu_time = previous.cpu_time.wrapping_add(ran);
        if goes_on {
            previous.state = State::Ready;
        }
        let has_to_wait_here = previous.pinned;
        let task = self.tasks[next].as_deref_mut()?;
        task.state = State::Running;
        task.cpu = number;
        cpu.current.store(next, Ordering::Relaxed);
        SWITCHES.fetch_add(1, Ordering::Relaxed);
        // The one that had to make room may have a place elsewhere.
        let told = if goes_on && !has_to_wait_here {
            self.free_processor(current).and_then(have_it_choose)
        } else {
            None
        };
        Some(Switch { previous: current, next, told })
    }

    /// A processor that has nothing to do, for the task in the slot `slot`: best the
    /// one it ran on last, then this one, then any.
    fn free_processor(&self, slot: usize) -> Option<usize> {
        let last = self.tasks[slot].as_deref()?.cpu;
        let set = percpu::running_set();
        [last, percpu::index()]
            .into_iter()
            .chain(0..MAX_CPUS)
            .find(|&number| set & 1 << number != 0 && percpu::of(number).is_free())
    }

    /// Finds a processor for the task in the slot `slot`, which has become ready,
    /// and has it look for a task: one that has nothing to do, or else this one.
    /// Returns the processor that has to be told with an interrupt, if there is one:
    /// the caller does it once it has let go of the lock ([`smp::have_it_look`]).
    fn offer(&self, slot: usize) -> Option<usize> {
        let task = self.tasks[slot].as_deref()?;
        let number = if task.pinned {
            task.cpu
        } else {
            self.free_processor(slot).unwrap_or(percpu::index())
        };
        have_it_choose(number)
    }

    /// The task in the slot `slot` has waited, and is ready from here on. Returns
    /// what [`Self::offer`] does.
    fn make_ready(&mut self, slot: usize) -> Option<usize> {
        let task = self.tasks[slot].as_deref_mut()?;
        task.state = State::Ready;
        task.wake_at = None;
        self.offer(slot)
    }
}

/// The processor `number` is to choose a task as soon as it can. Returns it if it is
/// another one than this, which has to be told.
fn have_it_choose(number: usize) -> Option<usize> {
    percpu::of(number).reschedule.store(true, Ordering::Relaxed);
    (number != percpu::index()).then_some(number)
}

/// Gives the CPU to the next task that can run, if there is one.
fn reschedule() {
    let _irq = IrqGuard::new();
    let switch = SCHEDULER.lock().choose(percpu::this());
    switch_to(switch);
}

fn idle() -> ! {
    loop {
        // An interrupt that makes a task ready switches to it on its way out.
        // From the look on interrupts are masked until the CPU halts, so
        // that none can ask for another task in between and be slept through.
        cpu::disable_interrupts();
        let cpu = percpu::this();
        if cpu.state() == percpu::State::Parking {
            leave_processor(cpu);
            smp::park();
        }
        if cpu.reschedule.load(Ordering::Relaxed) {
            reschedule();
        } else {
            // SAFETY: the scheduler runs, so the interrupt tables are in
            // place, and the idle task holds no lock.
            unsafe { cpu::wait_for_interrupt() };
        }
    }
}

/// The idle task of the processor `cpu`, which is this one, stops. How long it has
/// had nothing to do goes into the books, as with a switch.
fn leave_processor(cpu: &PerCpu) {
    let mut scheduler = SCHEDULER.lock();
    let now = time::stamp();
    let ran = now.saturating_sub(cpu.switched_at.swap(now, Ordering::Relaxed));
    if let Some(task) = scheduler.current_task(cpu) {
        task.cpu_time = task.cpu_time.wrapping_add(ran);
    }
}

/// Turns the running code into the first task and creates the idle task of the
/// first processor. Must be called once, with interrupts and the system timer
/// already running.
pub fn init() -> Result<(), TaskError> {
    let mut kernel = Box::new(Task::new("kernel", State::Running));
    kernel.pinned = true;
    let (mut idle, frame) = prepare("idle", None, None, Box::new(|| { idle(); }))?;
    idle.pinned = true;
    let mut scheduler = SCHEDULER.lock();
    scheduler.tasks[TaskId::KERNEL.0] = Some(kernel);
    CONTEXTS[TaskId::KERNEL.0].adopt();
    scheduler.put(MAX_TASKS, idle, frame);
    let cpu = percpu::this();
    cpu.set_state(percpu::State::Running);
    cpu.current.store(TaskId::KERNEL.0, Ordering::Relaxed);
    cpu.switched_at.store(time::stamp(), Ordering::Relaxed);
    // From here on there is somebody to give the CPU to.
    cpu.idle.store(MAX_TASKS + 1, Ordering::Relaxed);
    Ok(())
}

/// Writes the books for the idle task of a processor that is about to start for
/// the first time. It begins as that task, on the stack `stack`.
pub fn add_idle_task(number: usize, stack: KernelStack) {
    let slot = MAX_TASKS + number;
    let mut task = Box::new(Task::new("idle", State::Running));
    task.cpu = number;
    task.pinned = true;
    task.stack = Some(stack);
    let mut scheduler = SCHEDULER.lock();
    // The stack pointer comes with the first switch away from it.
    scheduler.put(slot, task, 0);
    CONTEXTS[slot].adopt();
    let cpu = percpu::of(number);
    cpu.current.store(slot, Ordering::Relaxed);
    cpu.idle.store(slot + 1, Ordering::Relaxed);
}

/// The code of a processor that has just started becomes its idle task, on the stack
/// that it is on. Interrupts must be masked.
pub fn run_idle_task() -> ! {
    let cpu = percpu::this();
    cpu.switched_at.store(time::stamp(), Ordering::Relaxed);
    // There may be somebody in line already.
    cpu.reschedule.store(true, Ordering::Relaxed);
    idle()
}

/// Creates a task that runs `entry` and makes it ready.
pub fn spawn(name: &str, entry: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    create(name, None, None, Box::new(entry))
}

/// Creates a task like [`spawn`] that runs on the processor with the number
/// `number` alone, which must be one of those that run.
pub fn spawn_on(number: usize, name: &str, entry: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    let (mut task, frame) = prepare(name, None, None, Box::new(entry))?;
    task.cpu = number;
    task.pinned = true;
    enter(task, frame)
}

/// Creates the task of a program. It runs with the address space `space`:
/// first `setup`, in the kernel, and when that has returned, the program
/// itself, from `user` on, in ring 3.
///
/// The address space must stay alive until the task has been joined.
pub fn spawn_program(
    name: &str,
    space: SpaceId,
    user: UserEntry,
    setup: impl FnOnce() + Send + 'static,
) -> Result<TaskId, TaskError> {
    create(name, Some(space), Some(user), Box::new(setup))
}

fn create(name: &str, space: Option<SpaceId>, user: Option<UserEntry>, entry: Entry) -> Result<TaskId, TaskError> {
    let (task, frame) = prepare(name, space, user, entry)?;
    enter(task, frame)
}

/// Puts a task that was made by [`prepare`] into the table, where it stands in line
/// from then on.
fn enter(task: Box<Task>, frame: u64) -> Result<TaskId, TaskError> {
    let _irq = IrqGuard::new();
    let (added, told) = {
        let mut scheduler = SCHEDULER.lock();
        let added = scheduler.add(task, frame);
        let told = added.as_ref().ok().and_then(|&slot| scheduler.offer(slot));
        (added, told)
    };
    match added {
        Ok(slot) => {
            told.into_iter().for_each(smp::have_it_look);
            Ok(TaskId(slot))
        }
        Err(task) => {
            // Dropped outside of the scheduler lock.
            let stack = task.stack;
            drop(task);
            if let Some(stack) = stack {
                stack.free();
            }
            Err(TaskError::TooManyTasks)
        }
    }
}

/// Makes a task that is ready and in no slot yet. Returns it and the stack pointer
/// that the first switch to it takes over.
fn prepare(name: &str, space: Option<SpaceId>, user: Option<UserEntry>, entry: Entry) -> Result<(Box<Task>, u64), TaskError> {
    // The kernel's own tasks have no use for those registers.
    let registers = match user {
        Some(_) => Some(Area::new().ok_or(TaskError::Registers)?),
        None => None,
    };
    let stack = stacks::allocate(STACK_PAGES).map_err(TaskError::Stack)?;
    // The first switch to the task pops six registers and returns, so the
    // stack starts out as if `task_start` had called the switch function:
    //
    //   top -  8   0, where the return address of `task_start` would be
    //              (it never returns; a stack trace ends here)
    //   top - 16   address of `task_start`
    //   top - 64   six zeroes for RBP, RBX and R12 to R15
    //
    // `task_start` begins with the stack pointer at top - 8, which is what
    // the calling convention promises a function: 8 below a multiple of 16.
    let frame = (stack.top - 64) as *mut u64;
    // SAFETY: the eight words below `stack.top` are inside the stack that
    // was just mapped and that nothing else knows about yet.
    unsafe {
        for index in 0..6 {
            frame.add(index).write(0);
        }
        frame.add(6).write(task_start as *const () as u64);
        frame.add(7).write(0);
    }
    let mut task = Box::new(Task::new(name, State::Ready));
    task.stack = Some(stack);
    task.entry = Some(entry);
    task.space = space;
    task.registers = registers;
    task.user = user;
    Ok((task, frame as u64))
}

/// The task that is running.
pub fn current() -> TaskId {
    // Or this task could be moved to another processor when the answer is
    // half read, and would take the task that runs here for itself.
    let _irq = IrqGuard::new();
    TaskId(percpu::this().current.load(Ordering::Relaxed))
}

/// Lets the other tasks that are ready run before the caller continues.
pub fn yield_now() {
    reschedule();
}

/// Whether the calling task can wait for something, because there is another
/// one that runs meanwhile.
pub fn can_wait() -> bool {
    let _irq = IrqGuard::new();
    has_scheduler(percpu::this())
}

/// Blocks the calling task until `deadline` (a tick count) if there is one,
/// or until it is woken up.
fn block(deadline: Option<u64>) {
    stop_running(State::Blocked, deadline);
}

/// Holds the calling task until [`release`] is called for it, or until the
/// tick `until`. A release that came since the task was last held makes the call
/// return at once, so the caller checks what it waits for in a loop.
///
/// Unlike [`wait`] this leaves wake-ups alone: they do not end it, and the next
/// [`wait`] finds them.
pub fn hold(until: u64) {
    stop_running(State::Held, Some(until));
}

/// Takes the calling task off its processor in `state`, which says what makes
/// it ready again, until `deadline` (a tick count) if there is one.
fn stop_running(state: State, deadline: Option<u64>) {
    let _irq = IrqGuard::new();
    let cpu = percpu::this();
    let switch = {
        let mut scheduler = SCHEDULER.lock();
        if !has_scheduler(cpu) {
            // There is nobody to wait for.
            return;
        }
        let Some(task) = scheduler.current_task(cpu) else {
            return;
        };
        let pending = if state == State::Held { &mut task.release_pending } else { &mut task.wake_pending };
        if core::mem::take(pending) {
            return;
        }
        task.state = state;
        task.wake_at = deadline;
        scheduler.choose(cpu)
    };
    switch_to(switch);
}

/// Whether the processor has been given tasks to run besides the one that
/// started it.
fn has_scheduler(cpu: &PerCpu) -> bool {
    cpu.idle.load(Ordering::Relaxed) != 0
}

/// Blocks the calling task until [`wake`] is called for it.
///
/// A wake-up that came since the task last waited makes the call return at
/// once. Wake-ups do not say what happened, and there may be more of them
/// than expected, so the caller checks what it is waiting for in a loop:
///
/// ```text
/// while !something_to_do() {
///     task::wait();
/// }
/// ```
pub fn wait() {
    block(None);
}

/// Like [`wait`], but returns after about `milliseconds` at the latest.
pub fn wait_timeout(milliseconds: u64) {
    let ticks = milliseconds.div_ceil(time::MS_PER_TICK).max(1);
    block(Some(time::ticks().saturating_add(ticks)));
}

/// Blocks the calling task for at least `milliseconds`. Wake-ups that
/// arrive in the meantime are used up.
pub fn sleep_ms(milliseconds: u64) {
    // One more tick, because the current one has already begun.
    let end = time::ticks().saturating_add(milliseconds.div_ceil(time::MS_PER_TICK) + 1);
    loop {
        let now = time::ticks();
        if now >= end {
            return;
        }
        block(Some(end));
    }
}

/// Makes a waiting task ready. May be called from interrupt handlers.
pub fn wake(id: TaskId) {
    end_wait(id, State::Blocked);
}

/// Makes a task ready that is held ([`hold`]). May be called from interrupt
/// handlers.
pub fn release(id: TaskId) {
    end_wait(id, State::Held);
}

/// Makes a task ready that waits in the state `waiting`. If it does not, its next
/// wait of that kind will not begin.
fn end_wait(id: TaskId, waiting: State) {
    // Whom this makes ready is told of it at once, and not after another turn of
    // the task that does it.
    let _irq = IrqGuard::new();
    let told = {
        let mut scheduler = SCHEDULER.lock();
        let Some(task) = scheduler.tasks.get_mut(id.0).and_then(|slot| slot.as_deref_mut()) else {
            return;
        };
        if task.state == waiting {
            scheduler.make_ready(id.0)
        } else {
            task.expect(waiting);
            None
        }
    };
    told.into_iter().for_each(smp::have_it_look);
}

/// Whether there is a task, running or not, whose own address space this is.
pub fn any_runs_with(space: SpaceId) -> bool {
    SCHEDULER.lock().tasks.iter().flatten().any(|task| task.space == Some(space))
}

/// Ends the calling task. Its stack is freed by [`join`].
pub fn exit() -> ! {
    exit_waking(None)
}

/// Ends the calling task like [`exit`] and wakes `waiter` in the same
/// moment: when the waiter runs, the task is over and can be joined without
/// waiting.
pub fn exit_waking(waiter: Option<TaskId>) -> ! {
    cpu::disable_interrupts();
    sync::check_nothing_held();
    let cpu = percpu::this();
    let (switch, told) = {
        let mut scheduler = SCHEDULER.lock();
        if let Some(task) = scheduler.current_task(cpu) {
            task.state = State::Finished;
        }
        let waiter = waiter.map(TaskId::index).filter(|&slot| {
            let Some(task) = scheduler.tasks.get_mut(slot).and_then(|slot| slot.as_deref_mut()) else {
                return false;
            };
            let waits = task.state == State::Blocked;
            if waits {
                task.state = State::Ready;
                task.wake_at = None;
            } else {
                task.expect(State::Blocked);
            }
            waits
        });
        let switch = scheduler.choose(cpu);
        // It may be the very one that comes next here.
        let told = waiter
            .filter(|&slot| scheduler.tasks[slot].as_deref().is_some_and(|task| task.state == State::Ready))
            .and_then(|slot| scheduler.offer(slot));
        (switch, told)
    };
    told.into_iter().for_each(smp::have_it_look);
    switch_to(switch);
    // Only reached if there is no scheduler to take the CPU away.
    cpu::halt_forever()
}

/// Waits until a task has ended and frees what it used. Returns `false` if
/// the task is still running after `timeout_ms`.
pub fn join(id: TaskId, timeout_ms: u64) -> bool {
    let end = time::ticks().saturating_add(timeout_ms.div_ceil(time::MS_PER_TICK));
    loop {
        let finished = {
            let mut scheduler = SCHEDULER.lock();
            match scheduler.tasks.get_mut(id.0) {
                // It may have said that it is over and still be on its stack,
                // on its way to the task after it.
                Some(slot)
                    if slot.as_deref().is_some_and(|task| task.state == State::Finished)
                        && !CONTEXTS[id.0].is_on_cpu() =>
                {
                    slot.take()
                }
                Some(Some(_)) => None,
                // No such task: nothing to wait for.
                _ => return true,
            }
        };
        if let Some(task) = finished {
            let stack = task.stack;
            drop(task);
            if let Some(stack) = stack {
                stack.free();
            }
            return true;
        }
        if time::ticks() >= end {
            return false;
        }
        sleep_ms(time::MS_PER_TICK);
    }
}

/// What a task is doing, as far as the scheduler knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// On the CPU, or waiting for its turn on it.
    Running,
    /// Waiting for something to happen.
    Waiting,
    /// Over, and not cleaned up after yet.
    Ended,
}

/// What the scheduler knows about a task.
#[derive(Clone, Copy, Debug)]
pub struct TaskInfo {
    pub id: TaskId,
    pub name: TaskName,
    pub activity: Activity,
    /// How long the task has had a CPU since it was created, in cycles of
    /// the time-stamp counter.
    pub cpu_time: u64,
}

/// All tasks as they were at one moment. Two of these, taken some time apart,
/// tell how the processors were shared out in between.
pub struct Snapshot {
    /// The tasks by their slots, without the idle ones.
    pub tasks: [Option<TaskInfo>; MAX_TASKS],
    /// How long all processors together have had nothing to do.
    pub idle_time: u64,
    /// The time-stamp counter of that moment.
    pub now: u64,
}

/// All tasks as they are right now.
pub fn snapshot() -> Snapshot {
    let scheduler = SCHEDULER.lock();
    let now = time::stamp();
    // The task on a CPU has run since the last switch there as well.
    let mut running = [0; TASK_SLOTS];
    for (_, cpu) in percpu::running() {
        running[cpu.current.load(Ordering::Relaxed)] = now.saturating_sub(cpu.switched_at.load(Ordering::Relaxed));
    }
    let cpu_time = |slot: usize| {
        scheduler.tasks[slot].as_deref().map_or(0, |task| task.cpu_time.wrapping_add(running[slot]))
    };
    let tasks = core::array::from_fn(|slot| {
        scheduler.tasks[slot].as_deref().map(|task| TaskInfo {
            id: TaskId(slot),
            name: task.name,
            activity: match task.state {
                State::Ready | State::Running => Activity::Running,
                State::Blocked | State::Held => Activity::Waiting,
                State::Finished => Activity::Ended,
            },
            cpu_time: cpu_time(slot),
        })
    });
    Snapshot {
        tasks,
        idle_time: (MAX_TASKS..TASK_SLOTS).map(cpu_time).sum(),
        now,
    }
}

/// Called by the timer interrupt of the first processor: ends the waits whose time
/// is up and asks for the next task to get its turn.
pub fn on_tick(now: u64) {
    let cpu = percpu::this();
    let mut told: u64 = 0;
    {
        let mut scheduler = SCHEDULER.lock();
        if !has_scheduler(cpu) {
            return;
        }
        for slot in 0..MAX_TASKS {
            let is_over = scheduler.tasks[slot].as_deref().is_some_and(|task| {
                matches!(task.state, State::Blocked | State::Held) && task.wake_at.is_some_and(|at| at <= now)
            });
            if is_over && let Some(number) = scheduler.make_ready(slot) {
                told |= 1 << number;
            }
        }
        // After that: up to here this processor may have been one that has nothing
        // to do.
        cpu.reschedule.store(true, Ordering::Relaxed);
    }
    (0..MAX_CPUS).filter(|number| told & 1 << number != 0).for_each(smp::have_it_look);
}

/// Called by the timer interrupt of the other processors: the running task has had
/// its turn.
pub fn on_slice_over() {
    percpu::this().reschedule.store(true, Ordering::Relaxed);
}

/// Called at the end of every device interrupt: switches to another task if
/// the interrupt made that necessary.
pub fn after_interrupt() {
    if percpu::this().reschedule.load(Ordering::Relaxed) {
        reschedule();
    }
}

/// Number of task switches since boot.
pub fn switch_count() -> usize {
    SWITCHES.load(Ordering::Relaxed)
}

/// Name of the running task, for the panic screen. Does not wait for a
/// lock that may never be released: `None` if the scheduler's data is in
/// use.
pub fn current_name() -> Option<TaskName> {
    let mut scheduler = SCHEDULER.try_lock()?;
    // Until the scheduler is started, all that runs is the boot code, which
    // then becomes the kernel task.
    Some(scheduler.current_task(percpu::this()).map_or(TaskName::from("kernel"), |task| task.name))
}
