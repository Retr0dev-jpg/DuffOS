//! Synchronization primitives.
//!
//! A [`SpinLock`] is for short work on shared data. It masks interrupts while
//! it is held, so that neither an interrupt handler nor another task of this
//! processor can come to the same data in the middle of it; another processor
//! that wants the lock goes round in a circle until it is free, which is soon.
//!
//! Work that takes long, above all disk access, is serialized by a [`Mutex`]
//! instead, which leaves interrupts enabled: a task that finds it taken lets
//! the other tasks run until it is free ([`duffos_kcore::holder`]). Meanwhile
//! whoever holds it is as urgent as the most urgent of those who wait
//! ([`duffos_kcore::sched`]).
//!
//! # Who holds it
//!
//! Every lock knows its holder: a spin lock the processor, a mutex the task.
//! Whoever wants a lock that it holds already would wait for itself, and is
//! stopped with a kernel panic that names the lock instead of hanging without
//! a word. So is a processor that waits for a spin lock for longer than anybody
//! may hold one.
//!
//! # The order
//!
//! Whoever holds one lock and wants another can only be sure to get it if
//! everybody takes the two in the same order. This is the order; [`RULES`] has
//! it as the builds for tests check it.
//!
//! * Every mutex comes before every spin lock. With a spin lock held interrupts
//!   are masked, and nobody waits for a mutex then: the one who holds it may
//!   need this very processor.
//! * The programs, from many to one: the list of those with a window
//!   (`programs`), the list of all (`programs-outside`), the ones a program
//!   started (`program-children`), its memory (`program-memory`), the pixels of
//!   its window (`window-surface`). Before all of these comes the turn of a thread at
//!   having something long kept for its program (`program-long-data`): it is taken
//!   first of all in a call, and the file system is asked and programs are started
//!   in it. That goes for the list of what programs share (`shared-parts`) as well, with which only
//!   memory is taken.
//! * The memory of a program before the partition that a part of it is moved to (`swap`), and that
//!   before its disk. A page comes back for whoever wants to read it, and that may be somebody who has
//!   the pixels of a window. Nobody who has a disk wants memory of a program. Which places on the
//!   partition are free (`swap-slots`) is looked up for a moment, and no disk is waited for with that.
//! * The processors as a whole (`processors`): who starts or halts them, or has
//!   each of them do something, holds nothing else, since others may want it
//!   before they come to that. But for one lock that nobody wants for anything else: who
//!   finds out how they can rest (`processor-rests`) asks the firmware (`acpi`) and then
//!   tells each of them.
//! * What is stored, from what it means to where it lies: the writing of the
//!   registry (`registry-file`) before what is in it (`registry`), and before
//!   that, too, the telling of what has changed in it (`settings-told`, and `clock-settings`
//!   for the zone of the clock); a file
//!   system (`root-volume`) before a disk (`disk`), and the memory of a program
//!   before that too. The same goes for the volumes beside that one (`volume`), of which
//!   nobody has two at once, nor one together with the root; whoever finds out what is
//!   on the disks (`volume-look`) or uses such a volume may look into the table of them
//!   (`volume-table`), and nobody goes the other way. Two disks are never held at once. A
//!   disk comes before the controller that it shares with others (`nvme`). Whoever asks the
//!   firmware for something (`firmware`) writes that to a file first, and who asks for
//!   something at the next start (`next-start`) writes to a disk or asks the firmware.
//! * Files that are open: whoever reads through a handle keeps the place it is at
//!   (`file-position`) until he has moved it on. Meanwhile he uses the volume, and then the memory
//!   of the program. Which files are open (`open-files`) is looked up with a volume in the hand
//!   and with nothing after it. The handles of a program (`program-handles`) are looked at with
//!   nothing else.
//! * The users: who looks at a password (`users-check`) counts the wrong ones, which changes the
//!   list of them (`users-change`). With that held files are moved and settings change hands, so
//!   it comes before the registry and the volume. Before it comes the turn at the folders of the
//!   users (`users-files`), which lasts as long as the files of somebody who goes are deleted: in
//!   that time others may change the list. Who is signed in (`users`) is looked up for a
//!   moment, with any of these held.
//! * What opens the encrypted disk (`disk-lock`): whoever changes it counts the wrong passwords
//!   (`disk-tries`) and writes to the disk with that held.
//! * The tables of the firmware (`acpi`) before everything their programs reach:
//!   the configuration of the PCI devices (`pci-config`), the clock
//!   (`cmos-ports`), the events of the embedded controller (`acpi-events`), the
//!   page tables. Whoever has it runs a program that nobody
//!   here has seen, so nothing else is asked for meanwhile.
//! * USB: the devices (`usb-ports`) before the list of the disks (`disks`),
//!   since a stick that is plugged in becomes one, and before a disk; a disk before the
//!   way to its device (`usb-line`), which the cards in one reader share, and that before what
//!   moves the data (`usb-control`, then `usb-commands`,
//!   then the spin lock `usb`). What has become of a stick (`usb-disk`) comes in between,
//!   for the task that puts it into the list and the one that takes it out again. That one
//!   clears the table of the volumes (`volume-table`) as well, and waits for no volume.
//!   A headset that is plugged in is handed to the task that mixes (`sound-devices`), which
//!   is started for it if there is none (`sound-task`). That task asks no such device for anything:
//!   the headset has a task of its own for it, and what the two have to say to each other
//!   (`usb-sound`) is looked at with nothing else. An adapter for Bluetooth goes to its task the same way
//!   (`bluetooth-task`, `bluetooth-adapters`).
//! * Among the spin locks: a driver, what it keeps about keyboards and mice, the
//!   queue it hands their input to, the scheduler (`usb`, `usb-input`,
//!   `input-queue`, `scheduler`; `ps2` hands to the queue as well, and so does what is
//!   connected by Bluetooth, `paired-input`). What an adapter for Bluetooth says is put away
//!   (`bluetooth-mail`) with `usb` held. The threads of
//!   a program (`program-threads`) before the scheduler, too: as long as nobody
//!   changes them, the level of each is given to the right task. Its windows
//!   (`program-windows`) come in between: one of them may be in front. Who gets which interrupt,
//!   before the controller that is told so (`interrupts`, `io-apic`). And the
//!   log, the heap, the page tables, the frames (`klog-ring`, `kernel-heap`,
//!   `page-tables`, `frame-allocator`). Memory may be wanted with nearly any
//!   other lock held, so what comes after the heap comes after everything.
//!
//! A line for the log may be written with any lock held, too, so the right to
//! show lines (`log-printer`) comes after every other mutex. Mostly nobody waits
//! for it: who finds it taken goes on, and leaves the line to the one who has
//! it. Only a task that writes more than can be shown does, and it may have
//! other mutexes in its hands then. Whoever has the right wants none of them, and
//! takes no more than a few spin locks for a moment ([`crate::klog`]).
//!
//! Many locks stand in no line of it: nothing else is taken while they are held,
//! or only memory. The builds for tests (`test-mirror`) learn the place of each
//! the first time it is taken with another one held, and whoever comes from the
//! other side later is stopped ([`watch`]). All test scenarios but a few run
//! with such a build, which finds the deadlocks that one processor could never
//! show. A lock that is held while others are taken belongs in here all the
//! same: then its place is known before anybody gets it wrong.
//!
//! # After a panic
//!
//! The one processor that is left never goes back to what it was doing, and the
//! others are halted for good. So nobody who holds a lock ever comes back for what
//! is behind it, and [`SpinLock::break_open`] and [`Mutex::break_open`] make it free.
//! That is for the few things a panic still needs, which can be put in order again
//! whatever became of them, above all the disk ([`crate::crash`]). What the scheduler has
//! noted cannot: a panic only reads there which task it was in
//! ([`SpinLock::take_after_panic`]), and has nobody wait or go on.
//!
//! # Waiting with interrupts masked
//!
//! One processor may ask another with an interrupt to forget pages that were
//! taken away, and wait for the answer ([`crate::mm::tlb`]). A loop that waits
//! with interrupts masked keeps the answer back, and what it waits for may
//! need it. So such a loop calls [`tlb::serve`] in every round, or is over
//! after a moment whatever happens.

