//! Kernel tasks and the scheduler.
//!
//! A task is a thread of the kernel with a stack of its own. The code that
//! boots the system becomes the first task; the desktop and each of its
//! programs run in tasks of their own, so that a program that is busy (or
//! waiting for the disk) does not stop the others.
//!
//! Each thread of a program outside the kernel is a task as well: one that has an
//! address space, together with the other threads of its program, and spends its time in
//! ring 3. Whenever it enters the kernel, by a
//! system call or because an interrupt arrives, the CPU changes to the
//! task's kernel stack, and from there on it is a task like any other. So
//! the switch below serves both kinds; all it does for programs is to load
//! the address space of the task that takes over, to tell the CPU where
//! that task's kernel stack is, and to bring the few registers along that are the
//! thread's own.
//!
//! The other tasks have no address space of their own and need none: every
//! one maps the kernel alike, so they run in the one they find. A change of
//! address space makes the CPU forget how all memory is mapped, and this way
//! that happens only when a program takes over from another program, not
//! each time the kernel does something in between or the CPU has a rest.
//!
//! Which task runs is decided by its level and by whose turn it is. All those
//! decisions are made by [`duffos_kcore::sched`], where they are explained and
//! tested; here they are carried out. A task that has nothing to do calls
//! [`wait`] and is not considered again until [`wake`] is called for it. When no
//! task is ready, the idle task halts the CPU until the next interrupt. Each
//! processor has an idle task of its own. Those have places of their own in the
//! table, after all others, and the scheduler knows nothing of them.
//!
//! Whoever wakes a task that goes before itself has to make room for it at once, and
//! not at the next tick: [`wake`] comes back after the other one has run. Where
//! interrupts are masked, because a spin lock is held for example, that happens as
//! soon as they are not any more ([`IrqGuard`]), and in an interrupt handler on the way
//! out of it. To whoever is interrupted by it, it is the same as an interrupt that ends
//! the turn, which can come at any of these moments as well.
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
//! A few tasks are tied to a processor: the idle tasks, and the one that boots the
//! system and turns the computer off, because firmware expects to be asked from the
//! first processor.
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
use alloc::sync::Arc;
use core::fmt;
#[cfg(feature = "crash-test")]
use core::sync::atomic::AtomicBool;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use duffos_kcore::holder::Holder;
use duffos_kcore::sched::{At, Awaited, Change, Need, Sched, State, Wait};
use duffos_kcore::tasks::{MOST_TASKS, TaskSet};
use duffos_lang::{Plain, Say, Speaker, say};

use crate::arch::cpu::{self, IrqGuard};
use crate::arch::fpu::Area;
use crate::arch::percpu::{self, MAX_CPUS, PerCpu};
use crate::arch::{idle, smp};
use crate::mm::paging::MapError;
use crate::mm::stacks::{self, KernelStack};
#[cfg(feature = "crash-test")]
use crate::mm::tlb;
use crate::mm::tlb::SpaceId;
use crate::sync::{self, SpinLock};
use crate::time;
use crate::util::FixedString;

pub use duffos_kcore::sched::Level;
pub use selftest::{self_test, self_test_levels};
pub use switch::set_base;
use switch::{CONTEXTS, Switch, switch_to, task_start};

/// Most tasks that can exist at the same time, without the idle tasks.
pub const MAX_TASKS: usize = 128;
/// Most of them that can be threads of programs. The rest is for the kernel: it is not to
/// find the table full because programs start as many threads as they get.
pub const MAX_PROGRAM_TASKS: usize = 104;
const _: () = assert!(MAX_PROGRAM_TASKS < MAX_TASKS && MAX_TASKS <= MOST_TASKS);
/// Places in the table: those tasks, and after them the idle task of every
/// processor, in the order of their numbers.
pub const TASK_SLOTS: usize = MAX_TASKS + MAX_CPUS;
/// Size of a task stack in pages (128 KiB).
pub const STACK_PAGES: usize = 32;
/// After so many milliseconds in line a task has a turn, whatever its level.
const PATIENCE_MS: u64 = 500;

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
    /// What it finds in the second one.
    pub second: u64,
}

