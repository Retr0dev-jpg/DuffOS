//! NVMe driver: disks that are a controller themselves, on the PCI bus.
//!
//! The driver does what DuffOS needs to read and write blocks, and no more:
//!
//! * One pair of queues for the commands that set the controller up, and one for
//!   reads and writes. One command is under way at a time.
//! * The controller interrupts when it has answered, by message or by its line,
//!   and the task that waits sleeps until then ([`crate::drivers::waiting`]).
//! * Data passes through a buffer of 128 KiB owned by the driver, because the
//!   buffers of its callers live in the kernel heap, which is not physically
//!   contiguous.
//! * A controller that does not answer, or that says it has broken down, is
//!   reset, which ends whatever it was doing. If the next request ends in the same
//!   way, it is not used any more.
//!
//! A controller has one or more *namespaces*, and each of them is a disk. The
//! registers, the commands and the answers are in [`duffos_kcore::nvme`], where
//! they are tested.

use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_fs::block::{BlockDevice, BlockError, Sectors};
use duffos_fs::disk::{About, Disk};
use duffos_kcore::nvme::{
    self, ANSWER_BYTES, Answer, COMMAND_BYTES, Capabilities, Command, ControllerInfo, Failure, IDENTIFY_BYTES, Identify,
    MOST_NAMESPACES, NamespaceError, NamespaceInfo, PAGE_BYTES, Prps, Ring, Version, configuration, register, status,
};
use duffos_kcore::pci::{Bar, COMMAND_BUS_MASTER, COMMAND_INTERRUPT_DISABLE, COMMAND_MEMORY};

use crate::drivers::pci;
use crate::drivers::waiting::{self, Listening};
use crate::irq::{self, Interrupts, Irq, Kinds, Mode};
use crate::klog::{log_fail, log_info};
use crate::mm::dma::DmaBuffer;
use crate::mm::mmio::MmioRegion;
use crate::mm::paging::MapError;
use crate::sync::{Mutex, Signal, SpinLock};
use crate::time::Deadline;

/// What the log calls a controller.
const WHAT: &str = "NVMe controller";
/// Entries of each queue. One command at a time needs no more than two.
const ENTRIES: u16 = 16;
/// The numbers of the two pairs of queues. The first is always number zero.
const ADMIN: u16 = 0;
const BLOCKS: u16 = 1;
/// The interrupt of the controller that both pairs use, by its own count.
const VECTOR: u16 = 0;
/// Size of the buffer the data passes through, and so the most one command
/// moves.
const BOUNCE_BYTES: usize = 128 * 1024;
const BOUNCE_PAGES: usize = BOUNCE_BYTES / PAGE_BYTES;

const ADMIN_TIMEOUT_MS: u64 = 10_000;
const IO_TIMEOUT_MS: u64 = 10_000;
/// Emptying a large cache may take a disk a long time.
const FLUSH_TIMEOUT_MS: u64 = 30_000;
/// How many failed commands of one controller are explained in the log.
const LOGGED_FAILURES: u32 = 4;

/// The controllers that interrupt, for the handler. The place in the list is the
/// number that goes with it.
static INTERRUPTING: SpinLock<Vec<Arc<Interrupting>>> = SpinLock::new("nvme-interrupt", Vec::new());

/// The interrupt of a controller, for the handler and for the task that waits for
/// an answer.
///
/// A message says that there may be one, and is over. A line is pulled until the
/// answer has been taken, which is not for the handler to do: so it has the
/// controller keep the interrupt back, and the task lets it through again before it
/// waits for the next.
struct Interrupting {
    device: pci::Device,
    regs: MmioRegion,
    /// How the controller interrupts. As long as that is not known it is off.
    mode: SpinLock<Mode>,
    /// The handler has had the interrupt kept back.
    kept_back: AtomicBool,
    /// The task that waits was faster than the handler, which is still to be called
    /// and finds that the line is not pulled any more.
    was_faster: AtomicBool,
    /// Raised by the interrupt.
    answered: Signal,
    listening: Listening,
}

