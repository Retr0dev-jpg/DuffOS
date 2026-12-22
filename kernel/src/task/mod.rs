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
//! CPU until the next interrupt.
//!
//! A driver that waits for its device uses [`hold`] and [`release`] instead, by
//! way of [`crate::sync::Signal`]: it does so inside a task that others wake up
//! for reasons of their own, and that has to hear of them afterwards.
//!
//! The tasks are kept in one table for all processors, behind a lock that
//! masks interrupts, and a task switch always happens with interrupts
//! masked. Which task a processor runs, and which one it runs when there is
//! nothing to do, stands in the record of that processor
//! ([`crate::arch::percpu`]). DuffOS runs on one so far; the rules that two of
//! them need are kept all the same:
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

use crate::arch::cpu::{self, IrqGuard};
use crate::arch::fpu::Area;
use crate::arch::percpu::{self, PerCpu};
use crate::mm::paging::MapError;
use crate::mm::stacks::{self, KernelStack};
use crate::mm::tlb::SpaceId;
use crate::sync::{self, SpinLock};
use crate::time;
use crate::util::FixedString;

pub use selftest::self_test;
use switch::{CONTEXTS, Switch, switch_to, task_start};

/// Most tasks that can exist at the same time.
pub const MAX_TASKS: usize = 24;
/// Size of a task stack in pages (128 KiB).
const STACK_PAGES: usize = 32;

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
    /// It runs when its processor has nothing else to do.
    idle: bool,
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

struct Scheduler {
    tasks: [Option<Box<Task>>; MAX_TASKS],
}

static SCHEDULER: SpinLock<Scheduler> = SpinLock::new(
    "scheduler",
    Scheduler {
        tasks: [const { None }; MAX_TASKS],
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

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskError::TooManyTasks => write!(f, "all {MAX_TASKS} task slots are in use"),
            TaskError::Stack(error) => write!(f, "no stack ({error})"),
            TaskError::Registers => f.write_str("no memory for its vector registers"),
        }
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
        match self.tasks.iter().position(Option::is_none) {
            Some(slot) => {
                let kernel_stack = task.stack.map_or(0, |stack| stack.top);
                CONTEXTS[slot].prepare(rsp, kernel_stack, task.space, task.registers.as_ref());
                self.tasks[slot] = Some(task);
                Ok(slot)
            }
            None => Err(task),
        }
    }

    /// Decides which task the processor `cpu`, which is the one that asks,
    /// runs next. If it is another one than now, returns what the switch to it
    /// needs. What becomes of the task that runs now has been written into its
    /// state before, under the same hold of the lock.
    fn choose(&mut self, cpu: &PerCpu) -> Option<Switch> {
        cpu.reschedule.store(false, Ordering::Relaxed);
        let current = cpu.current.load(Ordering::Relaxed);
        // The first task after the current one that can run; the current one
        // itself comes last. The idle task only runs if nothing else can.
        let mut next = cpu.idle.load(Ordering::Relaxed).checked_sub(1)?;
        for offset in 1..=MAX_TASKS {
            let slot = (current + offset) % MAX_TASKS;
            let runnable = match self.tasks[slot].as_deref() {
                Some(task) if task.idle => false,
                Some(task) => task.state == State::Ready || (slot == current && task.state == State::Running),
                None => false,
            };
            if runnable {
                next = slot;
                break;
            }
        }
        if next == current {
            return None;
        }

        let now = cpu::rdtsc();
        let ran = now.wrapping_sub(cpu.switched_at.load(Ordering::Relaxed));
        cpu.switched_at.store(now, Ordering::Relaxed);
        let previous = self.tasks[current].as_deref_mut()?;
        previous.cpu_time = previous.cpu_time.wrapping_add(ran);
        if previous.state == State::Running {
            previous.state = State::Ready;
        }
        self.tasks[next].as_deref_mut()?.state = State::Running;
        cpu.current.store(next, Ordering::Relaxed);
        SWITCHES.fetch_add(1, Ordering::Relaxed);
        Some(Switch { previous: current, next })
    }
}

/// Gives the CPU to the next task that can run, if there is one.
fn reschedule() {
    let _irq = IrqGuard::new();
    let switch = SCHEDULER.lock().choose(percpu::this());
    switch_to(switch);
}

fn idle() {
    loop {
        // An interrupt that makes a task ready switches to it on its way out.
        // From the look on interrupts are masked until the CPU halts, so
        // that none can ask for another task in between and be slept through.
        cpu::disable_interrupts();
        if percpu::this().reschedule.load(Ordering::Relaxed) {
            reschedule();
        } else {
            // SAFETY: the scheduler runs, so the interrupt tables are in
            // place, and the idle task holds no lock.
            unsafe { cpu::wait_for_interrupt() };
        }
    }
}

