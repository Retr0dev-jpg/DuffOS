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
//! There is one CPU, so the scheduler's data is protected by a lock that
//! masks interrupts, and a task switch always happens with interrupts
//! masked. The kernel is built without floating-point or vector
//! instructions, so the registers that the calling convention makes the
//! callee preserve are the whole state of a task.

use alloc::boxed::Box;
use core::arch::global_asm;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::arch::cpu::{self, IrqGuard};
use crate::arch::gdt;
use crate::mm::paging::MapError;
use crate::mm::stacks::{self, KernelStack};
use crate::sync::{self, SpinLock};
use crate::time;
use crate::util::FixedString;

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
    /// On the CPU.
    Running,
    /// Waiting for [`wake`] or for its timeout.
    Blocked,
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
    /// The stack pointer the task was switched away with.
    rsp: u64,
    /// `None` for the boot task, which keeps the stack it booted on.
    stack: Option<KernelStack>,
    /// Taken by the task when it runs for the first time.
    entry: Option<Entry>,
    /// Physical address of the top-level page table of a program; zero for
    /// all other tasks, which run with the one they find loaded.
    root: u64,
    /// For a program: where it starts in ring 3 once `entry` has returned.
    user: Option<UserEntry>,
    /// A wake-up arrived while the task was not waiting. Its next wait
    /// returns at once, so a wake-up between "nothing to do" and "wait" is
    /// not lost.
    wake_pending: bool,
    /// The tick at which a wait with a timeout ends.
    wake_at: Option<u64>,
    /// How long the task has had the CPU, in cycles of the time-stamp
    /// counter, up to the last time it was switched away from.
    cpu_time: u64,
}

struct Scheduler {
    /// Boxed so that a task stays where it is while it is switched away from.
    tasks: [Option<Box<Task>>; MAX_TASKS],
    /// Slot of the task on the CPU.
    current: usize,
    /// Slot of the idle task, once [`init`] has run.
    idle: Option<usize>,
    /// The time-stamp counter at the last task switch.
    switched_at: u64,
}

static SCHEDULER: SpinLock<Scheduler> = SpinLock::new(
    "scheduler",
    Scheduler {
        tasks: [const { None }; MAX_TASKS],
        current: 0,
        idle: None,
        switched_at: 0,
    },
);

/// Set when another task should get the CPU as soon as the interrupt that
/// noticed it has been handled.
static RESCHEDULE: AtomicBool = AtomicBool::new(false);
/// Slot of the task on the CPU, for readers that cannot take the lock.
static CURRENT: AtomicUsize = AtomicUsize::new(0);
/// Counts all task switches.
static SWITCHES: AtomicUsize = AtomicUsize::new(0);

// The task switch. System V calling convention: the first argument (RDI) is
// where to store the stack pointer of the task that is leaving, the second
// (RSI) is the stack pointer of the task that takes over. Everything a task
// needs to continue is on its stack: the registers the callee must preserve,
// and the return address of the call that switched away from it.
global_asm!(
    r#"
    .text
    .p2align 4
    .global duffos_switch_context
    duffos_switch_context:
        push rbp
        push rbx
        push r12
        push r13
        push r14
        push r15
        mov [rdi], rsp
        mov rsp, rsi
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbx
        pop rbp
        ret
    "#
);

unsafe extern "sysv64" {
    /// See the assembly above.
    fn duffos_switch_context(save_rsp: *mut u64, load_rsp: u64);
}

// The way out of the kernel for a task that is a program. System V calling
// convention: the address of the first instruction (RDI), the stack pointer
// (RSI) and the value for the program's first argument register (RDX). The
// frame is the one an interrupt from ring 3 would have left, so `iretq`
// "returns" to a place the CPU has never been: ring 3, with interrupts on.
// Every register the program could read is set, so that nothing of the
// kernel's leaks out.
global_asm!(
    r#"
    .text
    .p2align 4
    .global duffos_enter_user
    duffos_enter_user:
        push {user_data}
        push rsi
        push 0x202
        push {user_code}
        push rdi
        mov rdi, rdx
        xor eax, eax
        xor ebx, ebx
        xor ecx, ecx
        xor edx, edx
        xor esi, esi
        xor ebp, ebp
        xor r8d, r8d
        xor r9d, r9d
        xor r10d, r10d
        xor r11d, r11d
        xor r12d, r12d
        xor r13d, r13d
        xor r14d, r14d
        xor r15d, r15d
        iretq
    "#,
    user_data = const gdt::USER_DATA_SELECTOR,
    user_code = const gdt::USER_CODE_SELECTOR,
);

unsafe extern "sysv64" {
    /// See the assembly above.
    fn duffos_enter_user(rip: u64, rsp: u64, argument: u64) -> !;
}