impl Interrupting {
    /// The controller may have interrupted. Returns whether it has.
    fn on_interrupt(&self) -> bool {
        let mode = *self.mode.lock();
        let interrupted = match mode {
            Mode::Polled => false,
            // A message is the controller's own.
            Mode::MsiX | Mode::Msi => true,
            Mode::Line(_) => {
                let pulls = self.device.pulls_line();
                if pulls {
                    self.regs.write32(register::INTERRUPT_MASK_SET, 1 << VECTOR);
                    // Whoever listens to the line again has to find it quiet, and a
                    // write can be on its way for a while. A read comes after it.
                    let _ = self.regs.read32(register::STATUS);
                    self.kept_back.store(true, Ordering::Release);
                }
                self.was_faster.swap(false, Ordering::SeqCst) || pulls
            }
        };
        if interrupted {
            self.listening.has_interrupted();
            self.answered.raise();
        }
        interrupted
    }

    /// An answer is about to be taken, and with it the reason for the interrupt. The
    /// handler can be called the moment it is, and has to know by then.
    fn is_answered(&self) {
        if !self.kept_back.load(Ordering::Acquire) {
            self.was_faster.store(true, Ordering::SeqCst);
        }
    }

    /// Somebody is about to wait for an answer.
    fn let_through(&self) {
        if self.kept_back.swap(false, Ordering::Acquire) {
            self.regs.write32(register::INTERRUPT_MASK_CLEAR, 1 << VECTOR);
        }
    }
}

fn on_interrupt(context: usize) -> bool {
    let controller = INTERRUPTING.lock().get(context).cloned();
    controller.is_some_and(|controller| controller.on_interrupt())
}

/// Why a controller could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvmeError {
    /// The controller sleeps and could not be woken.
    Asleep(pci::Asleep),
    /// BAR 0, which locates the registers, is missing or not a memory BAR.
    NoRegisterBlock,
    /// The register block does not reach to the end of the doorbells.
    RegisterBlockTooSmall(u64),
    Map(MapError),
    /// The controller has no commands for reading and writing.
    NoBlocks,
    /// The smallest page the controller can work with, in bytes.
    PageSize(u64),
    OutOfMemory,
    /// The controller did not stop when it was told to.
    DoesNotStop,
    /// The controller did not become ready in the time it said it needs, in
    /// seconds.
    DoesNotStart(u64),
    /// Instead of becoming ready it said that it has broken down, or it is not
    /// there any more.
    BreaksDown,
    /// A command to set it up went wrong; first what it was to do.
    Command(&'static str, CommandError),
}

impl fmt::Display for NvmeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NvmeError::Asleep(error) => error.fmt(f),
            NvmeError::NoRegisterBlock => f.write_str("BAR 0 does not describe a register block"),
            NvmeError::RegisterBlockTooSmall(size) => write!(f, "register block of {size} bytes is too small"),
            NvmeError::Map(error) => write!(f, "cannot map the registers: {error}"),
            NvmeError::NoBlocks => f.write_str("it has no commands for reading and writing"),
            NvmeError::PageSize(bytes) => write!(f, "it needs pages of {} KiB", bytes / 1024),
            NvmeError::OutOfMemory => f.write_str("no memory below 4 GiB for its queues and buffers"),
            NvmeError::DoesNotStop => f.write_str("it did not stop when it was told to"),
            NvmeError::DoesNotStart(seconds) => write!(f, "it did not become ready within {seconds} seconds"),
            NvmeError::BreaksDown => f.write_str("it broke down when it was started"),
            NvmeError::Command(what, error) => write!(f, "{what} failed: {error}"),
        }
    }
}

/// Why a command was not carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandError {
    /// The controller says so, and why.
    Failed(Failure),
    /// It did not answer in time.
    Silent,
    /// It says that it has broken down, or is not there any more.
    Broken,
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandError::Failed(failure) => failure.fmt(f),
            CommandError::Silent => f.write_str("it did not answer in time"),
            CommandError::Broken => f.write_str("it has broken down"),
        }
    }
}

/// Why a namespace is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unused {
    /// The driver has no use for blocks like those.
    Format(NamespaceError),
    /// The controller does not describe it.
    Failed(Failure),
}

impl fmt::Display for Unused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unused::Format(error) => error.fmt(f),
            Unused::Failed(failure) => failure.fmt(f),
        }
    }
}

/// A queue for commands and the one for the answers to them, with the memory
/// they are in.
struct Queues {
    number: u16,
    entries: u16,
    commands: DmaBuffer,
    answers: DmaBuffer,
    /// How far the driver has got in either.
    next_command: Ring,
    next_answer: Ring,
}