/// What a task has that is a thread of a program.
pub struct UserTask {
    /// The address space of the program. It must stay alive until the task has been joined.
    pub space: SpaceId,
    /// Where the thread starts in ring 3.
    pub entry: UserEntry,
    /// Where the segment register FS points for it.
    pub base: u64,
    /// The number of the program, and that of the thread in it.
    pub program: u32,
    pub thread: u32,
    /// How long those threads of the program have had a CPU that have been joined, in
    /// cycles of the time-stamp counter. All threads of the program have the same one.
    pub spent: Arc<AtomicU64>,
}

struct Task {
    name: TaskName,
    /// `None` for the boot task, which keeps the stack it booted on.
    stack: Option<KernelStack>,
    /// Taken by the task when it runs for the first time.
    entry: Option<Entry>,
    /// For a thread of a program: what makes it one. All other tasks have no address space
    /// and run with the one they find loaded.
    user: Option<UserTask>,
    /// For a thread of a program: where its vector registers are while it does not run.
    registers: Option<Area>,
    /// Who waits for its end.
    joiners: TaskSet,
    /// How long the task has had the CPU, in cycles of the time-stamp
    /// counter, up to the last time it was switched away from.
    cpu_time: u64,
}

impl Task {
    fn new(name: &str) -> Self {
        Self {
            name: TaskName::from(name),
            stack: None,
            entry: None,
            user: None,
            registers: None,
            joiners: TaskSet::EMPTY,
            cpu_time: 0,
        }
    }
}

struct Scheduler {
    /// Who runs, who stands in line, and who waits.
    line: Sched<MAX_TASKS, MAX_CPUS>,
    /// The rest about each task. The idle tasks, behind the first [`MAX_TASKS`], only
    /// have their books here.
    tasks: [Option<Box<Task>>; TASK_SLOTS],
    /// How many of them are threads of programs.
    of_programs: usize,
}

static SCHEDULER: SpinLock<Scheduler> = SpinLock::new(
    "scheduler",
    Scheduler {
        line: Sched::new(),
        tasks: [const { None }; TASK_SLOTS],
        of_programs: 0,
    },
);

/// Counts all task switches.
static SWITCHES: AtomicUsize = AtomicUsize::new(0);
/// Test builds only: see [`time_of_lesser`].
#[cfg(feature = "test-mirror")]
static LESSER: AtomicU64 = AtomicU64::new(0);

/// Why a task could not be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskError {
    /// There are as many tasks as there can be, or as can be threads of programs.
    TooManyTasks {
        most: usize,
    },
    /// No memory for the stack.
    Stack(MapError),
    /// No memory for the vector registers of a program.
    Registers,
}

impl Say for TaskError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            TaskError::TooManyTasks { most } => say!(to, "all {most} task slots are in use", most = Plain(most)),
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

    /// Puts a task into the slot `slot`, which is free. `rsp` is the stack pointer the
    /// first switch to it takes over.
    fn put(&mut self, slot: usize, task: Box<Task>, rsp: u64) {
        let kernel_stack = task.stack.map_or(0, |stack| stack.top);
        CONTEXTS[slot].prepare(rsp, kernel_stack, task.user.as_ref(), task.registers.as_ref());
        self.tasks[slot] = Some(task);
    }

    /// Whether there is a task in the slot `slot`, and not that of an idle task.
    fn has(&self, slot: usize) -> bool {
        slot < MAX_TASKS && self.tasks[slot].is_some()
    }

    /// Wakes the task in the slot `slot`, if there is one.
    fn wake(&mut self, at: At, slot: usize, need: Need) {
        if self.has(slot) {
            self.line.wake(at, slot, need);
        }
    }

    /// Writes into the books that the processor goes on with another task, and returns
    /// what the switch to it needs.
    fn change(&mut self, at: At, change: Change) -> Switch {
        let slot_of = |task: Option<usize>| task.unwrap_or(MAX_TASKS + at.cpu);
        let (previous, next) = (slot_of(change.previous), slot_of(change.next));
        let cpu = percpu::of(at.cpu);
        let ran = at.now.saturating_sub(cpu.switched_at.swap(at.now, Ordering::Relaxed));
        #[cfg(feature = "test-mirror")]
        if self.is_lesser(previous) {
            LESSER.fetch_add(ran, Ordering::Relaxed);
        }
        if let Some(task) = self.tasks[previous].as_deref_mut() {
            task.cpu_time = task.cpu_time.wrapping_add(ran);
        }
        cpu.current.store(next, Ordering::Relaxed);
        SWITCHES.fetch_add(1, Ordering::Relaxed);
        Switch { previous, next }
    }

    /// Whether the task in the slot `slot` is a thread of a program that goes behind the one in
    /// front.
    #[cfg(feature = "test-mirror")]
    fn is_lesser(&self, slot: usize) -> bool {
        self.tasks[slot].as_deref().is_some_and(|task| task.user.is_some()) && self.line.level(slot) <= Level::Normal
    }

    /// Takes the task out of the slot `slot`, which is over.
    fn take(&mut self, slot: usize) -> Option<Box<Task>> {
        let task = self.tasks[slot].take()?;
        if let Some(user) = &task.user {
            self.of_programs -= 1;
            // With the lock held, so that nobody finds the time neither here nor there.
            user.spent.fetch_add(task.cpu_time, Ordering::Relaxed);
        }
        Some(task)
    }

    /// Notes in the records of the processors which of them have to look for another task.
    /// Returns the others among them that have not been told yet, a bit for each.
    fn pass_on(&mut self, at: At) -> u64 {
        let others = self.line.to_look() & !(1 << at.cpu);
        percpu::each(others).for_each(|(_, cpu)| cpu.reschedule.store(true, Ordering::Relaxed));
        percpu::of(at.cpu).reschedule.store(self.line.has_to_look(at.cpu), Ordering::Relaxed);
        others
    }
}