/// Why a task could not be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskError {
    /// All [`MAX_TASKS`] slots are taken.
    TooManyTasks,
    /// No memory for the stack.
    Stack(MapError),
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskError::TooManyTasks => write!(f, "all {MAX_TASKS} task slots are in use"),
            TaskError::Stack(error) => write!(f, "no stack ({error})"),
        }
    }
}

impl Scheduler {
    fn current_task(&mut self) -> Option<&mut Task> {
        self.tasks[self.current].as_deref_mut()
    }

    /// Puts a task into a free slot.
    fn add(&mut self, task: Box<Task>) -> Result<usize, Box<Task>> {
        match self.tasks.iter().position(Option::is_none) {
            Some(slot) => {
                self.tasks[slot] = Some(task);
                Ok(slot)
            }
            None => Err(task),
        }
    }

    /// Decides which task runs next. If it is another one than the current,
    /// returns what the switch to it needs.
    fn choose(&mut self) -> Option<Switch> {
        let current = self.current;
        // The first task after the current one that can run; the current one
        // itself comes last. The idle task only runs if nothing else can.
        let mut next = self.idle?;
        for offset in 1..=MAX_TASKS {
            let slot = (current + offset) % MAX_TASKS;
            if Some(slot) == self.idle {
                continue;
            }
            let runnable = match self.tasks[slot].as_deref() {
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
        let ran = now.wrapping_sub(self.switched_at);
        self.switched_at = now;
        let previous = self.tasks[current].as_deref_mut()?;
        previous.cpu_time = previous.cpu_time.wrapping_add(ran);
        if previous.state == State::Running {
            previous.state = State::Ready;
        }
        let save = &raw mut previous.rsp;
        let task = self.tasks[next].as_deref_mut()?;
        task.state = State::Running;
        let switch = Switch {
            save,
            load: task.rsp,
            root: task.root,
            kernel_stack: task.stack.map_or(0, |stack| stack.top),
        };
        self.current = next;
        CURRENT.store(next, Ordering::Relaxed);
        SWITCHES.fetch_add(1, Ordering::Relaxed);
        Some(switch)
    }
}

/// What a task switch needs to know.
struct Switch {
    /// Where to save the stack pointer of the task that leaves.
    save: *mut u64,
    /// The stack pointer of the task that takes over,
    load: u64,
    /// its top-level page table (zero: whichever is loaded),
    root: u64,
    /// and the top of its kernel stack (zero for the boot task, which is
    /// never a program).
    kernel_stack: u64,
}

/// Gives the CPU to the next task that can run, if there is one. The caller
/// has already recorded in the current task's state whether it can go on.
fn reschedule() {
    let _irq = IrqGuard::new();
    RESCHEDULE.store(false, Ordering::Relaxed);
    let switch = SCHEDULER.lock().choose();
    let Some(Switch { save, load, root, kernel_stack }) = switch else {
        return;
    };
    // A lock that masks interrupts is never held across a switch: the next
    // task would find it taken with nobody running who could release it.
    assert!(
        sync::spin_locks_held() == 0,
        "task switch while a spin lock is held"
    );
    // SAFETY: `save` points into the boxed task that is running right now,
    // which stays allocated at least until it has been switched away from
    // (`join` only frees tasks that have finished, and a finished task has
    // been switched away from for good). `load` is the stack pointer that an
    // earlier switch saved, or the frame `spawn` prepared. Interrupts are
    // masked, so nothing can run between the lock being released and the
    // switch.
    //
    // The address space changes first, if the next task is a program and
    // its own is not loaded already. Every top-level table maps the kernel
    // alike, this stack included, so the code goes on undisturbed; `root` is
    // that of a program that is alive (its address space is freed only after
    // its task has been joined). A task without one goes on with the table
    // that is loaded, which cannot go away under it: whoever frees it puts
    // the kernel's own in its place first (`paging::leave_user_root`).
    unsafe {
        if root != 0 && cpu::read_cr3() & CR3_ADDRESS != root {
            cpu::write_cr3(root);
        }
        // An interrupt that arrives while the next task is in ring 3 must
        // land on that task's kernel stack.
        gdt::set_kernel_stack(kernel_stack);
        duffos_switch_context(save, load);
    }
    // Some other task switched back to this one; `_irq` restores the
    // interrupt state this task had when it gave up the CPU.
}

/// Bits of CR3 that hold the address of the top-level page table.
const CR3_ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

/// First code of every new task: runs its entry function, then ends it. A
/// task that is a program leaves for ring 3 instead of ending.
extern "sysv64" fn task_start() -> ! {
    // The switch that got here was made with interrupts masked.
    let (entry, user) = SCHEDULER
        .lock()
        .current_task()
        .map_or((None, None), |task| (task.entry.take(), task.user));
    // SAFETY: the interrupt tables were set up long before the first task
    // was created, and no lock is held here.
    unsafe { cpu::enable_interrupts() };
    if let Some(entry) = entry {
        entry();
    }
    if let Some(user) = user {
        // SAFETY: the task was created with the address space of a program,
        // which the switch to it has loaded; the loader has put code at
        // `rip` and a stack at `rsp`, both in the program's own part. If
        // they are wrong after all, the program faults in ring 3 and is
        // ended like any other that does. Nothing on this stack is needed
        // again: the next entry into the kernel starts at its top.
        unsafe { duffos_enter_user(user.rip, user.rsp, user.argument) }
    }
    exit()
}

fn idle() {
    loop {
        // An interrupt that makes a task ready switches to it on its way out.
        // From the look on interrupts are masked until the CPU halts, so
        // that none can ask for another task in between and be slept through.
        cpu::disable_interrupts();
        if RESCHEDULE.load(Ordering::Relaxed) {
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
        rsp: 0,
        stack: None,
        entry: None,
        root: 0,
        user: None,
        wake_pending: false,
        wake_at: None,
        cpu_time: 0,
    });
    {
        let mut scheduler = SCHEDULER.lock();
        if scheduler.tasks[TaskId::KERNEL.0].is_none() {
            scheduler.tasks[TaskId::KERNEL.0] = Some(kernel);
        }
        scheduler.current = TaskId::KERNEL.0;
        scheduler.switched_at = cpu::rdtsc();
    }
    let idle = spawn("idle", idle)?;
    SCHEDULER.lock().idle = Some(idle.0);
    Ok(())
}

/// Creates a task that runs `entry` and makes it ready.
pub fn spawn(name: &str, entry: impl FnOnce() + Send + 'static) -> Result<TaskId, TaskError> {
    create(name, 0, None, Box::new(entry))
}

/// Creates the task of a program. It runs with the address space whose
/// top-level page table is at `root`: first `setup`, in the kernel, and when
/// that has returned, the program itself, from `user` on, in ring 3.
///
/// The address space must stay alive until the task has been joined.
pub fn spawn_program(
    name: &str,
    root: u64,
    user: UserEntry,
    setup: impl FnOnce() + Send + 'static,
) -> Result<TaskId, TaskError> {
    create(name, root, Some(user), Box::new(setup))
}

fn create(name: &str, root: u64, user: Option<UserEntry>, entry: Entry) -> Result<TaskId, TaskError> {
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
        rsp: frame as u64,
        stack: Some(stack),
        entry: Some(entry),
        root,
        user,
        wake_pending: false,
        wake_at: None,
        cpu_time: 0,
    });
    let added = SCHEDULER.lock().add(task);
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
    TaskId(CURRENT.load(Ordering::Relaxed))
}