impl Queues {
    fn new(number: u16, entries: u16) -> Option<Self> {
        Some(Self {
            number,
            entries,
            commands: DmaBuffer::new(entries as usize * COMMAND_BYTES)?,
            answers: DmaBuffer::new(entries as usize * ANSWER_BYTES)?,
            next_command: Ring::new(entries),
            next_answer: Ring::new(entries),
        })
    }

    /// Makes both empty again, for a controller that has forgotten them.
    fn clear(&mut self) {
        self.answers.clear(0, self.answers.len());
        self.next_command = Ring::new(self.entries);
        self.next_answer = Ring::new(self.entries);
    }

    /// Puts a command into its queue and tells the controller.
    fn give(&mut self, regs: &MmioRegion, capabilities: &Capabilities, command: &Command, id: u16) {
        self.commands.write(self.next_command.next() * COMMAND_BYTES, &command.to_bytes(id));
        regs.write32(capabilities.submission_doorbell(self.number), self.next_command.advance());
    }

    /// Takes the next answer, if there is one. The controller lets go of its line
    /// then, which `interrupting` hears of before.
    fn take_answer(&mut self, regs: &MmioRegion, capabilities: &Capabilities, interrupting: &Interrupting) -> Option<Answer> {
        let at = self.next_answer.next() * ANSWER_BYTES;
        // The word that arrives last is read first.
        let mut last_word = [0; 4];
        self.answers.read(at + Answer::LAST_WORD, &mut last_word);
        if !self.next_answer.is_new(u32::from_le_bytes(last_word)) {
            return None;
        }
        let mut entry = [0; ANSWER_BYTES];
        self.answers.read(at, &mut entry);
        interrupting.is_answered();
        regs.write32(capabilities.completion_doorbell(self.number), self.next_answer.advance());
        Some(Answer::parse(&entry))
    }
}

/// Whether a controller may use the memory it was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Power {
    Off,
    On,
    /// It was told that the power goes away, and is ready for that.
    ShutDown,
    /// It was told to stop and did not.
    Stuck,
}

/// The registers of a controller, the memory it shares with the driver, and how
/// it is started and given commands.
struct Engine {
    regs: MmioRegion,
    capabilities: Capabilities,
    power: Power,
    admin: Queues,
    blocks: Queues,
    bounce: DmaBuffer,
    /// The addresses of the pages of `bounce` from the second on, which the
    /// controller reads for data that has more than two. They never change.
    page_list: DmaBuffer,
    interrupting: Arc<Interrupting>,
    irq: Option<Irq>,
    /// Whether they arrive, once the first one has.
    interrupts: Interrupts,
    /// The number of the last command.
    last_id: u16,
}

impl Drop for Engine {
    fn drop(&mut self) {
        // The memory may only be reused once the controller has let go of it.
        if self.power == Power::On {
            let _ = self.switch_off();
        }
        if self.power == Power::Stuck {
            for queues in [&mut self.admin, &mut self.blocks] {
                queues.commands.abandon();
                queues.answers.abandon();
            }
            self.bounce.abandon();
            self.page_list.abandon();
        }
        // The shutdown gives back the interrupts of all that were in use until
        // then, and has their number for the log.
        if self.power != Power::ShutDown
            && let Some(irq) = self.irq.take()
        {
            irq::detach(irq);
        }
    }
}

