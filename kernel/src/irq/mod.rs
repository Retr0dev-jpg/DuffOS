//! Interrupts of devices: who gets which vector, and who is called when it
//! arrives.
//!
//! A driver asks for the interrupt of its device with [`attach`] and is told
//! by which [`Mode`] it comes:
//!
//! * **By message** (MSI-X, or MSI where the device has only that). The device
//!   writes a number to an address, which the chipset turns into an interrupt
//!   of the processor. It says who it was, needs no wire, and always arrives
//!   behind the data that it is about.
//! * **By a line**, a wire to an input of an I/O APIC ([`attach_line`]). The
//!   devices of the old PC have one with a number that everybody knows. Where
//!   the line of a PCI device ends is only in the ACPI method `_PRT`, which
//!   takes an interpreter to run, and the kernel has none; so for them there is
//!   no such way yet.
//! * **Not at all** ([`Mode::Polled`]). That is no failure: the driver looks at
//!   its device now and then, or all the time while it waits for it.
//!
//! The vectors 0x50 to 0x7F are given out here and nowhere else. A message has
//! one for itself; devices on the same line share one, and each is asked
//! whether it was the one. All of them go to the first processor.
//!
//! A handler runs with interrupts masked and is to be done soon: it takes from
//! the device why it interrupted, and tells a task ([`crate::sync::Signal`],
//! [`crate::task::wake`]). The interrupt is acknowledged after that. A line stays
//! as it is until the device has been heard, and would interrupt again at once
//! if it were acknowledged before.

mod selftest;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::ops::RangeInclusive;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_kcore::pci::message;

use crate::arch::ioapic::{self, IoApicError, Wiring};
use crate::arch::{cpu, percpu};
use crate::drivers::pci;
use crate::klog::{log_info, log_ok, log_warn};
use crate::mm::tlb;
use crate::sync::SpinLock;
use crate::time;

pub use selftest::self_test;

/// The vectors for devices.
pub const VECTORS: RangeInclusive<u8> = FIRST_VECTOR..=FIRST_VECTOR + SLOTS as u8 - 1;
const FIRST_VECTOR: u8 = 0x50;
/// How many there are.
const SLOTS: usize = 48;
/// How many devices can share a line.
const SHARERS: usize = 4;
/// So many interrupts in a row that no device on the line says were its own,
/// and the line is masked. Nothing would ever quieten it, and the processor
/// would do nothing else any more.
const UNCLAIMED_LIMIT: u32 = 1000;

/// What is called when an interrupt arrives, with the number the driver gave
/// along with it, for one that drives several devices. Runs with interrupts
/// masked. Returns whether the interrupt was that of its device.
pub type IrqHandler = fn(context: usize) -> bool;

/// How a device interrupts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// By message, with a table of messages.
    MsiX,
    /// By message.
    Msi,
    /// By a line that ends at this input (a global system interrupt).
    Line(u32),
    /// It does not: somebody has to look.
    Polled,
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Mode::MsiX => f.write_str("MSI-X"),
            Mode::Msi => f.write_str("MSI"),
            Mode::Line(gsi) => write!(f, "line {gsi}"),
            Mode::Polled => f.write_str("no interrupt"),
        }
    }
}

/// The ways of interrupting that a driver can use, of those its device has.
/// Some devices need to be told more before they send the messages of a table.
#[derive(Debug, Clone, Copy)]
pub struct Kinds {
    pub msi_x: bool,
    pub msi: bool,
}

/// Why a line could not be attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrqError {
    /// Every vector for devices is taken.
    NoVector,
    /// As many devices as can share the line do so already.
    TooManySharers,
    /// The number of the processor does not fit into what the I/O APIC is told.
    Unreachable,
    /// The line could not be routed.
    Route(IoApicError),
}

impl fmt::Display for IrqError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IrqError::NoVector => write!(f, "all {SLOTS} interrupt vectors for devices are taken"),
            IrqError::TooManySharers => write!(f, "{SHARERS} devices share it already"),
            IrqError::Unreachable => f.write_str("the interrupt controller has no way to address the processor"),
            IrqError::Route(error) => error.fmt(f),
        }
    }
}

/// Somebody who is called when an interrupt arrives.
struct User {
    /// What the device is, for the log.
    what: &'static str,
    handler: IrqHandler,
    context: usize,
    /// For a PCI device: how it was before it interrupted.
    before: Option<pci::Saved>,
    /// How many interrupts were its own.
    count: u64,
}

/// One vector.
struct Slot {
    /// The line it is for; `None` for a message, or if it is free.
    line: Option<Wiring>,
    users: [Option<Box<User>>; SHARERS],
    /// Interrupts in a row that nobody has claimed.
    unclaimed: u32,
    /// How many processors are at one of its handlers.
    running: u32,
}