/// Lets the other tasks that are ready run before the caller continues.
pub fn yield_now() {
    reschedule();
}

/// Blocks the calling task until `deadline` (a tick count) if there is one,
/// or until it is woken up.
fn block(deadline: Option<u64>) {
    let _irq = IrqGuard::new();
    {
        let mut scheduler = SCHEDULER.lock();
        if scheduler.idle.is_none() {
            // No scheduler yet: there is nobody to wait for.
            return;
        }
        let Some(task) = scheduler.current_task() else {
            return;
        };
        if task.wake_pending {
            task.wake_pending = false;
            return;
        }
        task.state = State::Blocked;
        task.wake_at = deadline;
    }
    reschedule();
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
            RESCHEDULE.store(true, Ordering::Relaxed);
        }
        State::Ready | State::Running => task.wake_pending = true,
        State::Finished => {}
    }
}

/// Whether there is a task, running or not, that has the top-level page table
/// at `root` for its own.
pub fn any_runs_with(root: u64) -> bool {
    SCHEDULER.lock().tasks.iter().flatten().any(|task| task.root == root)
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
    {
        let mut scheduler = SCHEDULER.lock();
        if let Some(task) = scheduler.current_task() {
            task.state = State::Finished;
        }
        let waiter = waiter.and_then(|id| scheduler.tasks.get_mut(id.0)).and_then(|slot| slot.as_deref_mut());
        if let Some(task) = waiter {
            match task.state {
                State::Blocked => {
                    task.state = State::Ready;
                    task.wake_at = None;
                }
                State::Ready | State::Running => task.wake_pending = true,
                State::Finished => {}
            }
        }
    }
    reschedule();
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
                Some(slot) if slot.as_deref().is_some_and(|task| task.state == State::Finished) => slot.take(),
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
        // The task on the CPU has run since the last switch as well.
        let running = if slot == scheduler.current { now.wrapping_sub(scheduler.switched_at) } else { 0 };
        tasks[slot] = Some(TaskInfo {
            id: TaskId(slot),
            name: task.name,
            activity: match task.state {
                State::Ready | State::Running => Activity::Running,
                State::Blocked => Activity::Waiting,
                State::Finished => Activity::Ended,
            },
            cpu_time: task.cpu_time.wrapping_add(running),
            idle: Some(slot) == scheduler.idle,
        });
    }
    (tasks, now)
}