/// Has the scheduler decide something, and does what comes of it: tells other processors
/// that there is something for them, and goes on with another task if `f` says so.
/// Interrupts must be masked.
fn decide<R>(f: impl FnOnce(&mut Scheduler, At) -> (R, Option<Change>)) -> R {
    let (result, others, switch) = {
        let mut scheduler = SCHEDULER.lock();
        let at = At { cpu: percpu::index(), now: time::stamp() };
        let (result, change) = f(&mut scheduler, at);
        let switch = change.map(|change| scheduler.change(at, change));
        (result, scheduler.pass_on(at), switch)
    };
    // The one that has to make room may be for one of them. That one cannot begin
    // before this processor has left its stack, which is a few instructions from here,
    // and the interrupt takes longer.
    percpu::each(others).for_each(|(number, _)| smp::have_it_look(number));
    switch_to(switch);
    result
}

/// Has the scheduler do something for other tasks. If one of them goes before the
/// calling one, it runs before this returns, unless interrupts are masked.
fn decide_for_others<R>(f: impl FnOnce(&mut Scheduler, At) -> R) -> R {
    let _irq = IrqGuard::new();
    decide(|scheduler, at| (f(scheduler, at), None))
}

/// Goes on with another task, if there is one that goes before the calling one, or if the
/// turn of that is over. Interrupts must be masked. For the end of an interrupt and for
/// [`IrqGuard`], which do it before interrupts are enabled again.
#[inline]
pub fn make_room() {
    if percpu::this().reschedule.load(Ordering::Relaxed) {
        look();
    }
}

#[cold]
fn look() {
    decide(|scheduler, at| ((), scheduler.line.look(at)));
}

fn idle() -> ! {
    loop {
        // An interrupt that makes a task ready switches to it on its way out.
        // From the look on interrupts are masked until the CPU halts, so
        // that none can ask for another task in between and be slept through.
        cpu::disable_interrupts();
        idle::end_of_rest();
        let cpu = percpu::this();
        if cpu.state() == percpu::State::Parking {
            leave_processor(cpu);
            smp::park();
        }
        if cpu.reschedule.load(Ordering::Relaxed) {
            look();
        } else {
            // SAFETY: the scheduler runs, so the interrupt tables are in
            // place, and the idle task holds no lock.
            unsafe { idle::rest(cpu) };
        }
    }
}

/// The tick up to which no processor has anything to do, unless something happens; `None` if
/// one of them has ([`Sched::quiet_until`]).
pub fn quiet_until() -> Option<u64> {
    SCHEDULER.lock().line.quiet_until()
}

/// The processor takes no more tasks. What it runs goes on elsewhere as soon as this
/// interrupt is over. For the interrupt that tells it to stop.
pub fn withdraw() {
    decide(|scheduler, at| (scheduler.line.withdraw(at, at.cpu), None));
    percpu::this().reschedule.store(true, Ordering::Relaxed);
}