/// All vectors, by their distance from the first. The lock is not held while a
/// handler runs.
static TABLE: SpinLock<[Slot; SLOTS]> = SpinLock::new("interrupts", [const { Slot::FREE }; SLOTS]);
/// The lines that were masked because of [`UNCLAIMED_LIMIT`], one bit for each
/// vector. Read by drivers that wait, all the time.
static GIVEN_UP: AtomicU64 = AtomicU64::new(0);

/// A place in the table: the vector and the user.
#[derive(Clone, Copy)]
struct Place {
    slot: usize,
    user: usize,
}

impl Slot {
    const FREE: Slot = Slot {
        line: None,
        users: [const { None }; SHARERS],
        unclaimed: 0,
        running: 0,
    };

    fn is_free(&self) -> bool {
        self.users.iter().all(Option::is_none)
    }

    /// Adds a user and returns its place among them.
    fn add(&mut self, user: Box<User>) -> Option<usize> {
        let free = self.users.iter().position(Option::is_none)?;
        self.users[free] = Some(user);
        Some(free)
    }

    /// Books an interrupt whose handlers have said whether it was theirs.
    /// Returns the line if it has to be given up.
    fn book(&mut self, claimed: &[bool; SHARERS]) -> Option<u32> {
        self.running -= 1;
        for (user, &claimed) in self.users.iter_mut().zip(claimed) {
            if let Some(user) = user {
                user.count += claimed as u64;
            }
        }
        if claimed.contains(&true) {
            self.unclaimed = 0;
            return None;
        }
        self.unclaimed = self.unclaimed.saturating_add(1);
        // A message, or a line that interrupts by changing, comes once and
        // does no harm: the driver has looked at the device before it arrived.
        let line = self.line.filter(|line| line.level)?;
        (self.unclaimed == UNCLAIMED_LIMIT).then_some(line.gsi)
    }
}

/// The vector of a slot.
fn vector(slot: usize) -> u8 {
    FIRST_VECTOR + slot as u8
}

/// The number of the first processor for messages and I/O APICs. There is room
/// for eight bits in both, and 255 means everybody.
fn target() -> Option<u8> {
    let id = percpu::of(0).apic_id.load(Ordering::Relaxed);
    u8::try_from(id).ok().filter(|&id| id != u8::MAX)
}

/// The interrupt of a device, as its driver has it.
#[must_use = "the driver has to know whether the device interrupts"]
pub struct Irq {
    mode: Mode,
    /// `None` if there is none.
    place: Option<Place>,
}

impl Irq {
    const NONE: Irq = Irq {
        mode: Mode::Polled,
        place: None,
    };

    /// How the device interrupts. A line may turn out not to work, so this can
    /// change to [`Mode::Polled`].
    pub fn mode(&self) -> Mode {
        let given_up = |place: Place| GIVEN_UP.load(Ordering::Relaxed) & 1 << place.slot != 0;
        if self.place.is_some_and(given_up) { Mode::Polled } else { self.mode }
    }
}

/// Has `device` interrupt by the best of the ways in `kinds` that it knows,
/// with `handler` called each time. Never fails: the worst that comes out is
/// [`Mode::Polled`]. The log says which it is; `what` is the kind of the device
/// there.
///
/// The device must not interrupt yet, its registers must be reachable, and it
/// must be allowed to use the bus: a message is a write to memory.
pub fn attach(what: &'static str, device: &pci::Device, kinds: Kinds, handler: IrqHandler, context: usize) -> Irq {
    let location = device.location;
    let irq = attach_message(what, device, kinds, handler, context).unwrap_or(Irq::NONE);
    match irq.place {
        Some(place) => log_ok!(
            "Routed the interrupt of the {what} at {location} ({}, vector {:#04x})",
            irq.mode,
            vector(place.slot)
        ),
        None => log_info!(
            "The {what} at {location} has no interrupt the system can route; it is looked at {} times a second",
            time::TICK_HZ
        ),
    }
    irq
}

fn attach_message(
    what: &'static str,
    device: &pci::Device,
    kinds: Kinds,
    handler: IrqHandler,
    context: usize,
) -> Option<Irq> {
    if !kinds.msi_x && !kinds.msi {
        return None;
    }
    let target = target()?;
    // The firmware may have used messages, to a place that is not there any
    // more.
    device.silence_messages();
    let user = Box::new(User {
        what,
        handler,
        context,
        before: Some(device.save()),
        count: 0,
    });
    // The handler is there before the first message can be sent.
    let place = {
        let mut table = TABLE.lock();
        let slot = table.iter().position(Slot::is_free)?;
        Place {
            slot,
            user: table[slot].add(user)?,
        }
    };
    let message = message(target, vector(place.slot));
    let mode = if kinds.msi_x && device.enable_msi_x(message) {
        Mode::MsiX
    } else if kinds.msi && device.enable_msi(message) {
        Mode::Msi
    } else {
        release(place);
        return None;
    };
    Some(Irq {
        mode,
        place: Some(place),
    })
}