/// Called by the timer interrupt: ends the waits whose time is up and asks
/// for the next task to get its turn.
pub fn on_tick(now: u64) {
    let mut scheduler = SCHEDULER.lock();
    if scheduler.idle.is_none() {
        return;
    }
    for task in scheduler.tasks.iter_mut().flatten() {
        if task.state == State::Blocked && task.wake_at.is_some_and(|at| at <= now) {
            task.state = State::Ready;
            task.wake_at = None;
        }
    }
    RESCHEDULE.store(true, Ordering::Relaxed);
}

/// Called at the end of every device interrupt: switches to another task if
/// the interrupt made that necessary.
pub fn after_interrupt() {
    if RESCHEDULE.load(Ordering::Relaxed) {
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
    Some(scheduler.current_task().map_or(TaskName::from("kernel"), |task| task.name))
}


/// Result of [`self_test`].
pub struct SelfTest {
    /// Task switches the test caused.
    pub switches: usize,
    /// Milliseconds the test took.
    pub elapsed_ms: u64,
}

/// Why [`self_test`] failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestError {
    Spawn(TaskError),
    /// Tasks that take turns voluntarily did not all get to run.
    Cooperation,
    /// A task that never gives up the CPU was not interrupted by the timer.
    Preemption,
    /// A task did not end.
    Join,
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::Spawn(error) => write!(f, "cannot create a task: {error}"),
            SelfTestError::Cooperation => f.write_str("tasks that yield to each other lost steps"),
            SelfTestError::Preemption => f.write_str("the timer does not take the CPU from a busy task"),
            SelfTestError::Join => f.write_str("a finished task was not cleaned up"),
        }
    }
}

/// Proves that tasks can be created, switched and ended before the desktop
/// depends on it: two tasks take turns, then the timer has to take the CPU
/// away from a task that never gives it up.
pub fn self_test() -> Result<SelfTest, SelfTestError> {
    const ROUNDS: usize = 100;
    static STEPS: AtomicUsize = AtomicUsize::new(0);
    static STOP: AtomicBool = AtomicBool::new(false);
    static SPINS: AtomicUsize = AtomicUsize::new(0);

    let started = time::ticks();
    let switches_before = switch_count();

    STEPS.store(0, Ordering::SeqCst);
    let worker = || {
        for _ in 0..ROUNDS {
            STEPS.fetch_add(1, Ordering::SeqCst);
            yield_now();
        }
    };
    let first = spawn("self-test 1", worker).map_err(SelfTestError::Spawn)?;
    let second = spawn("self-test 2", worker).map_err(SelfTestError::Spawn)?;
    if !join(first, 2000) || !join(second, 2000) {
        return Err(SelfTestError::Join);
    }
    if STEPS.load(Ordering::SeqCst) != 2 * ROUNDS {
        return Err(SelfTestError::Cooperation);
    }

    // A task that only stops when it is told to, or after half a second.
    STOP.store(false, Ordering::SeqCst);
    SPINS.store(0, Ordering::SeqCst);
    let spinner = spawn("self-test 3", || {
        let give_up = time::Deadline::after_ms(500);
        while !STOP.load(Ordering::SeqCst) && !give_up.expired() {
            SPINS.fetch_add(1, Ordering::Relaxed);
            core::hint::spin_loop();
        }
    })
    .map_err(SelfTestError::Spawn)?;
    let asleep = time::ticks();
    sleep_ms(3 * time::MS_PER_TICK);
    let slept = time::ticks() - asleep;
    STOP.store(true, Ordering::SeqCst);
    if !join(spinner, 2000) {
        return Err(SelfTestError::Join);
    }
    // Without preemption the sleeper only continues once the spinner has
    // given up by itself, far too late; and the spinner must have run.
    if slept > 20 || SPINS.load(Ordering::SeqCst) == 0 {
        return Err(SelfTestError::Preemption);
    }

    Ok(SelfTest {
        switches: switch_count() - switches_before,
        elapsed_ms: (time::ticks() - started) * time::MS_PER_TICK,
    })
}