#[cfg(feature = "test-mirror")]
mod watch;
#[cfg(not(feature = "test-mirror"))]
#[path = "unwatched.rs"]
mod watch;
mod selftest;
mod signal;
mod waitlist;

use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use duffos_kcore::holder::Holder;

use crate::arch::cpu::{self, IrqGuard};
use crate::arch::percpu::{self, PerCpu};
use crate::mm::tlb;
use crate::panic;
use crate::task;
use crate::time::{self, Patience};

pub use selftest::self_test;
pub use signal::Signal;
pub use waitlist::WaitList;
#[cfg(feature = "test-mirror")]
pub use watch::Held;
use watch::Watch;
pub use watch::{check_nothing_held, start_watch, stop_watch, watched};

/// The order of the locks, as the head of this file explains it: in each line,
/// the lock that is taken first stands first. The names are those the locks are
/// made with.
#[cfg(feature = "test-mirror")]
const RULES: [&[&str]; 42] = [
    &["program-long-data", "programs", "programs-outside", "program-children", "program-memory", "window-surface"],
    &["program-long-data", "shared-parts"],
    &["program-memory", "window-surface", "swap", "disk", "nvme"],
    &["program-memory", "swap-slots"],
    &["registry-file", "registry"],
    &["settings-told", "registry"],
    &["clock-settings", "registry"],
    &["registry-file", "root-volume", "disk", "nvme"],
    &["volume-look", "volume", "volume-table"],
    &["volume-look", "volume", "disk"],
    &["file-position", "root-volume", "open-files"],
    &["file-position", "volume", "open-files"],
    &["file-position", "program-memory"],
    &["next-start", "firmware", "root-volume"],
    &["next-start", "disks"],
    &["next-start", "disk"],
    &["users-check", "users-change", "registry-file", "users"],
    &["users-files", "users-change"],
    &["users-change", "settings-told"],
    &["users-change", "root-volume"],
    &["disk-lock", "disk-tries"],
    &["disk-lock", "disk"],
    &["processor-rests", "acpi"],
    &["processor-rests", "processors"],
    &["acpi", "pci-config"],
    &["acpi", "cmos-ports"],
    &["acpi", "acpi-events"],
    &["usb-ports", "usb-disk", "disks"],
    &["usb-ports", "volume-table"],
    &["usb-ports", "disk", "usb-line", "usb-control", "usb-commands", "usb"],
    &["usb-ports", "sound-task", "sound-devices"],
    &["usb-ports", "bluetooth-task", "bluetooth-adapters"],
    &["usb-ports", "usb-interfaces"],
    &["usb-setup", "usb-control"],
    &["usb", "usb-input", "input-queue", "scheduler"],
    &["usb", "bluetooth-mail"],
    &["paired-input", "input-queue"],
    &["firewall-callers", "firewall-programs", "firewall-rules"],
    &["ps2", "input-queue"],
    &["program-threads", "program-windows", "scheduler"],
    &["interrupts", "io-apic"],
    &["klog-ring", "kernel-heap", "page-tables", "frame-allocator"],
];

