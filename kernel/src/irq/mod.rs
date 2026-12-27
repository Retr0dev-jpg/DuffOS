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
//! * **By a line**, a wire to an input of an I/O APIC. The devices of the old PC
//!   have one with a number that everybody knows ([`attach_line`]). A PCI device
//!   that has no messages, or whose driver cannot use those it has, pulls a line
//!   of its slot, and where that ends only the tables of the firmware know
//!   ([`crate::acpi::firmware::pci_interrupt`]). It takes the programs in them to
//!   tell, so in a start that leaves them out there is no such way.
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
//!
//! Who has which vector, and when a line has to be given up, is worked out in
//! [`duffos_kcore::vectors`], where it is tested.

mod selftest;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::ops::RangeInclusive;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_kcore::acpi::Wiring;
use duffos_kcore::pci::{COMMAND_INTERRUPT_DISABLE, message};
use duffos_kcore::vectors::{NoPlace, Place, Removed, SHARERS, Table, UNCLAIMED_LIMIT};

use crate::acpi::firmware;
use crate::arch::ioapic::{self, IoApicError};
use crate::arch::{apic, cpu, percpu};
use crate::drivers::pci;
use crate::klog::{log_info, log_ok, log_warn};
use crate::mm::tlb;
use crate::sync::SpinLock;
use crate::time::{self, Deadline};

pub use selftest::self_test;

/// The vectors for devices.
pub const VECTORS: RangeInclusive<u8> = FIRST_VECTOR..=FIRST_VECTOR + SLOTS as u8 - 1;
const FIRST_VECTOR: u8 = 0x50;
/// How many there are.
const SLOTS: usize = 48;
/// How long the first processor may take to get to an interrupt that was on its
/// way when its line was masked. It does so as soon as it lets interrupts in.
const UNDER_WAY_MS: u64 = 10;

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

/// The messages that a driver can use, of those its device has: some devices need
/// to be told more before they send those of a table. A device that has none of them
/// interrupts by its line, which every driver has to be ready for: its handler is
/// called for whatever else is on the line, too.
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

impl From<NoPlace> for IrqError {
    fn from(error: NoPlace) -> Self {
        match error {
            NoPlace::NoSlot => IrqError::NoVector,
            NoPlace::TooManySharers => IrqError::TooManySharers,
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
}

/// All vectors, by their distance from the first. The lock is not held while a
/// handler runs.
static TABLE: SpinLock<Table<Box<User>, SLOTS>> = SpinLock::new("interrupts", Table::new());
/// The lines that were masked because of [`UNCLAIMED_LIMIT`], one bit for each
/// vector. Read by drivers that wait, all the time.
static GIVEN_UP: AtomicU64 = AtomicU64::new(0);

/// The vector of a slot.
fn vector(slot: usize) -> u8 {
    FIRST_VECTOR + slot as u8
}

/// Where the interrupts of PCI devices go in a build for the test of what happens if
/// none arrives: no computer that is tested has a processor with this number.
const NOBODY: u8 = 0xFE;

/// The number of the first processor for messages and I/O APICs. There is room
/// for eight bits in both, and 255 means everybody.
fn target() -> Option<u8> {
    let id = percpu::of(0).apic_id.load(Ordering::Relaxed);
    u8::try_from(id).ok().filter(|&id| id != u8::MAX)
}

/// The same for the interrupts of PCI devices.
fn target_of_pci() -> Option<u8> {
    if cfg!(feature = "lose-messages") { Some(NOBODY) } else { target() }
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
        if self.interrupts().arrive() { self.mode } else { Mode::Polled }
    }

    /// For whoever waits for the device and does not have the `Irq`.
    pub fn interrupts(&self) -> Interrupts {
        Interrupts(self.place)
    }
}

/// Whether a device interrupts. Whoever waits for the device asks this each time:
/// it can be over with a line at any moment ([`UNCLAIMED_LIMIT`]).
#[derive(Debug, Clone, Copy)]
pub struct Interrupts(Option<Place>);

impl Interrupts {
    /// Those of a device that has none.
    pub const NONE: Interrupts = Interrupts(None);