impl Engine {
    /// Finds the registers of a controller and makes its queues. It is left as it
    /// is until [`Self::switch_on`].
    fn new(device: &pci::Device) -> Result<Self, NvmeError> {
        device.rouse(WHAT).map_err(NvmeError::Asleep)?;
        let Some(Bar::Memory { address, size, .. }) = device.bar(0) else {
            return Err(NvmeError::NoRegisterBlock);
        };
        if size < register::DOORBELLS as u64 {
            return Err(NvmeError::RegisterBlockTooSmall(size));
        }
        // It must answer at its registers and may transfer data by itself. It does
        // not pull its line before somebody listens there.
        device.update_command(COMMAND_MEMORY | COMMAND_BUS_MASTER | COMMAND_INTERRUPT_DISABLE, 0);
        // SAFETY: BAR 0 of an NVMe controller locates its register block, and
        // this driver is the only code that touches it.
        let regs = unsafe { MmioRegion::map(address, register::DOORBELLS) }.map_err(NvmeError::Map)?;
        let low = regs.read32(register::CAPABILITIES) as u64;
        let capabilities = Capabilities::parse(low | (regs.read32(register::CAPABILITIES + 4) as u64) << 32);
        if !capabilities.nvm {
            return Err(NvmeError::NoBlocks);
        }
        if capabilities.min_page > PAGE_BYTES as u64 {
            return Err(NvmeError::PageSize(capabilities.min_page));
        }
        // How far the doorbells reach depends on the controller.
        let end = capabilities.completion_doorbell(BLOCKS) + size_of::<u32>();
        if size < end as u64 {
            return Err(NvmeError::RegisterBlockTooSmall(size));
        }
        // SAFETY: as above.
        let regs = unsafe { MmioRegion::map(address, end) }.map_err(NvmeError::Map)?;

        let memory = || {
            let entries = capabilities.entries.min(ENTRIES as u32) as u16;
            let queues = (Queues::new(ADMIN, ENTRIES)?, Queues::new(BLOCKS, entries)?);
            Some((queues, DmaBuffer::new(BOUNCE_BYTES)?, DmaBuffer::new(PAGE_BYTES)?))
        };
        let ((admin, blocks), bounce, mut page_list) = memory().ok_or(NvmeError::OutOfMemory)?;
        for page in 1..BOUNCE_PAGES {
            let address = bounce.phys() + (page * PAGE_BYTES) as u64;
            page_list.write((page - 1) * size_of::<u64>(), &address.to_le_bytes());
        }
        let interrupting = Interrupting {
            device: *device,
            regs: regs.clone(),
            mode: SpinLock::new("nvme-mode", Mode::Polled),
            kept_back: AtomicBool::new(false),
            was_faster: AtomicBool::new(false),
            answered: Signal::new(),
            listening: Listening::new(WHAT, device.location),
        };
        Ok(Self {
            regs,
            capabilities,
            power: Power::Off,
            admin,
            blocks,
            bounce,
            page_list,
            interrupting: Arc::new(interrupting),
            irq: None,
            interrupts: Interrupts::NONE,
            last_id: 0,
        })
    }

    /// Waits until `done` is true of the status register, for at most
    /// `timeout_ms`.
    fn wait_for_status(&self, timeout_ms: u64, done: impl Fn(u32) -> bool) -> bool {
        let deadline = Deadline::after_ms(timeout_ms);
        loop {
            let late = deadline.expired();
            let status = self.regs.read32(register::STATUS);
            // A device that has gone answers with nothing but ones.
            if status == u32::MAX {
                return false;
            }
            if done(status) {
                return true;
            }
            if late {
                return false;
            }
            // Nothing says when it is done, but it may take seconds, in which
            // the other tasks run.
            waiting::rest(&self.interrupting.answered, true);
        }
    }

    /// Resets the controller: it drops what it was doing and forgets its queues,
    /// and from here on it leaves the memory of the driver alone.
    fn switch_off(&mut self) -> Result<(), NvmeError> {
        self.power = Power::Stuck;
        let configuration = self.regs.read32(register::CONFIGURATION);
        self.regs.write32(register::CONFIGURATION, configuration & !(configuration::ENABLE | configuration::SHUT_DOWN));
        if !self.wait_for_status(self.capabilities.ready_timeout_ms, |status| status & status::READY == 0) {
            return Err(NvmeError::DoesNotStop);
        }
        self.power = Power::Off;
        Ok(())
    }

    /// Starts a controller that is off, with the first pair of queues.
    fn switch_on(&mut self) -> Result<(), NvmeError> {
        self.admin.clear();
        let write_wide = |offset: usize, value: u64| {
            self.regs.write32(offset, value as u32);
            self.regs.write32(offset + 4, (value >> 32) as u32);
        };
        self.regs.write32(register::ADMIN_QUEUE_SIZES, nvme::admin_queue_sizes(self.admin.entries));
        write_wide(register::ADMIN_SUBMISSION_QUEUE, self.admin.commands.phys());
        write_wide(register::ADMIN_COMPLETION_QUEUE, self.admin.answers.phys());
        self.power = Power::On;
        self.regs.write32(register::CONFIGURATION, configuration::RUN);
        let timeout_ms = self.capabilities.ready_timeout_ms;
        let up = |status| status & (status::READY | status::FATAL) != 0;
        let in_time = self.wait_for_status(timeout_ms, up);
        // One that has gone answers with nothing but ones, this bit among them.
        if self.regs.read32(register::STATUS) & status::FATAL != 0 {
            return Err(NvmeError::BreaksDown);
        }
        if in_time { Ok(()) } else { Err(NvmeError::DoesNotStart(timeout_ms.div_ceil(1000))) }
    }