/// How long a processor waits for a spin lock before it gives up hope. What
/// is done under one takes a thousandth of that at most.
const PATIENCE_MS: u64 = 10_000;

/// What the field for the holder of a spin lock says while nobody holds it.
/// Otherwise it has the number of the processor plus one.
const FREE: u32 = 0;

/// Number of [`SpinLock`]s that are held on this processor. The scheduler uses
/// it to catch a task switch inside a critical section. Interrupts must be
/// masked.
pub fn spin_locks_held() -> usize {
    percpu::this().spin_locks.load(Ordering::Relaxed)
}

/// Interrupt-masking mutual exclusion lock for short critical sections.
///
/// Code holding the lock must not block or switch tasks.
pub struct SpinLock<T> {
    name: &'static str,
    /// Number of the processor that holds the lock, plus one.
    holder: AtomicU32,
    watch: Watch,
    value: UnsafeCell<T>,
}

// SAFETY: access to the inner value is serialized by `holder`, and interrupts
// are masked meanwhile, so sharing the lock between contexts is sound for
// `Send` data.
unsafe impl<T: Send> Sync for SpinLock<T> {}
// SAFETY: the lock owns its value.
unsafe impl<T: Send> Send for SpinLock<T> {}

impl<T> SpinLock<T> {
    /// Creates an unlocked lock. `name` is used in reports, and is its place in
    /// the order of the locks.
    pub const fn new(name: &'static str, value: T) -> Self {
        Self {
            name,
            holder: AtomicU32::new(FREE),
            watch: Watch::new(),
            value: UnsafeCell::new(value),
        }
    }