/// The idle task of the processor `cpu`, which is this one, stops. How long it has
/// had nothing to do goes into the books, as with a switch.
fn leave_processor(cpu: &PerCpu) {
    // It may have seen that it is to stop before the interrupt that says so.
    withdraw();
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
    let kernel = Box::new(Task::new("kernel"));
    let (idle, frame) = prepare("idle", None, Box::new(|| { idle(); }))?;
    let mut scheduler = SCHEDULER.lock();
    scheduler.tasks[TaskId::KERNEL.0] = Some(kernel);
    CONTEXTS[TaskId::KERNEL.0].adopt();
    scheduler.put(MAX_TASKS, idle, frame);
    let cpu = percpu::this();
    cpu.set_state(percpu::State::Running);
    cpu.current.store(TaskId::KERNEL.0, Ordering::Relaxed);
    let at = At { cpu: percpu::index(), now: time::stamp() };
    cpu.switched_at.store(at.now, Ordering::Relaxed);
    scheduler.line.set_times(time::tsc_hz() / time::TICK_HZ, time::tsc_hz() / 1000 * PATIENCE_MS);
    scheduler.line.begin(at);
    scheduler.line.adopt(at, TaskId::KERNEL.0, Level::System);
    // From here on there is somebody to give the CPU to.
    cpu.idle.store(MAX_TASKS + 1, Ordering::Relaxed);
    Ok(())
}

/// Writes the books for the idle task of a processor that is about to start for
/// the first time. It begins as that task, on the stack `stack`.
pub fn add_idle_task(number: usize, stack: KernelStack) {
    let slot = MAX_TASKS + number;
    let mut task = Box::new(Task::new("idle"));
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
    percpu::this().switched_at.store(time::stamp(), Ordering::Relaxed);
    // There may be somebody in line already.
    decide(|scheduler, at| (scheduler.line.begin(at), None));
    idle()
}

/// Creates a task of the level of a program that runs `entry`, and makes it ready.
pub fn spawn(name: &str, entry: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    spawn_at(name, Level::Normal, entry)
}

/// Creates a task of the level `level` that runs `entry`, and makes it ready.
pub fn spawn_at(name: &str, level: Level, entry: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    let (task, frame) = prepare(name, None, Box::new(entry))?;
    enter(task, frame, level, None)
}

/// Creates a task like [`spawn`] that runs on the processor with the number
/// `number` alone, which must be one of those that run.
pub fn spawn_on(number: usize, name: &str, entry: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    let (task, frame) = prepare(name, None, Box::new(entry))?;
    enter(task, frame, Level::Normal, Some(number))
}

/// Creates a task that is a thread of a program: first it runs `setup`, in the kernel, and
/// when that has returned, the program itself, in ring 3.
pub fn spawn_program(name: &str, level: Level, user: UserTask, setup: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    let (task, frame) = prepare(name, Some(user), Box::new(setup))?;
    enter(task, frame, level, None)
}

/// Puts a task that was made by [`prepare`] into the table, where it stands in line
/// from then on. It runs on any processor, or on `only` alone.
fn enter(task: Box<Task>, frame: u64, level: Level, only: Option<usize>) -> Result<TaskId, TaskError> {
    let is_of_a_program = task.user.is_some();
    let added = decide_for_others(|scheduler, at| {
        if is_of_a_program && scheduler.of_programs >= MAX_PROGRAM_TASKS {
            return Err((task, MAX_PROGRAM_TASKS));
        }
        let Some(slot) = (0..MAX_TASKS).find(|&slot| !scheduler.has(slot)) else {
            return Err((task, MAX_TASKS));
        };
        scheduler.of_programs += usize::from(is_of_a_program);
        scheduler.put(slot, task, frame);
        scheduler.line.add(at, slot, level, only);
        Ok(slot)
    });
    match added {
        Ok(slot) => Ok(TaskId(slot)),
        Err((task, most)) => {
            free(task);
            Err(TaskError::TooManyTasks { most })
        }
    }
}

/// Frees what a task has that is in no slot any more, or never was. Not with the lock of the
/// scheduler held.
fn free(task: Box<Task>) {
    let stack = task.stack;
    drop(task);
    if let Some(stack) = stack {
        stack.free();
    }
}