/// Turns the running code into the first task and creates the idle task.
/// Must be called once, with interrupts and the system timer already running.
pub fn init() -> Result<(), TaskError> {
    let kernel = Box::new(Task {
        name: TaskName::from("kernel"),
        state: State::Running,
        idle: false,
        stack: None,
        entry: None,
        space: None,
        registers: None,
        user: None,
        wake_pending: false,
        release_pending: false,
        wake_at: None,
        cpu_time: 0,
    });
    {
        let mut scheduler = SCHEDULER.lock();
        if scheduler.tasks[TaskId::KERNEL.0].is_none() {
            scheduler.tasks[TaskId::KERNEL.0] = Some(kernel);
        }
        CONTEXTS[TaskId::KERNEL.0].adopt();
        let cpu = percpu::this();
        cpu.current.store(TaskId::KERNEL.0, Ordering::Relaxed);
        cpu.switched_at.store(cpu::rdtsc(), Ordering::Relaxed);
    }
    let idle = spawn("idle", idle)?;
    let mut scheduler = SCHEDULER.lock();
    if let Some(task) = scheduler.tasks[idle.0].as_deref_mut() {
        task.idle = true;
    }
    // From here on there is somebody to give the CPU to.
    percpu::this().idle.store(idle.0 + 1, Ordering::Relaxed);
    Ok(())
}

/// Creates a task that runs `entry` and makes it ready.
pub fn spawn(name: &str, entry: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    create(name, None, None, Box::new(entry))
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
    let task = Box::new(Task {
        name: TaskName::from(name),
        state: State::Ready,
        idle: false,
        stack: Some(stack),
        entry: Some(entry),
        space,
        registers,
        user,
        wake_pending: false,
        release_pending: false,
        wake_at: None,
        cpu_time: 0,
    });
    let added = SCHEDULER.lock().add(task, frame as u64);
    match added {
        Ok(slot) => Ok(TaskId(slot)),
        Err(task) => {
            // Dropped outside of the scheduler lock.
            drop(task);
            stack.free();
            Err(TaskError::TooManyTasks)
        }
    }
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
    let mut scheduler = SCHEDULER.lock();
    let Some(task) = scheduler.tasks.get_mut(id.0).and_then(|slot| slot.as_deref_mut()) else {
        return;
    };
    match task.state {
        State::Blocked => {
            task.state = State::Ready;
            task.wake_at = None;
            percpu::this().reschedule.store(true, Ordering::Relaxed);
        }
        State::Ready | State::Running | State::Held => task.wake_pending = true,
        State::Finished => {}
    }
}

/// Makes a task ready that is held ([`hold`]). May be called from interrupt
/// handlers.
pub fn release(id: TaskId) {
    let mut scheduler = SCHEDULER.lock();
    let Some(task) = scheduler.tasks.get_mut(id.0).and_then(|slot| slot.as_deref_mut()) else {
        return;
    };
    match task.state {
        State::Held => {
            task.state = State::Ready;
            task.wake_at = None;
            percpu::this().reschedule.store(true, Ordering::Relaxed);
        }
        State::Ready | State::Running | State::Blocked => task.release_pending = true,
        State::Finished => {}
    }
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
    let switch = {
        let mut scheduler = SCHEDULER.lock();
        if let Some(task) = scheduler.current_task(cpu) {
            task.state = State::Finished;
        }
        let waiter = waiter.and_then(|id| scheduler.tasks.get_mut(id.0)).and_then(|slot| slot.as_deref_mut());
        if let Some(task) = waiter {
            match task.state {
                State::Blocked => {
                    task.state = State::Ready;
                    task.wake_at = None;
                }
                State::Ready | State::Running | State::Held => task.wake_pending = true,
                State::Finished => {}
            }
        }
        scheduler.choose(cpu)
    };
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
    /// How long the task has had the CPU since it was created, in cycles of
    /// the time-stamp counter.
    pub cpu_time: u64,
    /// The task that runs when no other can.
    pub idle: bool,
}

/// All tasks as they are right now, by their slots, and the time-stamp
/// counter of that moment. Two of these, taken some time apart, tell how
/// the CPU was shared out in between.
pub fn snapshot() -> ([Option<TaskInfo>; MAX_TASKS], u64) {
    let scheduler = SCHEDULER.lock();
    let now = cpu::rdtsc();
    let mut tasks = [None; MAX_TASKS];
    for (slot, task) in scheduler.tasks.iter().enumerate() {
        let Some(task) = task.as_deref() else {
            continue;
        };
        // The task on a CPU has run since the last switch there as well. That
        // one was timed by the counter of its own processor, which may be a
        // little ahead of the one here: then it has not run yet.
        let running = percpu::running()
            .find(|cpu| cpu.current.load(Ordering::Relaxed) == slot)
            .map_or(0, |cpu| now.saturating_sub(cpu.switched_at.load(Ordering::Relaxed)));
        tasks[slot] = Some(TaskInfo {
            id: TaskId(slot),
            name: task.name,
            activity: match task.state {
                State::Ready | State::Running => Activity::Running,
                State::Blocked | State::Held => Activity::Waiting,
                State::Finished => Activity::Ended,
            },
            cpu_time: task.cpu_time.wrapping_add(running),
            idle: task.idle,
        });
    }
    (tasks, now)
}

/// Called by the timer interrupt: ends the waits whose time is up and asks
/// for the next task to get its turn.
pub fn on_tick(now: u64) {
    let cpu = percpu::this();
    let mut scheduler = SCHEDULER.lock();
    if !has_scheduler(cpu) {
        return;
    }
    for task in scheduler.tasks.iter_mut().flatten() {
        if matches!(task.state, State::Blocked | State::Held) && task.wake_at.is_some_and(|at| at <= now) {
            task.state = State::Ready;
            task.wake_at = None;
        }
    }
    cpu.reschedule.store(true, Ordering::Relaxed);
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
