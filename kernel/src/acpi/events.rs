//! The events of ACPI: the one interrupt by which the firmware says that something
//! has happened, and the registers that say what.
//!
//! Those registers, and what is in them, are described in
//! [`duffos_kcore::acpi_events`]. The interrupt handler here only sees to it that the
//! interrupt goes away: it takes the enable bit of each event that is raised, and
//! notes which it was. What is to be done about one is the work of the task behind
//! it ([`super::task`]), which lets the event through again afterwards.
//!
//! # When it does not go away
//!
//! The interrupt is there for as long as somebody pulls the line, so a mistake of the
//! firmware could keep the first processor busy for ever. Each way to that has an end:
//!
//! * An event that is raised again as soon as it is let through waits for the task each
//!   time, and that has [`Patience`] with it for a hundred times.
//! * An interrupt without an event that is news is not claimed. After a thousand of
//!   them in a row the line is masked ([`crate::irq`]), and the task looks at the
//!   registers twice a second instead.
//! * An event that cannot be switched off is not listened to from the start.
//!
//! The embedded controller has an event, too, which it also raises for its own reasons
//! while somebody asks it something. For that time it is not let through
//! ([`super::ec`]).
//!
//! [`Patience`]: duffos_kcore::acpi_events::Patience

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_kcore::acpi::Fadt;
use duffos_kcore::acpi_events::{Books, GpeBlock, Pm1Block, gpe_raised, pm1_bit, pm1_enable, pm1_forgotten, pm1_number, pm1_raised};

use super::registers::Reached;
use crate::irq::{self, Interrupts, Irq, IrqError, Mode};
use crate::sync::{Signal, SpinLock};
use crate::task::{self, TaskId};

/// How long the task has for what it is doing when the system is shut down.
const STOP_TIMEOUT_MS: u64 = 2_000;

/// A register that says what has happened, and the one that lets it through.
struct Pair {
    status: Reached,
    enable: Reached,
}

/// The registers of a block of general purpose events, eight events in each pair.
struct Block {
    place: GpeBlock,
    registers: Vec<Pair>,
}

/// Where the events of this computer are.
pub struct Registers {
    /// The one block of those that every computer has, or two that are used as if they
    /// were one: each has some of the events, and the bits of the others are 0.
    pm1: Vec<Pair>,
    blocks: Vec<Block>,
}

impl Registers {
    /// Those of a computer without any.
    const NONE: Registers = Registers { pm1: Vec::new(), blocks: Vec::new() };

    /// Finds them. `None` if the firmware says of none where it is.
    pub fn find(fadt: &Fadt) -> Option<Self> {
        let pm1_pair = |block: Pm1Block| Some(Pair { status: Reached::wide(&block.status)?, enable: Reached::wide(&block.enable)? });
        let pm1: Vec<Pair> = [fadt.pm1a_events, fadt.pm1b_events].into_iter().flatten().filter_map(pm1_pair).collect();
        let block = |place: GpeBlock| {
            let pair = |byte: u8| Some(Pair { status: Reached::narrow(&place.status(byte))?, enable: Reached::narrow(&place.enable(byte))? });
            Some(Block { place, registers: (0..place.bytes).map(pair).collect::<Option<_>>()? })
        };
        let blocks = [fadt.gpe0, fadt.gpe1].into_iter().flatten().filter_map(block).collect();
        (!pm1.is_empty()).then_some(Self { pm1, blocks })
    }

    fn pm1_status(&self) -> u16 {
        self.pm1.iter().fold(0, |status, pair| status | pair.status.read())
    }

    fn pm1_enable(&self) -> u16 {
        self.pm1.iter().fold(0, |enable, pair| enable | pair.enable.read())
    }

    fn set_pm1_enable(&self, enable: u16) {
        self.pm1.iter().for_each(|pair| pair.enable.write(enable));
    }

    /// The pair with a general purpose event, and its bit there.
    fn find_event(&self, number: u16) -> Option<(&Pair, u16)> {
        self.blocks.iter().find_map(|block| {
            let (byte, bit) = block.place.place(number)?;
            Some((block.registers.get(usize::from(byte))?, bit.into()))
        })
    }

    /// Switches all events off, and forgets what has happened so far: with the press of
    /// the button that has switched the computer on it would be off again at once.
    /// Returns what was let through before of the events that every computer has.
    fn silence(&self) -> u16 {
        let before = self.pm1_enable();
        self.set_pm1_enable(pm1_enable(before, 0));
        self.pm1.iter().for_each(|pair| pair.status.write(pm1_forgotten(pair.status.read())));
        for pair in self.blocks.iter().flat_map(|block| &block.registers) {
            pair.enable.write(0);
            pair.status.write(pair.status.read());
        }
        before
    }

    /// Whether an event can be switched off, and what has happened be forgotten. If not,
    /// there may be no such register, and it would interrupt for ever.
    fn can_be_silenced(&self, number: u16) -> bool {
        match pm1_bit(number) {
            Some(bit) => (self.pm1_enable() | self.pm1_status()) & bit == 0,
            // The reason for one of these can be there all the time.
            None => self.find_event(number).is_some_and(|(pair, bit)| pair.enable.read() & bit == 0),
        }
    }