/// Makes a task that is ready and in no slot yet. Returns it and the stack pointer
/// that the first switch to it takes over.
fn prepare(name: &str, user: Option<UserTask>, entry: Entry) -> Result<(Box<Task>, u64), TaskError> {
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
    let mut task = Box::new(Task::new(name));
    task.stack = Some(stack);
    task.entry = Some(entry);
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

/// Lets the other tasks that are ready run before the caller continues: those of its
/// level, and also those of lower ones down to that of programs. Only those in the
/// background have to wait. Whoever does this in a loop, because it looks for something
/// that nobody will tell it of, so takes nothing from the programs; and if somebody
/// wakes it meanwhile, it is back in its place at once.
pub fn yield_now() {
    let _irq = IrqGuard::new();
    if has_scheduler(percpu::this()) {
        decide(|scheduler, at| ((), scheduler.line.yield_turn(at)));
    }
}

/// Gives a task another level.
pub fn set_level(id: TaskId, level: Level) {
    decide_for_others(|scheduler, at| {
        if scheduler.has(id.0) {
            scheduler.line.set_level(at, id.0, level);
        }
    });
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
    stop_running(Wait::Wake, deadline);
}

/// Holds the calling task until [`release`] is called for it, or until the
/// tick `until`. A release that came since the task was last held makes the call
/// return at once, so the caller checks what it waits for in a loop.
///
/// Unlike [`wait`] this leaves wake-ups alone: they do not end it, and the next
/// [`wait`] finds them.
pub fn hold(until: u64) {
    stop_running(Wait::Release, Some(until));
}

/// Takes the calling task off its processor until `what` has happened, or until
/// `deadline` (a tick count) if there is one.
fn stop_running(what: Wait, deadline: Option<u64>) {
    let _irq = IrqGuard::new();
    // Or there is nobody to wait for.
    if has_scheduler(percpu::this()) {
        decide(|scheduler, at| ((), scheduler.line.wait(at, what, deadline)));
    }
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

/// Makes a waiting task ready. If it goes before the calling one, it runs before this
/// returns. May be called from interrupt handlers.
pub fn wake(id: TaskId) {
    wake_as(id, Need::Now);
}

/// Makes a waiting task ready like [`wake`]. But nobody has to make room for it: if all
/// processors are busy, it has one at the next tick. For what may come again and again
/// within a moment and is better seen to once, and for what has time.
pub fn wake_soon(id: TaskId) {
    wake_as(id, Need::Soon);
}

fn wake_as(id: TaskId, need: Need) {
    decide_for_others(|scheduler, at| scheduler.wake(at, id.0, need));
}

/// Makes all tasks in `set` ready like [`wake`], in one step: none of them runs before all
/// have been woken.
pub fn wake_all(set: TaskSet) {
    wake_all_as(set, Need::Now);
}

/// Makes all tasks in `set` ready like [`wake_soon`].
pub fn wake_all_soon(set: TaskSet) {
    wake_all_as(set, Need::Soon);
}

fn wake_all_as(set: TaskSet, need: Need) {
    if !set.is_empty() {
        decide_for_others(|scheduler, at| set.slots().for_each(|slot| scheduler.wake(at, slot, need)));
    }
}

/// Interrupts the other processors that run one of the tasks in `set`: what these are to
/// look at on the way back to ring 3 they look at now, and not at the next tick.
pub fn interrupt(set: TaskSet) {
    let _irq = IrqGuard::new();
    let own = percpu::index();
    for (number, cpu) in percpu::running() {
        let slot = cpu.current.load(Ordering::SeqCst);
        if number != own && slot < MAX_TASKS && set.contains(slot) {
            smp::have_it_look(number);
        }
    }
}

/// Makes a task ready that is held ([`hold`]). May be called from interrupt
/// handlers.
pub fn release(id: TaskId) {
    decide_for_others(|scheduler, at| {
        if scheduler.has(id.0) {
            scheduler.line.release(at, id.0);
        }
    });
}

/// The calling task has found the mutex of `holder` taken, for the `misses`th time after
/// the first, and rests until it is let go of, or until the tick `until`. Returns
/// whether it has the mutex; otherwise it may try again to take it. Interrupts must be
/// enabled. For [`crate::sync::Mutex`] alone, like the two that follow.
pub fn wait_for(holder: &Holder, misses: u32, until: Option<u64>) -> bool {
    let _irq = IrqGuard::new();
    let taken = decide(|scheduler, at| match scheduler.line.wait_for(at, holder, misses, until) {
        Awaited::Taken => (true, None),
        Awaited::Waits(change) => (false, change),
    });
    taken || holder.task() == Some(percpu::this().current.load(Ordering::Relaxed))
}

/// The calling task has waited for the mutex of `holder` and does not want it any more.
pub fn give_up(holder: &Holder) {
    decide_for_others(|scheduler, at| {
        let current = percpu::of(at.cpu).current.load(Ordering::Relaxed);
        scheduler.line.give_up(at, holder, current);
    });
}

/// Lets go of the mutex of `holder`, for which there are tasks that wait. `hands_over`
/// says whether it may go to one of them at once ([`Sched::let_go`]).
pub fn let_go(holder: &Holder, hands_over: bool) {
    decide_for_others(|scheduler, at| scheduler.line.let_go(at, holder, hands_over));
}

/// Stops with a panic if the books of the scheduler say something that cannot be. For
/// tests that keep it busy.
#[cfg(feature = "crash-test")]
pub fn check_books() {
    let mistake = SCHEDULER.lock().line.mistake();
    assert!(mistake.is_none(), "the scheduler has made a mistake: {}", mistake.unwrap_or_default());
}

/// Whether there is a task, running or not, whose own address space this is.
pub fn any_runs_with(space: SpaceId) -> bool {
    SCHEDULER.lock().tasks.iter().flatten().any(|task| task.user.as_ref().is_some_and(|user| user.space == space))
}

/// Ends the calling task. Its stack is freed by [`join`].
pub fn exit() -> ! {
    exit_waking(TaskSet::EMPTY)
}

/// Ends the calling task like [`exit`] and wakes the tasks in `waiters` in the same
/// moment: when one of them runs, the task is over and can be joined without
/// waiting.
pub fn exit_waking(waiters: TaskSet) -> ! {
    cpu::disable_interrupts();
    sync::check_nothing_held();
    decide(|scheduler, at| {
        let joiners = scheduler.current_task(percpu::of(at.cpu)).map_or(TaskSet::EMPTY, |task| task.joiners);
        joiners.and(waiters).slots().for_each(|slot| scheduler.wake(at, slot, Need::Now));
        ((), scheduler.line.finish(at))
    });
    // Only reached if there is no scheduler to take the CPU away.
    cpu::halt_forever()
}

/// Waits until a task has ended and frees what it used. Returns `false` if
/// the task is still running after `timeout_ms`.
///
/// The end of the task is not all that the caller can be woken for in the meantime: the
/// task of the kernel, which cleans up after one program, hears just then that another one
/// has ended. So whoever has waited here finds its next [`wait`] over at once, and looks.
pub fn join(id: TaskId, timeout_ms: u64) -> bool {
    let me = current();
    let (is_over, has_waited) = wait_for_end(id, timeout_ms, me);
    if has_waited {
        wake(me);
    }
    is_over
}

/// The work of [`join`] for the calling task, `me`. Returns whether the other one is over and
/// was freed, and whether wake-ups may have been used up.
fn wait_for_end(id: TaskId, timeout_ms: u64, me: TaskId) -> (bool, bool) {
    let end = time::ticks().saturating_add(timeout_ms.div_ceil(time::MS_PER_TICK));
    let mut has_waited = false;
    loop {
        let (finished, is_over) = {
            let mut scheduler = SCHEDULER.lock();
            if !scheduler.has(id.0) {
                // Nothing to wait for.
                return (true, has_waited);
            }
            let is_over = scheduler.line.state(id.0) == State::Finished;
            // It may have said that it is over and still be on its stack, on its way to
            // the task after it.
            if is_over && !CONTEXTS[id.0].is_on_cpu() {
                (scheduler.take(id.0), is_over)
            } else {
                if let Some(task) = scheduler.tasks[id.0].as_deref_mut().filter(|_| me.0 < MAX_TASKS) {
                    task.joiners.insert(me.0);
                }
                (None, is_over)
            }
        };
        if let Some(task) = finished {
            free(task);
            return (true, has_waited);
        }
        if time::ticks() >= end {
            return (false, has_waited);
        }
        if is_over {
            // A few instructions are left.
            yield_now();
        } else {
            block(Some(end));
            has_waited = true;
        }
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
    /// Of which program it is a thread, if it is one.
    pub thread: Option<ThreadInfo>,
}

/// What the scheduler knows about a task that is a thread of a program.
#[derive(Clone, Copy, Debug)]
pub struct ThreadInfo {
    /// The number of the program.
    pub program: u32,
    /// The number of the thread.
    pub number: u32,
    /// How long those threads of the program have had a CPU that are gone already.
    pub spent_before: u64,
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
            activity: match scheduler.line.state(slot) {
                State::Ready | State::Running => Activity::Running,
                State::Blocked | State::Held | State::Locked => Activity::Waiting,
                State::Finished => Activity::Ended,
            },
            cpu_time: cpu_time(slot),
            thread: task.user.as_ref().map(|user| ThreadInfo {
                program: user.program,
                number: user.thread,
                spent_before: user.spent.load(Ordering::Relaxed),
            }),
        })
    });
    Snapshot {
        tasks,
        idle_time: (MAX_TASKS..TASK_SLOTS).map(cpu_time).sum(),
        now,
    }
}