/// Routes an interrupt line that is not that of a PCI device, with `handler`
/// called each time.
///
/// `number` is the interrupt as ACPI and the devices of the old PC know it. Such
/// lines usually are what `level` and `active_low` say; the ACPI MADT has the
/// last word on that, and on the input where the line ends.
pub fn attach_line(
    what: &'static str,
    number: u32,
    level: bool,
    active_low: bool,
    handler: IrqHandler,
    context: usize,
) -> Result<Irq, IrqError> {
    let target = target().ok_or(IrqError::Unreachable)?;
    let wiring = ioapic::wiring(number, level, active_low);
    let user = Box::new(User {
        what,
        handler,
        context,
        before: None,
        count: 0,
    });
    let (place, first) = {
        let mut table = TABLE.lock();
        let shared = table.iter().position(|slot| slot.line.is_some_and(|line| line.gsi == wiring.gsi));
        let slot = shared.or_else(|| table.iter().position(Slot::is_free)).ok_or(IrqError::NoVector)?;
        let user = table[slot].add(user).ok_or(IrqError::TooManySharers)?;
        let first = *table[slot].line.get_or_insert(wiring);
        if shared.is_none() && let Err(error) = ioapic::route(&wiring, vector(slot), target) {
            table[slot].users[user] = None;
            table[slot].line = None;
            return Err(IrqError::Route(error));
        }
        (Place { slot, user }, first)
    };
    if first != wiring {
        log_warn!(
            "Interrupt line {} — the {what} is wired to it in another way than the device that has it already; it stays as it is",
            wiring.gsi
        );
    }
    Ok(Irq {
        mode: Mode::Line(wiring.gsi),
        place: Some(place),
    })
}

/// Gives the interrupt of a device back: its handler is not called any more,
/// and is not running on another processor either. A PCI device is configured as
/// it was before. The device must have been told to stop interrupting. Not to be
/// called by a handler.
pub fn detach(irq: Irq) {
    if let Some(place) = irq.place {
        release(place);
    }
}

/// Takes a user out of the table. Returns what it was and how many interrupts it
/// had.
fn release(place: Place) -> Option<Released> {
    // First the device or the line, then the handler, so that nothing arrives
    // that nobody expects.
    let before = TABLE.lock()[place.slot].users[place.user].as_mut()?.before.take();
    if let Some(before) = &before {
        before.restore();
    }
    let user = {
        let mut table = TABLE.lock();
        let slot = &mut table[place.slot];
        if slot.users.iter().flatten().count() == 1 && let Some(line) = slot.line.take() {
            ioapic::mask(line.gsi);
        }
        let user = slot.users[place.user].take();
        if slot.is_free() {
            slot.unclaimed = 0;
            GIVEN_UP.fetch_and(!(1 << place.slot), Ordering::Relaxed);
        }
        user?
    };
    while TABLE.lock()[place.slot].running != 0 {
        if !cpu::interrupts_enabled() {
            tlb::serve();
        }
        cpu::pause();
    }
    Some(Released {
        what: user.what,
        location: before.map(|before| before.location()),
        count: user.count,
    })
}

/// A device that interrupts no more, for the log. It is written as where it is
/// and how often it did.
pub struct Released {
    what: &'static str,
    location: Option<pci::Location>,
    count: u64,
}

impl fmt::Display for Released {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.location {
            Some(location) => write!(f, "{location} {}", self.count),
            None => write!(f, "{} {}", self.what, self.count),
        }
    }
}

/// Gives back the interrupts of all devices that still have one, for the
/// shutdown: their drivers have stopped them, and only their configuration is
/// left to undo.
pub fn release_all() -> Vec<Released> {
    let places = (0..SLOTS).flat_map(|slot| (0..SHARERS).map(move |user| Place { slot, user }));
    places.filter_map(release).collect()
}

/// An interrupt has arrived on `vector`, one of [`VECTORS`]: calls the handlers.
/// Returns whether there was one. The caller acknowledges it afterwards.
pub fn dispatch(vector: u8) -> bool {
    let slot = (vector - FIRST_VECTOR) as usize;
    let handlers = {
        let mut table = TABLE.lock();
        let slot = &mut table[slot];
        slot.running += 1;
        slot.users.each_ref().map(|user| user.as_ref().map(|user| (user.handler, user.context)))
    };
    // Several may have interrupted at once, and a line says so only once.
    let claimed = handlers.map(|entry| entry.is_some_and(|(handler, context)| handler(context)));
    let given_up = {
        let mut table = TABLE.lock();
        let line = table[slot].book(&claimed);
        if let Some(gsi) = line {
            ioapic::mask(gsi);
            GIVEN_UP.fetch_or(1 << slot, Ordering::Relaxed);
        }
        line
    };
    if let Some(gsi) = given_up {
        log_warn!(
            "Interrupt line {gsi} — no device on it says that it interrupted, {UNCLAIMED_LIMIT} times in a row; it is masked, and the devices are looked at instead"
        );
    }
    handlers.iter().any(Option::is_some)
}