    /// Forgets that an event was raised.
    fn forget(&self, number: u16) {
        if let Some(bit) = pm1_bit(number) {
            self.pm1.iter().for_each(|pair| pair.status.write(bit));
        } else if let Some((pair, bit)) = self.find_event(number) {
            pair.status.write(bit);
        }
    }

    /// Lets an event through.
    fn let_through(&self, number: u16) {
        if let Some(bit) = pm1_bit(number) {
            self.set_pm1_enable(self.pm1_enable() | bit);
        } else if let Some((pair, bit)) = self.find_event(number) {
            pair.enable.write(pair.enable.read() | bit);
        }
    }

    /// Does not let an event through any more.
    fn switch_off(&self, number: u16) {
        if let Some(bit) = pm1_bit(number) {
            self.set_pm1_enable(self.pm1_enable() & !bit);
        } else if let Some((pair, bit)) = self.find_event(number) {
            pair.enable.write(pair.enable.read() & !bit);
        }
    }

    /// Looks what has happened. Each event that was raised and let through is switched
    /// off, and `books` say whether it is news. Returns whether anything was.
    fn look(&self, books: &mut Books) -> bool {
        let mut news = false;
        let enable = self.pm1_enable();
        let raised = pm1_raised(self.pm1_status(), enable);
        if raised != 0 {
            self.set_pm1_enable(enable & !raised);
            for bit in (0..16).map(|bit| 1 << bit).filter(|bit| raised & bit != 0) {
                news |= books.raise(pm1_number(bit));
            }
        }
        for block in &self.blocks {
            for (byte, pair) in (0u16..).zip(&block.registers) {
                let enable = pair.enable.read();
                if enable == 0 {
                    continue;
                }
                let status = pair.status.read();
                if status & enable == 0 {
                    continue;
                }
                pair.enable.write(enable & !status);
                for number in gpe_raised(&[status as u8], &[enable as u8], block.place.base + 8 * byte) {
                    news |= books.raise(number);
                }
            }
        }
        news
    }
}

/// What the handler and the task use together.
struct Events {
    registers: Registers,
    books: Books,
    /// What was let through before the system came, of the events every computer has.
    before: u16,
    irq: Option<Irq>,
    task: Option<TaskId>,
}

/// Nothing else is locked while this is held.
static EVENTS: SpinLock<Option<Events>> = SpinLock::new("acpi-events", None);
/// There is something for the task: an event, or something that a table says.
static NEWS: Signal = Signal::new();
/// A table has said something.
static TOLD: AtomicBool = AtomicBool::new(false);
/// How many events the task has dealt with.
static COUNT: AtomicU64 = AtomicU64::new(0);

/// The interrupt has arrived. Whether it was for one of the events here.
fn on_interrupt(_: usize) -> bool {
    let news = look();
    if news {
        NEWS.raise();
    }
    news
}

/// Looks at the registers. Whether there is something that was not there before.
pub(super) fn look() -> bool {
    EVENTS.lock().as_mut().is_some_and(|events| events.registers.look(&mut events.books))
}

/// A table has said something about a device.
pub(super) fn tell_the_task() {
    TOLD.store(true, Ordering::Release);
    NEWS.raise();
}

/// Somebody wants something of the task.
pub(super) fn wake_the_task() {
    NEWS.raise();
}

/// Whether one has since the last time this was asked.
pub(super) fn was_told() -> bool {
    TOLD.swap(false, Ordering::AcqRel)
}

/// Waits until there is something for the task, so long at most.
pub(super) fn wait(at_most_ms: u64) {
    NEWS.wait(at_most_ms);
}

/// The next event that was raised. The task has to say when it is [done] with it.
///
/// [done]: done_with
pub(super) fn next() -> Option<u16> {
    EVENTS.lock().as_mut()?.books.next_raised()
}

/// Forgets that an event was raised: from here on it is raised anew.
pub(super) fn forget(number: u16) {
    if let Some(events) = EVENTS.lock().as_ref() {
        events.registers.forget(number);
    }
}

/// Something has happened, and something was done about it.
pub(super) fn count() {
    COUNT.fetch_add(1, Ordering::Relaxed);
}

/// Lets an event through again after it was dealt with.
pub(super) fn done_with(number: u16) {
    if let Some(events) = EVENTS.lock().as_mut()
        && events.books.done(number)
    {
        events.registers.let_through(number);
    }
}

/// Leaves an event off for good.
pub(super) fn ignore(number: u16) {
    if let Some(events) = EVENTS.lock().as_mut() {
        events.books.ignore(number);
    }
}

/// Raises an event that no register tells of. Nothing happens if nobody listens to it, or
/// if it is being dealt with already. Until that is over it is not let through, like one
/// that the handler has found.
pub(super) fn raise(number: u16) -> bool {
    raise_by(number, Books::raise)
}