    /// Acquires the lock, masking interrupts until the guard is dropped.
    ///
    /// # Panics
    ///
    /// Panics if this processor holds the lock already, and if another one
    /// does not let go of it for [`PATIENCE_MS`]. Builds for tests also panic
    /// if the lock comes before one that is held.
    #[track_caller]
    pub fn lock(&self) -> SpinGuard<'_, T> {
        let irq = IrqGuard::new();
        let number = percpu::index();
        let me = number as u32 + 1;
        if self.holder.compare_exchange(FREE, me, Ordering::Acquire, Ordering::Relaxed).is_err() {
            wait_for_spin_lock(self.name, &self.holder, me, &self.watch);
        }
        let cpu = percpu::of(number);
        self.watch.spin_lock_wanted(self.name, cpu);
        self.taken(cpu, irq)
    }

    /// Acquires the lock if it is free.
    pub fn try_lock(&self) -> Option<SpinGuard<'_, T>> {
        let irq = IrqGuard::new();
        let number = percpu::index();
        self.holder
            .compare_exchange(FREE, number as u32 + 1, Ordering::Acquire, Ordering::Relaxed)
            .ok()?;
        Some(self.taken(percpu::of(number), irq))
    }

    /// Makes the lock free although its holder has not let go of it, for the path
    /// of a panic. Nothing happens unless nobody but the caller is left.
    pub fn break_open(&self) {
        if panic::is_alone() {
            self.holder.store(FREE, Ordering::Release);
        }
    }

    /// Acquires the lock like [`SpinLock::try_lock`], for the path of a panic, and also
    /// if one of the processors that were stopped for that has it. That one may have
    /// been in the middle of a change, so the caller has to want something that only its
    /// own processor changes. `None` if this processor has the lock itself, or if not
    /// everybody else has stopped.
    pub fn take_after_panic(&self) -> Option<SpinGuard<'_, T>> {
        let _irq = IrqGuard::new();
        if self.holder.load(Ordering::Relaxed) != percpu::index() as u32 + 1 {
            self.break_open();
        }
        self.try_lock()
    }

    /// Keeps the books about the lock, which `cpu` holds by now.
    fn taken(&self, cpu: &'static PerCpu, irq: IrqGuard) -> SpinGuard<'_, T> {
        // Only this processor writes to its record, so adding one need not be
        // one step for the others.
        cpu.spin_locks.store(cpu.spin_locks.load(Ordering::Relaxed) + 1, Ordering::Relaxed);
        self.watch.spin_lock_taken(self.name, cpu);
        SpinGuard { lock: self, cpu, _irq: irq }
    }
}

/// Waits until the spin lock with the holder `holder` is free, and makes it
/// that of `me`. Outside of [`SpinLock::lock`], which stands in place wherever
/// it is used, and rarely needs this.
#[cold]
#[inline(never)]
#[track_caller]
fn wait_for_spin_lock(name: &'static str, holder: &AtomicU32, me: u32, watch: &Watch) {
    if holder.load(Ordering::Relaxed) != me {
        // Before the wait: after it nobody would be left to say it.
        watch.spin_lock_wanted(name, percpu::this());
    }
    while let Err(other) = holder.compare_exchange(FREE, me, Ordering::Acquire, Ordering::Relaxed) {
        if other == me {
            panic!("deadlock: lock '{name}' acquired while already held");
        }
        // The patience is with this holder. When another one was faster in
        // taking the lock, it begins anew: where many want it, somebody may
        // stand in line for long without anything being wrong.
        let mut patience = Patience::of_ms(PATIENCE_MS);
        loop {
            // The one who holds the lock may want something of this processor.
            tlb::serve();
            cpu::pause();
            if holder.load(Ordering::Relaxed) != other {
                break;
            }
            if patience.is_over() {
                panic!(
                    "deadlock: lock '{name}' has been held by processor {} for {} seconds",
                    other - 1,
                    PATIENCE_MS / 1000
                );
            }
        }
    }
}