    /// Makes the pair of queues for reads and writes.
    fn make_queues(&mut self) -> Result<(), NvmeError> {
        self.blocks.clear();
        let Queues { number, entries, .. } = self.blocks;
        let vector = self.interrupts.arrive().then_some(VECTOR);
        let (commands, answers) = (self.blocks.commands.phys(), self.blocks.answers.phys());
        for command in [
            Command::set_queue_count(1),
            Command::create_completion_queue(number, entries, answers, vector),
            Command::create_submission_queue(number, entries, commands, number),
        ] {
            self.execute(ADMIN, &command, ADMIN_TIMEOUT_MS)
                .map_err(|error| NvmeError::Command("making its queues", error))?;
        }
        Ok(())
    }

    /// Resets the controller and makes it ready for requests again. This takes no
    /// memory and no lock.
    fn restart(&mut self) -> Result<(), NvmeError> {
        self.switch_off()?;
        self.switch_on()?;
        self.make_queues()
    }

    /// Has the controller finish what it has begun, before the power goes away or
    /// the computer is reset. It takes no commands any more.
    fn shut_down(&mut self, timeout_ms: u64) -> bool {
        self.regs.write32(register::CONFIGURATION, configuration::RUN | configuration::SHUT_DOWN);
        let done = self.wait_for_status(timeout_ms, |status| status & status::SHUTDOWN == status::SHUTDOWN_DONE);
        if done {
            self.power = Power::ShutDown;
        }
        done
    }

    /// Has the controller carry a command out that goes to one of the two pairs of
    /// queues. One that fails is given once more if the controller says that it may
    /// do better then.
    fn execute(&mut self, queues: u16, command: &Command, timeout_ms: u64) -> Result<(), CommandError> {
        match self.attempt(queues, command, timeout_ms) {
            Err(CommandError::Failed(Failure { again: true, .. })) => self.attempt(queues, command, timeout_ms),
            outcome => outcome,
        }
    }

    /// Gives the controller a command and waits for the answer.
    fn attempt(&mut self, queues: u16, command: &Command, timeout_ms: u64) -> Result<(), CommandError> {
        let Self { regs, capabilities, admin, blocks, .. } = self;
        let queues = if queues == ADMIN { admin } else { blocks };
        // The highest number has a meaning of its own in later versions.
        self.last_id = (self.last_id + 1) % u16::MAX;
        queues.give(regs, capabilities, command, self.last_id);
        let deadline = Deadline::after_ms(timeout_ms);
        let mut in_vain = false;
        loop {
            // The clock is looked at first: if other tasks had the processor until
            // the time was over, there is one more look at what has happened.
            let late = deadline.expired();
            // An answer to another command than this one is none of a controller
            // that is in its right mind. It is passed over.
            if let Some(answer) = queues.take_answer(regs, capabilities, &self.interrupting)
                && answer.id == self.last_id
            {
                if in_vain {
                    self.interrupting.listening.found_by_looking();
                }
                return answer.outcome.map_err(CommandError::Failed);
            }
            // One that has gone says so as well: it answers with nothing but ones.
            if regs.read32(register::STATUS) & status::FATAL != 0 {
                return Err(CommandError::Broken);
            }
            if late {
                return Err(CommandError::Silent);
            }
            self.interrupting.let_through();
            in_vain = waiting::rest(&self.interrupting.answered, self.interrupts.arrive());
        }
    }

    /// Has the controller describe something, and `read` read it.
    fn identify<T>(
        &mut self,
        what: Identify,
        read: impl FnOnce(&[u8; IDENTIFY_BYTES]) -> T,
    ) -> Result<T, CommandError> {
        self.execute(ADMIN, &Command::identify(what, self.bounce.phys()), ADMIN_TIMEOUT_MS)?;
        let mut page = [0; IDENTIFY_BYTES];
        self.bounce.read(0, &mut page);
        Ok(read(&page))
    }

    /// Where the first `bytes` bytes of the buffer are, as a command says it.
    fn data(&self, bytes: usize) -> Result<Prps, BlockError> {
        // The list for fewer pages is the beginning of the one for all of them,
        // which is in its place already.
        let mut pages = [0; BOUNCE_PAGES];
        nvme::prps(self.bounce.phys(), bytes, &mut pages, self.page_list.phys()).ok_or(BlockError::OutOfRange)
    }