fn raise_by(number: u16, how: impl FnOnce(&mut Books, u16) -> bool) -> bool {
    let news = EVENTS.lock().as_mut().is_some_and(|events| {
        let news = how(&mut events.books, number);
        if news {
            events.registers.switch_off(number);
        }
        news
    });
    if news {
        NEWS.raise();
    }
    news
}

/// Does not let an event through for a while, in which there are other reasons for it.
pub(super) fn hold(number: u16) {
    if let Some(events) = EVENTS.lock().as_mut()
        && events.books.is_open(number)
    {
        events.registers.switch_off(number);
    }
}

/// The end of that. Whoever has held it has looked whether something `happened`, and no
/// register tells of it any more. If the task is at the event, it lets it through itself,
/// and comes back to it first if something has.
pub(super) fn let_go(number: u16, happened: bool) {
    if happened {
        raise_by(number, Books::insist);
    } else if let Some(events) = EVENTS.lock().as_mut()
        && events.books.is_open(number)
    {
        events.registers.let_through(number);
    }
}

/// Whether the system still wants to know: not any more once it is being shut down.
pub(super) fn are_wanted() -> bool {
    EVENTS.lock().is_some()
}

/// What can be listened to of `wanted`, with everything switched off.
pub fn prepare(registers: Registers, wanted: impl Iterator<Item = u16>) -> Vec<u16> {
    let before = registers.silence();
    let mut books = Books::default();
    let listened = wanted.filter(|&number| registers.can_be_silenced(number) && books.listen(number)).collect();
    *EVENTS.lock() = Some(Events { registers, books, before, irq: None, task: None });
    listened
}

/// Has the firmware interrupt when something happens, by the line `number`, and lets
/// `task` know. How it interrupts; an error means that it does not, and somebody has to
/// look.
pub fn listen(number: u16, listened: &[u16], work: impl FnOnce(Interrupts) + Send + 'static) -> Result<Result<Mode, IrqError>, task::TaskError> {
    // The specification says what the line is like; the MADT may know it better.
    let irq = irq::attach_line("ACPI events", number.into(), true, true, on_interrupt, 0);
    let (interrupts, mode) = match &irq {
        Ok(irq) => (irq.interrupts(), Ok(irq.mode())),
        Err(error) => (Interrupts::NONE, Err(*error)),
    };
    let task = match task::spawn("power", move || work(interrupts)) {
        Ok(task) => task,
        Err(error) => {
            irq.into_iter().for_each(irq::detach);
            *EVENTS.lock() = None;
            return Err(error);
        }
    };
    if let Some(events) = EVENTS.lock().as_mut() {
        events.irq = irq.ok();
        events.task = Some(task);
        // The task may have raised one already, and lets that through itself.
        for &number in listened.iter().filter(|&&number| events.books.is_open(number)) {
            events.registers.let_through(number);
        }
    }
    Ok(mode)
}

/// Starts the task on a computer that has no events, or none that anybody could listen to:
/// what it does by itself is to be done there as well.
pub fn listen_to_none(work: impl FnOnce(Interrupts) + Send + 'static) -> Result<(), task::TaskError> {
    // Before the task, which ends when they are gone.
    *EVENTS.lock() = Some(Events { registers: Registers::NONE, books: Books::default(), before: 0, irq: None, task: None });
    let task = task::spawn("power", || work(Interrupts::NONE)).inspect_err(|_| *EVENTS.lock() = None)?;
    if let Some(events) = EVENTS.lock().as_mut() {
        events.task = Some(task);
    }
    Ok(())
}

/// What has become of the events when the system stops.
pub struct Stopped {
    /// How many there were. `None` if there were none to listen to.
    pub count: Option<u64>,
    /// Whether the task is over.
    pub task_ended: bool,
}

/// Switches all events off, gives the interrupt back and ends the task. `None` if nobody
/// has listened.
pub fn stop() -> Option<Stopped> {
    let events = EVENTS.lock().take()?;
    let has_registers = !events.registers.pm1.is_empty();
    events.registers.silence();
    events.registers.set_pm1_enable(events.before);
    events.irq.into_iter().for_each(irq::detach);
    NEWS.raise();
    let task_ended = events.task.is_none_or(|task| task::join(task, STOP_TIMEOUT_MS));
    Some(Stopped { count: has_registers.then(|| COUNT.load(Ordering::Relaxed)), task_ended })
}

/// Test builds only: what `crash event` does.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use super::EVENTS;
    use crate::task;
    use crate::time::Deadline;

    /// How long an event may take before the next one is raised.
    const TIMEOUT_MS: u64 = 15_000;

    /// Raises an event `times` times, each after the one before has been dealt with: as
    /// if a register had told of it. Whether somebody listens to it.
    pub fn raise(number: u16, times: u64) -> bool {
        for _ in 0..times {
            if !super::raise(number) {
                return false;
            }
            let deadline = Deadline::after_ms(TIMEOUT_MS);
            while EVENTS.lock().as_ref().is_some_and(|events| events.books.is_at_work(number)) && !deadline.expired() {
                task::sleep_ms(1);
            }
        }
        true
    }
}