/// How many threads all programs have together. There can be [`MAX_PROGRAM_TASKS`].
pub fn threads_of_programs() -> usize {
    SCHEDULER.lock().of_programs
}

/// Test builds only: how long the processors have been with programs that nobody works with, since
/// the start. The desktop and the program in front go before those: whoever waits for the two of them
/// is not to wait for any of this.
#[cfg(feature = "test-mirror")]
pub fn time_of_lesser() -> u64 {
    let scheduler = SCHEDULER.lock();
    let now = time::stamp();
    let running = percpu::running()
        .filter(|(_, cpu)| scheduler.is_lesser(cpu.current.load(Ordering::Relaxed)))
        .map(|(_, cpu)| now.saturating_sub(cpu.switched_at.load(Ordering::Relaxed)));
    LESSER.load(Ordering::Relaxed) + running.sum::<u64>()
}

/// Called by the timer interrupt of the first processor: ends the waits whose time
/// is up, and does what the others do as well ([`on_slice_over`]).
pub fn on_tick(now: u64) {
    if !has_scheduler(percpu::this()) {
        return;
    }
    decide(|scheduler, at| {
        scheduler.line.end_waits(at, now);
        scheduler.line.tick(at);
        ((), None)
    });
}

/// Called by the timer interrupt of the other processors: the running task may have had
/// its turn.
pub fn on_slice_over() {
    decide(|scheduler, at| (scheduler.line.tick(at), None));
}

