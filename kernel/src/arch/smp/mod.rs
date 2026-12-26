//! Several processors: starting the others, halting them, and having all of them
//! do something.
//!
//! The processor that the firmware has started the kernel on is number 0. It does
//! the whole start of the system up to the point where there are tasks and
//! programs, and only then starts the others ([`start_all`]): what is tested
//! before that is tested in peace. From there on all are alike. Every task that is
//! not tied to a processor runs on any of them ([`crate::task`]). The first one
//! only has more to do: the interrupts of all devices arrive there, and it is the
//! one that counts the time.
//!
//! # Starting
//!
//! Which processors there are the ACPI tables say, by the IDs of their interrupt
//! controllers ([`find`]). An interrupt (INIT) puts one back to where it was when it
//! was switched on, whatever the firmware had it do, and another (STARTUP) has it
//! begin in the page of the [`Trampoline`]. They come one after the other, because
//! there is one such page. Each finds everything prepared that needs memory or a
//! lock: its record, its emergency stacks, its idle task and that one's stack. If it
//! does not come, nothing that it could hold is missing, and an INIT makes sure that
//! it does not come later. The system goes on without it.
//!
//! What a processor does on its way ([`arrive`]) is what the first one did at boot:
//! its tables, its registers, its interrupt controller. Then the two compare their
//! time-stamp counters, and it starts its timer and looks for tasks.
//!
//! # Halting
//!
//! For a shutdown or a sleep the others are asked to stop ([`park_others`]). Each
//! finishes nothing: its task goes back to those that wait for a processor, and
//! the first one, which is the last, runs it on. So nobody is stopped who holds a
//! lock that is needed yet. A processor that is halted can be started again.
//!
//! When the kernel panics there is no asking: the panic screen stops the others
//! with an interrupt that cannot be masked ([`crate::panic`]), wherever they are.

mod selftest;

use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use duffos_kcore::counters::Comparison;

use crate::arch::cpu::{self, IrqGuard};
use crate::arch::interrupts::{self, CALL_VECTOR, InterruptFrame, PARK_VECTOR, RESCHEDULE_VECTOR};
use crate::arch::percpu::{self, MAX_CPUS, State};
use crate::arch::trampoline::{Trampoline, TrampolineError};
use crate::arch::{apic, fpu, gate, gdt, idle, speculation, speed};
use crate::mm::paging::{self, MapError};
use crate::mm::stacks::{self, KernelStack};
use crate::mm::tlb;
use crate::sync::{InitCell, Mutex};
use crate::task;
use crate::time::{self, Deadline, Patience};

pub use selftest::self_test;

/// How long a processor may take from INIT to the moment it can be started.
const INIT_US: u64 = 10_000;
/// How long it is waited for before it is told a second time, which the first
/// models needed.
const STARTUP_US: u64 = 200;
/// How long a processor may take to come. On an emulator that has to share a busy
/// computer it can take a while.
const START_TIMEOUT_MS: u64 = 5_000;
/// How long the others may take to halt.
const PARK_TIMEOUT_MS: u64 = 5_000;
/// How long the others may take to call a function.
const CALL_TIMEOUT_MS: u64 = 10_000;
/// How often two counters are compared. The quickest rounds count, so there have
/// to be enough that some are quick.
const COMPARISONS: u64 = 64;
/// And how long that may go on.
const COMPARE_MS: u64 = 100;

/// One at a time works with the processors as a whole.
static AT_WORK: Mutex<()> = Mutex::new("processors", ());

/// The stack that a processor comes in on, which stays that of its idle task, for
/// every processor that has been started once.
static STACKS: [InitCell<KernelStack>; MAX_CPUS] = [const { InitCell::new() }; MAX_CPUS];

/// Notes which processors there are, by their APIC IDs. The one that this runs on is
/// among them. At most `most` are used, that one included. Returns those that would
/// have been wanted and cannot be reached.
///
/// Called once, before the first [`start_all`].
pub fn find(apic_ids: &[u32], most: usize) -> Vec<u32> {
    let own = percpu::of(0).apic_id.load(Ordering::Relaxed);
    let mut out_of_reach = Vec::new();
    let mut number = 1;
    for &id in apic_ids.iter().filter(|&&id| id != own) {
        if number >= most.min(MAX_CPUS) {
            break;
        }
        if !apic::can_reach(id) {
            out_of_reach.push(id);
            continue;
        }
        let cpu = percpu::of(number);
        cpu.apic_id.store(id, Ordering::Relaxed);
        cpu.set_state(State::Parked);
        number += 1;
    }
    out_of_reach
}