/// Guard returned by [`SpinLock::lock`].
pub struct SpinGuard<'a, T> {
    lock: &'a SpinLock<T>,
    /// The processor that holds the lock. It stays the same one: with
    /// interrupts masked the task cannot be moved.
    cpu: &'static PerCpu,
    // Dropped after `Drop::drop` released the lock, restoring the interrupt
    // flag last.
    _irq: IrqGuard,
}

impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.watch.spin_lock_released(self.cpu);
        self.cpu.spin_locks.store(self.cpu.spin_locks.load(Ordering::Relaxed) - 1, Ordering::Relaxed);
        self.lock.holder.store(FREE, Ordering::Release);
    }
}

/// Mutual exclusion lock for long critical sections, such as disk access.
///
/// Interrupts stay enabled while the lock is held, so the timer keeps ticking
/// during slow operations. In exchange nobody may wait for the lock in an
/// interrupt handler, nor while a [`SpinLock`] is held.
pub struct Mutex<T> {
    name: &'static str,
    /// The task that holds the lock, and those that wait for it.
    holder: Holder,
    watch: Watch,
    value: UnsafeCell<T>,
}

// SAFETY: `holder` gives one task at a time access to the value.
unsafe impl<T: Send> Sync for Mutex<T> {}
// SAFETY: the lock owns its value.
unsafe impl<T: Send> Send for Mutex<T> {}

impl<T> Mutex<T> {
    /// Creates an unlocked lock. `name` is used in reports, and is its place in
    /// the order of the locks.
    pub const fn new(name: &'static str, value: T) -> Self {
        Self {
            name,
            holder: Holder::new(),
            watch: Watch::new(),
            value: UnsafeCell::new(value),
        }
    }

    /// Acquires the lock, waiting for the current holder if there is one.
    ///
    /// # Panics
    ///
    /// Panics if the calling task holds the lock already, or if the lock is
    /// held and interrupts are masked: in both cases the holder could never
    /// run again to release it. Builds for tests also panic if the lock comes
    /// before one that is held, and if a spin lock is.
    #[track_caller]
    pub fn lock(&self) -> MutexGuard<'_, T> {
        let me = task::current().index();
        if !self.holder.take(me) {
            if self.holder.task() == Some(me) {
                panic!("deadlock: lock '{}' acquired by the task that already holds it", self.name);
            }
            // Before the wait: after it nobody would be left to say it.
            self.watch.mutex_wanted(self.name);
            if !cpu::interrupts_enabled() {
                panic!("deadlock: lock '{}' is held and interrupts are masked", self.name);
            }
            self.wait(me, None);
        }
        self.watch.mutex_wanted(self.name);
        self.taken()
    }

    /// Acquires the lock if it is free. Never waits, so an interrupt handler
    /// may do it, and code that holds a [`SpinLock`]; both have to let go of it
    /// again before they are done, like of everything else.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        self.holder.take(task::current().index()).then(|| self.taken())
    }

    /// Whether the calling task has the lock.
    pub fn is_mine(&self) -> bool {
        self.holder.task() == Some(task::current().index())
    }

    /// Acquires the lock like [`Self::lock`], but gives up if the holder
    /// has not released it after `timeout_ms` milliseconds. For the shutdown
    /// sequence, which must get on even if a task hangs while holding a lock.
    pub fn lock_timeout(&self, timeout_ms: u64) -> Option<MutexGuard<'_, T>> {
        let me = task::current().index();
        if !self.holder.take(me) {
            let until = time::ticks().saturating_add(timeout_ms.div_ceil(time::MS_PER_TICK));
            if !cpu::interrupts_enabled() || !self.wait(me, Some(until)) {
                return None;
            }
        }
        Some(self.taken())
    }

    /// Waits until the calling task `me` has the lock, or until the tick `until` if
    /// there is one. Returns whether it has it.
    #[cold]
    fn wait(&self, me: usize, until: Option<u64>) -> bool {
        /// How often the task looks before it rests. That is a few microseconds, and
        /// more than most mutexes are held for.
        const LOOKS: usize = 64;
        let mut misses = 0;
        loop {
            // If this processor is the only one, nobody lets go of it meanwhile.
            let looks = if percpu::running_count() == 1 { 1 } else { LOOKS };
            for _ in 0..looks {
                if self.holder.take(me) {
                    return true;
                }
                cpu::pause();
            }
            if until.is_some_and(|until| time::ticks() >= until) {
                task::give_up(&self.holder);
                return false;
            }
            if task::wait_for(&self.holder, misses, until) {
                return true;
            }
            misses += 1;
        }
    }

    /// Makes the lock free although its holder has not let go of it, for the path
    /// of a panic. Nothing happens unless nobody but the caller is left.
    pub fn break_open(&self) {
        if panic::is_alone() {
            self.holder.forget();
        }
    }

    /// Keeps the books about the lock, which the calling task holds by now.
    fn taken(&self) -> MutexGuard<'_, T> {
        self.watch.mutex_taken(self.name);
        MutexGuard { lock: self, _not_send: PhantomData }
    }
}