    /// Has the controller interrupt from its next start on. It must be off: some
    /// only look at its start how they are to interrupt for the first pair of
    /// queues.
    fn attach_interrupt(&mut self, device: &pci::Device) {
        let context = {
            let mut list = INTERRUPTING.lock();
            list.push(self.interrupting.clone());
            list.len() - 1
        };
        let kinds = Kinds { msi_x: true, msi: true };
        self.irq = waiting::attach(WHAT, device, kinds, on_interrupt, context);
        *self.interrupting.mode.lock() = self.irq.as_ref().map_or(Mode::Polled, Irq::mode);
    }

    /// The controller has answered a command, so it must have interrupted.
    /// Relies on that from here on, if it is so.
    fn check_interrupt(&mut self, device: &pci::Device) {
        let answered = &self.interrupting.answered;
        self.irq = self.irq.take().and_then(|irq| waiting::has_arrived(WHAT, device, irq, answered));
        self.interrupts = self.irq.as_ref().map_or(Interrupts::NONE, Irq::interrupts);
    }
}

/// A controller that has been taken over, and what it says about its
/// namespaces.
pub struct Host {
    location: pci::Location,
    engine: Engine,
    pub version: Version,
    pub info: ControllerInfo,
    /// Those that are in use, with their numbers.
    pub namespaces: Vec<(u32, Result<NamespaceInfo, Unused>)>,
    /// Whether there may be more of them than were looked at.
    pub more: bool,
}

/// Takes over an NVMe controller and asks it for its namespaces.
pub fn init(device: &pci::Device) -> Result<Host, NvmeError> {
    let mut engine = Engine::new(device)?;
    // The firmware may have used it, or left it switched on.
    engine.switch_off()?;
    engine.attach_interrupt(device);
    engine.switch_on()?;
    let version = Version(engine.regs.read32(register::VERSION));
    let failed = |error| NvmeError::Command("asking what it is", error);
    let info = engine.identify(Identify::Controller, nvme::parse_controller).map_err(failed)?;
    engine.check_interrupt(device);
    let mut host = Host {
        location: device.location,
        engine,
        version,
        info,
        namespaces: Vec::new(),
        more: false,
    };
    host.find_namespaces().map_err(|error| NvmeError::Command("asking for its namespaces", error))?;
    Ok(host)
}