/// Why a processor does not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There is no memory for its stacks.
    NoMemory(MapError),
    /// It has not come.
    NoAnswer,
    /// It cannot do something that the first one can.
    Unlike,
    /// It needs something on every way into the kernel that the first one does not.
    Unguarded,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::NoMemory(error) => write!(f, "there is no memory for its stacks ({error})"),
            Trouble::NoAnswer => write!(f, "it did not answer within {} seconds", START_TIMEOUT_MS / 1000),
            Trouble::Unlike => f.write_str("its vector registers are not those of the first one"),
            Trouble::Unguarded => f.write_str("it needs guards against speculation that the first one does not"),
        }
    }
}

/// What became of a processor that should have started.
pub struct Outcome {
    /// Its number.
    pub cpu: usize,
    pub apic_id: u32,
    /// How far its time-stamp counter is ahead of that of the first one; or why
    /// it does not run.
    pub result: Result<i64, Trouble>,
}

/// Starts all processors that are halted, one after the other, and returns what
/// became of each. Interrupts must be enabled.
pub fn start_all() -> Result<Vec<Outcome>, TrampolineError> {
    let _at_work = AT_WORK.lock();
    let halted = |number: &usize| percpu::of(*number).state() == State::Parked;
    let mut outcomes = Vec::new();
    if !(1..MAX_CPUS).any(|number| halted(&number)) {
        return Ok(outcomes);
    }
    let trampoline = Trampoline::new()?;
    interrupts::register_handler(RESCHEDULE_VECTOR, on_look);
    interrupts::register_handler(PARK_VECTOR, on_park);
    interrupts::register_handler(CALL_VECTOR, on_call);
    // All of them get ready together, and that takes the time of one.
    for number in (1..MAX_CPUS).filter(halted) {
        apic::send_init(percpu::of(number).apic_id.load(Ordering::Relaxed));
    }
    time::delay_us(INIT_US);
    for number in (1..MAX_CPUS).filter(halted) {
        outcomes.push(Outcome {
            cpu: number,
            apic_id: percpu::of(number).apic_id.load(Ordering::Relaxed),
            result: start(number, &trampoline),
        });
    }
    Ok(outcomes)
}

/// Starts one processor, which waits for the interrupt that does it.
fn start(number: usize, trampoline: &Trampoline) -> Result<i64, Trouble> {
    let cpu = percpu::of(number);
    let apic_id = cpu.apic_id.load(Ordering::Relaxed);
    let top = equip(number).map_err(Trouble::NoMemory)?;
    trampoline.fill(arrive, top, number as u64).map_err(Trouble::NoMemory)?;
    cpu.set_state(State::Starting);

    let is_there = || cpu.state() != State::Starting;
    apic::send_startup(apic_id, trampoline.vector());
    if !wait_until(STARTUP_US, is_there) {
        apic::send_startup(apic_id, trampoline.vector());
        wait_until(START_TIMEOUT_MS * 1000, is_there);
    }
    if cpu.state() == State::Arrived {
        let ahead = compare_counters();
        time::correct_counter(number, ahead);
        // Now it may run.
        ROUND.store(LAST_ROUND, Ordering::Release);
        wait_until(START_TIMEOUT_MS * 1000, || cpu.state() == State::Running);
        // If it is late, one of the two is first here. Either it is given up and
        // does not go on, or it is on its way to its tasks. Then others reckon with
        // it from any moment on, and it must not be stopped any more.
        if !cpu.change_state(State::Arrived, State::Absent) {
            wait_until(START_TIMEOUT_MS * 1000, || percpu::running_set() & 1 << number != 0);
            return Ok(ahead);
        }
    }
    let trouble = match cpu.state() {
        State::Unlike => Trouble::Unlike,
        State::Unguarded => Trouble::Unguarded,
        _ => Trouble::NoAnswer,
    };
    // Back to where it waits to be started, for good: wherever it is, it must not
    // go on there when something else is in that place.
    apic::send_init(apic_id);
    time::delay_us(INIT_US);
    cpu.set_state(State::Absent);
    Err(trouble)
}