/// Guard returned by [`Mutex::lock`].
pub struct MutexGuard<'a, T> {
    lock: &'a Mutex<T>,
    /// The lock is that of the task that took it, which has to release it.
    _not_send: PhantomData<*const ()>,
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves exclusive access.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.watch.mutex_released();
        if !self.lock.holder.let_go() {
            // At the end of a shutdown interrupts are masked for good, and whoever waits
            // never runs again. The lock must be free then for the one who still does.
            task::let_go(&self.lock.holder, cpu::interrupts_enabled());
        }
    }
}

const CELL_EMPTY: u8 = 0;
const CELL_WRITING: u8 = 1;
const CELL_READY: u8 = 2;

/// A value that is written once during boot and read-only afterwards.
pub struct InitCell<T> {
    state: AtomicU8,
    value: UnsafeCell<MaybeUninit<T>>,
}

// SAFETY: the value is written exactly once, guarded by `state`, and only
// shared references are handed out afterwards.
unsafe impl<T: Send + Sync> Sync for InitCell<T> {}

impl<T> InitCell<T> {
    /// Creates an empty cell.
    pub const fn new() -> Self {
        Self {
            state: AtomicU8::new(CELL_EMPTY),
            value: UnsafeCell::new(MaybeUninit::uninit()),
        }
    }

    /// Stores the value. Returns it back if the cell was already initialized.
    pub fn set(&self, value: T) -> Result<(), T> {
        if self
            .state
            .compare_exchange(CELL_EMPTY, CELL_WRITING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(value);
        }
        // SAFETY: the state transition above gives this call exclusive access
        // and no reader sees the value before the state becomes READY.
        unsafe { (*self.value.get()).write(value) };
        self.state.store(CELL_READY, Ordering::Release);
        Ok(())
    }

    /// Returns the value if it has been set.
    pub fn get(&self) -> Option<&T> {
        if self.state.load(Ordering::Acquire) == CELL_READY {
            // SAFETY: READY means the value is initialized and never changes.
            Some(unsafe { (*self.value.get()).assume_init_ref() })
        } else {
            None
        }
    }
}

/// Storage for data structures that are handed to the CPU itself (descriptor
/// tables, interrupt stacks).
///
/// The contents are written before the hardware is told about them, by one
/// processor with interrupts masked, and afterwards mostly the hardware reads
/// them; what is written later belongs to one processor, which does it alone.
/// The cell only gives out a raw pointer; every dereference documents why it
/// is sound.
#[repr(transparent)]
pub struct HardwareCell<T>(UnsafeCell<T>);

// SAFETY: see the type documentation; all access goes through raw pointers
// whose users uphold the single-writer rule.
unsafe impl<T> Sync for HardwareCell<T> {}

impl<T> HardwareCell<T> {
    /// Wraps a value.
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// Raw pointer to the contents.
    pub const fn get(&self) -> *mut T {
        self.0.get()
    }
}