/// Number of task switches since boot.
pub fn switch_count() -> usize {
    SWITCHES.load(Ordering::Relaxed)
}

/// Name of the running task, for the panic screen. Does not wait for a
/// lock that may never be released: `None` if this processor was in the middle of the
/// scheduler's work itself. Another one that was stopped there is no harm: what it may
/// have left half done is about tasks that wait or begin, and nobody but this processor
/// changes which one runs here, or takes that out of the table.
pub fn current_name() -> Option<TaskName> {
    let mut scheduler = SCHEDULER.take_after_panic()?;
    // Until the scheduler is started, all that runs is the boot code, which
    // then becomes the kernel task.
    Some(scheduler.current_task(percpu::this()).map_or(TaskName::from("kernel"), |task| task.name))
}

/// Test builds only: a panic while a processor has the scheduler to itself. If there are
/// several, that is another one than the one that panics, and it is stopped with the lock
/// in its hands. The only one there is panics with the lock in its own. Comes back only if
/// there is no task to be had.
#[cfg(feature = "crash-test")]
pub fn panic_in_the_scheduler() -> Result<(), TaskError> {
    /// The other processor may take the lock.
    static MAY: AtomicBool = AtomicBool::new(false);
    /// It has the lock, and keeps it.
    static HAS: AtomicBool = AtomicBool::new(false);

    let own = {
        let _irq = IrqGuard::new();
        percpu::index()
    };
    let Some(other) = percpu::running().map(|(number, _)| number).find(|&number| number != own) else {
        let _scheduler = SCHEDULER.lock();
        panic!("crash requested in the middle of the scheduler's work");
    };
    spawn_on(other, "crash-test", || {
        while !MAY.load(Ordering::SeqCst) {
            cpu::pause();
        }
        let _scheduler = SCHEDULER.lock();
        HAS.store(true, Ordering::SeqCst);
        loop {
            cpu::pause();
        }
    })?;
    // This task may have been moved to that processor meanwhile. When it has slept it is
    // given another one, for the new task is busy there. Once interrupts are masked it
    // stays where it is.
    let _irq = loop {
        let irq = IrqGuard::new();
        if percpu::index() != other {
            break irq;
        }
        drop(irq);
        sleep_ms(1);
    };
    MAY.store(true, Ordering::SeqCst);
    while !HAS.load(Ordering::SeqCst) {
        tlb::serve();
        cpu::pause();
    }
    panic!("crash requested while another processor is in the middle of the scheduler's work");
}