/// Waits `at_most_us` microseconds at the longest for `done`, and returns whether
/// it is.
fn wait_until(at_most_us: u64, done: impl Fn() -> bool) -> bool {
    let deadline = Deadline::after_us(at_most_us);
    while !done() {
        if deadline.expired() {
            return false;
        }
        cpu::pause();
    }
    true
}

/// Gives a processor what it needs to begin: its record filled in, its tables and
/// its stacks. Returns the top of the stack that it begins on. It keeps all of
/// that for good, halted or not.
fn equip(number: usize) -> Result<u64, MapError> {
    if let Some(stack) = STACKS[number].get() {
        // It has run before.
        // SAFETY: it is halted, and there is one at a time who starts processors.
        unsafe { gdt::prepare_again(number) };
        return Ok(stack.top);
    }
    let mut stacks = Vec::new();
    for pages in [task::STACK_PAGES, gdt::EMERGENCY_STACK_PAGES, gdt::EMERGENCY_STACK_PAGES, gdt::EMERGENCY_STACK_PAGES] {
        match stacks::allocate(pages) {
            Ok(stack) => stacks.push(stack),
            Err(error) => {
                stacks.into_iter().for_each(KernelStack::free);
                return Err(error);
            }
        }
    }
    let stack = stacks[0];
    // SAFETY: the processor has not been started yet, and there is one at a time
    // who starts processors. The stacks are never given back.
    unsafe { gdt::prepare(number, [stacks[1].top, stacks[2].top, stacks[3].top]) };
    if gate::is_used() {
        // SAFETY: as above; it loads the table of interrupts that goes with this one before
        // it runs anything.
        if let Err(error) = unsafe { gate::prepare(number) } {
            stacks.into_iter().for_each(KernelStack::free);
            return Err(error);
        }
    }
    task::add_idle_task(number, stack);
    let _ = STACKS[number].set(stack);
    Ok(stack.top)
}

/// The first code of a processor in 64-bit mode, on the tables of the kernel and on
/// the stack of its idle task. Interrupts are masked.
///
/// It must take no lock before it is said to run: until then the first processor may
/// give it up at any moment.
extern "sysv64" fn arrive(number: u64) -> ! {
    let number = number as usize;
    // SAFETY: interrupts are masked, `equip` has prepared the tables for this
    // number, and nobody else has it.
    unsafe { gdt::load(number) };
    // From here on it knows which one it is.
    interrupts::load();
    // SAFETY: the kernel activated its tables at boot, and this code and stack are
    // mapped by them: they are the ones that it came here with.
    unsafe { paging::activate_on_this_cpu() };
    cpu::protect_from_programs();
    let guarded = speculation::join();
    let own = percpu::this();
    let alike = fpu::join_this_cpu();
    apic::init_this_cpu();
    if !alike || !guarded {
        own.set_state(if alike { State::Unguarded } else { State::Unlike });
        cpu::halt_forever();
    }
    ROUND.store(0, Ordering::Relaxed);
    ANSWERED.store(0, Ordering::Relaxed);
    own.set_state(State::Arrived);
    answer_comparisons();

    if !own.change_state(State::Arrived, State::Running) {
        // It took too long, and has been given up.
        cpu::halt_forever();
    }
    time::start_on_this_cpu();
    idle::join();
    speed::join();
    tlb::start_answering();
    // Somebody may have panicked a moment ago, and not have known of this one.
    crate::panic::stop_for_another();
    task::run_idle_task()
}

/// The round in which counters are compared: a number that the first processor
/// writes, and that the other one writes into [`ANSWERED`] when it has looked at its
/// own counter ([`THERE`]).
static ROUND: AtomicU64 = AtomicU64::new(0);
static ANSWERED: AtomicU64 = AtomicU64::new(0);
static THERE: AtomicU64 = AtomicU64::new(0);
/// Ends the comparison.
const LAST_ROUND: u64 = u64::MAX;

/// The time-stamp counter, after everything that comes before this in the program:
/// the processor may otherwise read it earlier.
fn counter_now() -> u64 {
    cpu::fence_before_msr();
    cpu::rdtsc()
}

/// The first processor's side: how far the counter of the other one is ahead.
fn compare_counters() -> i64 {
    let mut comparison = Comparison::new();
    let deadline = Deadline::after_ms(COMPARE_MS);
    for round in 1..=COMPARISONS {
        // An interrupt in between would only make the round a long one.
        let before = counter_now();
        ROUND.store(round, Ordering::SeqCst);
        while ANSWERED.load(Ordering::SeqCst) != round {
            if deadline.expired() {
                return comparison.difference();
            }
            cpu::pause();
        }
        let after = counter_now();
        comparison.saw(before, THERE.load(Ordering::Relaxed), after);
    }
    comparison.difference()
}