    pub fn arrive(self) -> bool {
        self.0.is_some_and(|place| GIVEN_UP.load(Ordering::Relaxed) & 1 << place.slot == 0)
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
    try_attach(what, device, kinds, handler, context).unwrap_or_else(|| {
        log_info!(
            "The {what} at {} has no interrupt the system can route; it is looked at {} times a second",
            device.location,
            time::TICK_HZ
        );
        Irq::NONE
    })
}

/// The same for a device that nobody looks at now and then, but only whoever
/// waits for it: `None` if it cannot interrupt, and what that means is for the
/// caller to say in the log.
pub fn try_attach(
    what: &'static str,
    device: &pci::Device,
    kinds: Kinds,
    handler: IrqHandler,
    context: usize,
) -> Option<Irq> {
    let irq = attach_message(what, device, kinds, handler, context)
        .or_else(|| attach_pci_line(what, device, handler, context))?;
    if let Some(place) = irq.place {
        log_ok!(
            "Routed the interrupt of the {what} at {} ({}, vector {:#04x})",
            device.location,
            irq.mode,
            vector(place.slot)
        );
    }
    Some(irq)
}

fn attach_message(
    what: &'static str,
    device: &pci::Device,
    kinds: Kinds,
    handler: IrqHandler,
    context: usize,
) -> Option<Irq> {
    if !kinds.msi_x && !kinds.msi || cfg!(feature = "no-messages") {
        return None;
    }
    let target = target_of_pci()?;
    // The firmware may have used messages, to a place that is not there any
    // more.
    device.silence_messages();
    let user = Box::new(User {
        what,
        handler,
        context,
        before: Some(device.save()),
    });
    // The handler is there before the first message can be sent.
    let place = TABLE.lock().add(user).ok()?;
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

/// Has a PCI device interrupt by its line, if the tables of the firmware say where
/// that ends.
fn attach_pci_line(what: &'static str, device: &pci::Device, handler: IrqHandler, context: usize) -> Option<Irq> {
    let line = firmware::pci_interrupt(device.location, device.interrupt_pin()?)?;
    let wiring = Wiring {
        gsi: line.gsi,
        level: line.level,
        active_low: line.active_low,
    };
    // It pulls its line only as long as it sends no messages.
    device.silence_messages();
    let user = Box::new(User {
        what,
        handler,
        context,
        before: Some(device.save()),
    });
    let irq = join_line(wiring, user, target_of_pci())
        .inspect_err(|error| log_warn!("Interrupt line {} — the {what} at {}: {error}", line.gsi, device.location))
        .ok()?;
    // Those that were on it before may have had to give it up.
    if irq.mode() == Mode::Polled {
        detach(irq);
        return None;
    }
    // Now that somebody listens, the device may pull it.
    device.update_command(0, COMMAND_INTERRUPT_DISABLE);
    Some(irq)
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
    let user = Box::new(User {
        what,
        handler,
        context,
        before: None,
    });
    join_line(ioapic::wiring(number, level, active_low), user, target())
}

/// The input at which the line `number` of [`attach_line`] ends, for a handler that holds it back
/// ([`hold_back`]): it may be called before its driver knows that by the [`Irq`].
pub fn input_of(number: u32, level: bool, active_low: bool) -> u32 {
    ioapic::wiring(number, level, active_low).gsi
}

/// Keeps the line at `input` from interrupting, for the handler of a device that goes on
/// pulling it until it was asked something for which a handler has no time. Its driver asks,
/// and lets the line through again ([`let_through`]).
pub fn hold_back(input: u32) {
    ioapic::mask(input);
}

/// Lets a line interrupt again after [`hold_back`], unless it was given up meanwhile.
pub fn let_through(irq: &Irq) {
    if let Mode::Line(input) = irq.mode() {
        ioapic::unmask(input);
    }
}

/// Puts `user` on the line that `wiring` is about. The first one there has it
/// routed to the processor `target`.
fn join_line(wiring: Wiring, user: Box<User>, target: Option<u8>) -> Result<Irq, IrqError> {
    let target = target.ok_or(IrqError::Unreachable)?;
    let what = user.what;
    let (place, known) = {
        let mut table = TABLE.lock();
        let (place, known) = table.add_to_line(wiring, user)?;
        if known.is_none() && let Err(error) = ioapic::route(&wiring, vector(place.slot), target) {
            table.remove(place);
            return Err(IrqError::Route(error));
        }
        (place, known)
    };
    if known.is_some_and(|known| known != wiring) {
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
/// called by a handler, nor with a spin lock held that the handler takes: this
/// waits for it.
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
    let before = TABLE.lock().user_mut(place)?.before.take();
    if let Some(before) = &before {
        before.restore();
    }
    let Removed { user, count, line, last } = {
        let mut table = TABLE.lock();
        let removed = table.remove(place)?;
        if removed.last {
            if let Some(line) = removed.line {
                ioapic::mask(line.gsi);
            }
            GIVEN_UP.fetch_and(!(1 << place.slot), Ordering::Relaxed);
        }
        removed
    };
    // One more may be on its way to the first processor, which has interrupts
    // masked. If that is this one, or if it takes too long, it is not waited for.
    let patience = Deadline::after_ms(UNDER_WAY_MS);
    let under_way =
        || last && line.is_some_and(|line| cpu::interrupts_enabled() && ioapic::is_under_way(&line) && !patience.expired());
    while TABLE.lock().is_running(place.slot) || under_way() {
        if !cpu::interrupts_enabled() {
            tlb::serve();
        }
        cpu::pause();
    }
    // Its handler may have held the line back ([`hold_back`]), and the others on it want to be heard.
    // Not while the line is being given up on another processor.
    if !last && let Some(line) = line {
        let _table = TABLE.lock();
        if GIVEN_UP.load(Ordering::Relaxed) & 1 << place.slot == 0 {
            ioapic::unmask(line.gsi);
        }
    }
    Some(Released {
        what: user.what,
        location: before.map(|before| before.location()),
        count,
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

/// Whether an interrupt is lost in a build for the test of what happens if a device that has
/// interrupted does not do so any more: every one of a PCI device after its first hundred,
/// which are more than any driver needs for its start.
#[cfg(feature = "messages-stop")]
fn is_lost(slot: usize) -> bool {
    static ARRIVED: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
    const LAST_HEARD: u64 = 100;
    let is_of_pci = TABLE.lock().user_mut(Place { slot, user: 0 }).is_some_and(|user| user.before.is_some());
    is_of_pci && ARRIVED[slot].fetch_add(1, Ordering::Relaxed) >= LAST_HEARD
}

/// An interrupt has arrived on `vector`, one of [`VECTORS`]: calls the handlers,
/// and acknowledges it. Returns whether there was one.
pub fn dispatch(vector: u8) -> bool {
    let slot = (vector - FIRST_VECTOR) as usize;
    #[cfg(feature = "messages-stop")]
    if is_lost(slot) {
        apic::end_of_interrupt();
        return true;
    }
    let handlers = TABLE.lock().begin(slot).map(|user| user.map(|user| (user.handler, user.context)));
    // Several may have interrupted at once, and a line says so only once.
    let claimed = handlers.map(|entry| entry.is_some_and(|(handler, context)| handler(context)));
    let given_up = {
        let mut table = TABLE.lock();
        let line = table.end(slot, &claimed);
        if let Some(line) = line {
            ioapic::mask(line.gsi);
            GIVEN_UP.fetch_or(1 << slot, Ordering::Relaxed);
        }
        // With the lock still held: to another processor the interrupt is over
        // when it is acknowledged, not before ([`ioapic::is_under_way`]).
        apic::end_of_interrupt();
        line
    };
    if let Some(line) = given_up {
        log_warn!(
            "Interrupt line {} — no device on it says that it interrupted, {UNCLAIMED_LIMIT} times in a row; it is masked, and the devices are looked at instead",
            line.gsi
        );
    }
    handlers.iter().any(Option::is_some)
}