impl Host {
    /// Asks for every namespace there is.
    fn find_namespaces(&mut self) -> Result<(), CommandError> {
        // A controller that is too old for a list, or that has none, is asked for
        // each number there can be, and says of most that nothing is there.
        let listed = if self.version >= Version::WITH_NAMESPACE_LIST {
            let list = |page: &_| nvme::namespaces(page).take(MOST_NAMESPACES + 1).collect::<Vec<u32>>();
            match self.engine.identify(Identify::NamespacesAfter(0), list) {
                Ok(numbers) => Some(numbers),
                Err(CommandError::Failed(_)) => None,
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        let is_listed = listed.is_some();
        let mut numbers =
            listed.unwrap_or_else(|| (1..=self.info.namespaces).take(MOST_NAMESPACES + 1).collect());
        self.more = numbers.len() > MOST_NAMESPACES;
        numbers.truncate(MOST_NAMESPACES);
        for number in numbers {
            let found = match self.engine.identify(Identify::Namespace(number), nvme::parse_namespace) {
                Ok(Ok(size)) => Ok(size),
                Ok(Err(NamespaceError::Empty)) | Err(CommandError::Failed(_)) if !is_listed => continue,
                Ok(Err(error)) => Err(Unused::Format(error)),
                Err(CommandError::Failed(failure)) => Err(Unused::Failed(failure)),
                Err(error) => return Err(error),
            };
            self.namespaces.push((number, found));
        }
        Ok(())
    }

    /// Most bytes a command moves.
    pub fn max_bytes(&self) -> usize {
        self.info.max_bytes.map_or(BOUNCE_BYTES, |bytes| BOUNCE_BYTES.min(bytes as usize))
    }

    /// Makes the controller ready for requests, and a disk of each namespace that
    /// can be one, with its number.
    pub fn start(self) -> Result<Vec<(u32, NvmeDisk)>, NvmeError> {
        let max_bytes = self.max_bytes();
        let Self { location, mut engine, info, namespaces, .. } = self;
        let usable: Vec<(u32, NamespaceInfo)> =
            namespaces.into_iter().filter_map(|(number, found)| Some((number, found.ok()?))).collect();
        if usable.is_empty() {
            return Ok(Vec::new());
        }
        engine.make_queues()?;
        let controller = Arc::new(Mutex::new(
            "nvme",
            Controller {
                location,
                engine,
                info,
                max_bytes,
                in_use: usable.len(),
                silent: false,
                given_up: false,
                after_panic: false,
                explained: 0,
            },
        ));
        let disk = |(number, size)| {
            let controller = controller.clone();
            (number, NvmeDisk { controller, namespace: number, size })
        };
        Ok(usable.into_iter().map(disk).collect())
    }
}

/// A controller that is ready for requests. The disks on it share it.
struct Controller {
    location: pci::Location,
    engine: Engine,
    info: ControllerInfo,
    max_bytes: usize,
    /// How many of its disks have not been stopped yet.
    in_use: usize,
    /// The last request had no answer.
    silent: bool,
    /// It is not used any more.
    given_up: bool,
    /// The kernel has panicked, and only the report of that is still written.
    after_panic: bool,
    /// Failures that were explained in the log.
    explained: u32,
}

impl Controller {
    /// Has a request carried out.
    fn request(&mut self, command: &Command, timeout_ms: u64) -> Result<(), BlockError> {
        if self.given_up || self.engine.power != Power::On {
            return Err(BlockError::DeviceError);
        }
        match self.engine.execute(BLOCKS, command, timeout_ms) {
            // There is no log any more, and no second try after this one.
            Err(error) if self.after_panic => {
                self.given_up = true;
                Err(if error == CommandError::Silent { BlockError::Timeout } else { BlockError::DeviceError })
            }
            Ok(()) => {
                self.silent = false;
                Ok(())
            }
            Err(CommandError::Failed(failure)) => {
                self.silent = false;
                // The list of disks only says that the request failed.
                if self.explained < LOGGED_FAILURES {
                    self.explained += 1;
                    log_info!("NVMe controller at {}: {failure}", self.location);
                }
                Err(BlockError::DeviceError)
            }
            Err(error) => {
                self.recover(error);
                Err(if error == CommandError::Silent { BlockError::Timeout } else { BlockError::DeviceError })
            }
        }
    }

    /// Resets the controller after `error`, so that an answer that comes late is
    /// not taken for the one to a later command.
    ///
    /// If that was done for the request before this one too, resetting it does not
    /// help. It is given up then: every further request would take all its time to
    /// fail, and hold up whoever makes it.
    fn recover(&mut self, error: CommandError) {
        let location = self.location;
        if core::mem::replace(&mut self.silent, true) {
            self.given_up = true;
            let _ = self.engine.switch_off();
            log_fail!(
                "NVMe controller at {location} — {error}, and that was so before it was reset, too; it is not used until the next start"
            );
            return;
        }
        match self.engine.restart() {
            Ok(()) => log_info!("NVMe controller at {location}: {error}; it was reset"),
            Err(reason) => {
                self.given_up = true;
                if self.engine.power == Power::On {
                    let _ = self.engine.switch_off();
                }
                log_fail!(
                    "NVMe controller at {location} — {error}, and after its reset {reason}; it is not used until the next start"
                );
            }
        }
    }

    /// Reads `blocks` blocks from the block `first` on into `buffer`, which has just
    /// the room for them. They are not more than one command moves.
    fn read(&mut self, namespace: u32, first: u64, blocks: u16, buffer: &mut [u8]) -> Result<(), BlockError> {
        let place = self.engine.data(buffer.len())?;
        self.request(&Command::read(namespace, first, blocks, place), IO_TIMEOUT_MS)?;
        self.engine.bounce.read(0, buffer);
        Ok(())
    }

    /// The same for writing.
    fn write(&mut self, namespace: u32, first: u64, blocks: u16, data: &[u8]) -> Result<(), BlockError> {
        let place = self.engine.data(data.len())?;
        self.engine.bounce.write(0, data);
        self.request(&Command::write(namespace, first, blocks, place), IO_TIMEOUT_MS)
    }

    fn flush(&mut self, namespace: u32) -> Result<(), BlockError> {
        // What such a controller says is written is on the medium.
        if !self.info.write_cache {
            return Ok(());
        }
        self.request(&Command::flush(namespace), FLUSH_TIMEOUT_MS)
    }

    /// One of the disks is not used any more. With the last of them the controller
    /// is told that the power may go away. Returns whether it was the last.
    fn leave(&mut self) -> Result<bool, BlockError> {
        self.in_use = self.in_use.saturating_sub(1);
        if self.in_use > 0 {
            return Ok(false);
        }
        if self.given_up {
            return Err(BlockError::DeviceError);
        }
        if self.engine.shut_down(self.info.shutdown_ms as u64) { Ok(true) } else { Err(BlockError::Timeout) }
    }

    /// Takes a disk that has left into use again, with the controller. It has to be
    /// the one that is known: somebody may have exchanged it.
    fn come_back(&mut self, namespace: u32, size: NamespaceInfo) -> Result<(), BlockError> {
        if self.given_up {
            return Err(BlockError::DeviceError);
        }
        if self.engine.power == Power::ShutDown {
            self.engine.restart().map_err(|_| BlockError::DeviceError)?;
        }
        let info = self.engine.identify(Identify::Controller, nvme::parse_controller);
        let found = self.engine.identify(Identify::Namespace(namespace), nvme::parse_namespace);
        let (Ok(info), Ok(found)) = (info, found) else {
            return Err(BlockError::DeviceError);
        };
        if (info.model, info.serial) != (self.info.model, self.info.serial) || found != Ok(size) {
            return Err(BlockError::Removed);
        }
        self.in_use += 1;
        Ok(())
    }
}

/// A namespace of an NVMe controller.
pub struct NvmeDisk {
    controller: Arc<Mutex<Controller>>,
    namespace: u32,
    size: NamespaceInfo,
}

impl NvmeDisk {
    fn sectors(&self) -> Sectors {
        Sectors {
            count: self.size.blocks,
            bytes: self.size.block_bytes,
        }
    }
}

impl Disk for NvmeDisk {
    fn about(&self) -> About {
        let info = self.controller.lock().info;
        About {
            model: info.model.to_string(),
            serial: info.serial.to_string(),
            removable: false,
        }
    }

    fn stop(&mut self, _power_off: bool) -> Result<&'static str, BlockError> {
        let mut controller = self.controller.lock();
        let flushed = controller.flush(self.namespace);
        // Also before a restart: the firmware resets the controller then, and one
        // that was not told beforehand takes that for a power cut.
        let last = controller.leave();
        flushed?;
        Ok(match (controller.info.write_cache, last?) {
            (true, true) => "write cache flushed, shut down",
            (true, false) => "write cache flushed",
            (false, true) => "no write cache, shut down",
            (false, false) => "no write cache",
        })
    }

    fn suspend(&mut self) -> Result<(), BlockError> {
        let mut controller = self.controller.lock();
        controller.flush(self.namespace)?;
        controller.leave().map(|_| ())
    }

    fn resume(&mut self, _deep: bool) -> Result<(), BlockError> {
        // Whether the controller lost its power or not, it was shut down.
        self.controller.lock().come_back(self.namespace, self.size)
    }

    fn emergency(&mut self) -> bool {
        // Whoever is in the middle of a request never comes to its end. What it has
        // left behind does not matter: the controller and the queues begin anew.
        self.controller.break_open();
        let Some(mut controller) = self.controller.try_lock() else {
            return false;
        };
        controller.after_panic = true;
        !controller.given_up && controller.engine.restart().is_ok()
    }
}

impl BlockDevice for NvmeDisk {
    fn sector_count(&self) -> u64 {
        self.sectors().units()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.size.block_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let mut first = self.sectors().first_of(lba, buffer.len())?;
        // At least a page, so it is a whole number of blocks, too.
        let max_bytes = self.controller.lock().max_bytes;
        // The other disks of the controller get their turn after each piece.
        for piece in buffer.chunks_mut(max_bytes) {
            let blocks = (piece.len() / self.size.block_bytes as usize) as u16;
            self.controller.lock().read(self.namespace, first, blocks, piece)?;
            first += blocks as u64;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let mut first = self.sectors().first_of(lba, data.len())?;
        let max_bytes = self.controller.lock().max_bytes;
        for piece in data.chunks(max_bytes) {
            let blocks = (piece.len() / self.size.block_bytes as usize) as u16;
            self.controller.lock().write(self.namespace, first, blocks, piece)?;
            first += blocks as u64;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.controller.lock().flush(self.namespace)
    }
}