/// The other side.
fn answer_comparisons() {
    let mut answered = 0;
    loop {
        let round = ROUND.load(Ordering::SeqCst);
        if round == LAST_ROUND {
            return;
        }
        if round != answered {
            THERE.store(counter_now(), Ordering::Relaxed);
            ANSWERED.store(round, Ordering::SeqCst);
            answered = round;
        }
        cpu::pause();
    }
}

/// Tells a processor that there is a task for it. The caller has written that into
/// its record.
pub fn have_it_look(number: usize) {
    apic::send(percpu::of(number).apic_id.load(Ordering::Relaxed), RESCHEDULE_VECTOR);
}

/// Nothing to do here: on the way out of every interrupt a processor looks whether
/// it should go on with another task.
fn on_look(_frame: &mut InterruptFrame) {}

/// Its idle task halts this processor ([`park`]), and that is the one the
/// scheduler chooses now.
fn on_park(_frame: &mut InterruptFrame) {
    task::withdraw();
}

/// What [`on_each`] has called, as an address.
static FUNCTION: AtomicUsize = AtomicUsize::new(0);
/// The processors that have not called it yet, a bit for each.
static TO_CALL: AtomicU64 = AtomicU64::new(0);

/// Has every processor that runs call `f`, this one included, with interrupts
/// masked. Comes back when all have. Interrupts must be enabled, and no spin lock
/// may be held: the others may want it.
pub fn on_each(f: fn()) {
    let _at_work = AT_WORK.lock();
    {
        // The task stays on this processor meanwhile.
        let _irq = IrqGuard::new();
        f();
        let others = percpu::running_set() & !(1 << percpu::index());
        FUNCTION.store(f as usize, Ordering::Relaxed);
        // The bits make the rest valid.
        TO_CALL.store(others, Ordering::Release);
        for (_, cpu) in percpu::running().filter(|(number, _)| others & 1 << number != 0) {
            apic::send(cpu.apic_id.load(Ordering::Relaxed), CALL_VECTOR);
        }
    }
    let mut patience = Patience::of_ms(CALL_TIMEOUT_MS);
    while TO_CALL.load(Ordering::Acquire) != 0 {
        assert!(!patience.is_over(), "processors {:#x} do not do what all were told to", TO_CALL.load(Ordering::Relaxed));
        cpu::pause();
    }
}

fn on_call(_frame: &mut InterruptFrame) {
    let own = 1 << percpu::index();
    if TO_CALL.load(Ordering::Acquire) & own == 0 {
        return;
    }
    // SAFETY: while this processor has not cleared its bit, what is stored is the
    // address of the function that `on_each` was given.
    let f: fn() = unsafe { core::mem::transmute(FUNCTION.load(Ordering::Relaxed)) };
    f();
    TO_CALL.fetch_and(!own, Ordering::Release);
}

/// Halts all processors but the first one. Each stops at the next moment at which
/// its task can be interrupted, and all tasks go on on the first one, that of the
/// caller with them. Returns how many have halted, and the numbers of those that did
/// not in time.
///
/// Interrupts must be enabled: one of the others may be waiting for a task here.
pub fn park_others() -> (usize, Vec<usize>) {
    let _at_work = AT_WORK.lock();
    let others: Vec<usize> = percpu::running().map(|(number, _)| number).filter(|&number| number != 0).collect();
    for &number in &others {
        percpu::of(number).set_state(State::Parking);
        apic::send(percpu::of(number).apic_id.load(Ordering::Relaxed), PARK_VECTOR);
    }
    let still_runs = |number: &usize| percpu::of(*number).state() == State::Parking;
    wait_until(PARK_TIMEOUT_MS * 1000, || !others.iter().any(still_runs));
    let late: Vec<usize> = others.iter().copied().filter(still_runs).collect();
    (others.len() - late.len(), late)
}

/// Halts this processor, which was told to, until it is started again. Called by its
/// idle task, with interrupts masked and nothing held.
pub fn park() -> ! {
    apic::timer_stop();
    tlb::stop_answering();
    // A sleep may take the power away from it.
    cpu::write_back_caches();
    percpu::this().set_state(State::Parked);
    cpu::halt_forever()
}
