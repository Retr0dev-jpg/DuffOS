//! Runs the programs that are in the tables of the firmware: the namespace that the
//! DSDT and the SSDTs describe, and whoever asks it for something.
//!
//! What the programs mean and how they are run is in [`duffos_aml`], and what they
//! get at in this computer in [`super::host`]. Here is the one [`Machine`] there is,
//! and how a task gets to it. What drivers ask is in [`super::firmware`].
//!
//! One thing is asked at a time, and it may take a while: a method can sleep, for ten
//! seconds at most ([`duffos_aml::Limits`]). So the lock is a mutex, and nobody asks
//! from an interrupt or with a spin lock held.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_aml::{Error, Limits, Loaded, Machine, PciRoot, Started, Value};
use duffos_kcore::acpi::SleepType;

use super::ec::{self, Found};
use super::host::KernelHost;
use super::{Acpi, Table, events};
use crate::klog::log_info;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskId};

/// The spaces the devices are told of, by their numbers in a table: the configuration
/// of the PCI devices, and the memory of the clock. The third is [`ec`]'s.
const PCI_CONFIGURATION: u8 = 2;
const CLOCK: u8 = 5;

/// How long the task `kernel` waits for an answer. The limits of the interpreter end
/// each question far sooner.
const ANSWER_TIMEOUT_MS: u64 = 60_000;
/// How long the shutdown waits for whoever is asking something, and how long the
/// firmware gets then to get ready for it.
const BUSY_TIMEOUT_MS: u64 = 2_000;
const PREPARE_MS: u64 = 2_000;
/// How many lines about what was forgiven a question writes to the log.
const MAX_REMARKS: usize = 8;

/// What the tables have become.
pub struct Firmware {
    pub machine: Machine,
    pub host: KernelHost,
    /// Where the PCI buses begin.
    pub roots: Vec<PciRoot>,
    /// What was switched on for a device, and for which.
    #[cfg(feature = "crash-test")]
    pub users: alloc::collections::BTreeSet<(duffos_aml::NodeId, duffos_aml::NodeId)>,
}

static FIRMWARE: Mutex<Option<Firmware>> = Mutex::new("acpi", None);

/// Runs `work` on a stack that is large enough for the interpreter. The task `kernel`
/// is on the stack that the firmware has given it, and nobody knows how much of that is
/// left; nothing would notice its end either. All others have one of their own. `None`
/// if there is no task to be had, or no answer.
fn with_room<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if task::current() != TaskId::KERNEL {
        return Some(work());
    }
    let answer = Arc::new(SpinLock::new("acpi-answer", None));
    let place = answer.clone();
    let task = task::spawn("acpi", move || {
        let value = work();
        *place.lock() = Some(value);
    });
    if !task::join(task.ok()?, ANSWER_TIMEOUT_MS) {
        return None;
    }
    answer.lock().take()
}

/// Asks the tables something. `None` if nobody runs them on this computer.
pub fn ask<T: Send + 'static>(work: impl FnOnce(&mut Firmware) -> T + Send + 'static) -> Option<T> {
    with_room(move || {
        let mut firmware = FIRMWARE.lock();
        let firmware = firmware.as_mut()?;
        let answer = work(firmware);
        log_remarks(&mut firmware.machine);
        // Whatever is asked for can end with a table that says something.
        if firmware.machine.has_notifications() {
            events::tell_the_task();
        }
        Some(answer)
    })?
}

/// What the interpreter has forgiven the tables.
fn log_remarks(machine: &mut Machine) {
    let remarks = machine.take_remarks();
    for remark in remarks.iter().take(MAX_REMARKS) {
        log_info!("Forgiven to the tables of the firmware: {remark}");
    }
    if remarks.len() > MAX_REMARKS {
        log_info!("Forgiven to the tables of the firmware: {} more things", remarks.len() - MAX_REMARKS);
    }
}

/// What came of reading the tables.
pub struct Namespace {
    /// Each table by its name, and what came of it.
    pub tables: Vec<(String, Result<Loaded, Error>)>,
    pub objects: usize,
    pub devices: usize,
    /// The memory it takes.
    pub bytes: usize,
}

/// Reads the DSDT and the tables that go with it. `None` if that cannot be done: the
/// kernel does not know its own memory, or has none for it.
pub fn load(acpi: &'static Acpi, dsdt: &'static Table) -> Option<Namespace> {
    with_room(move || {
        let (free, _) = phys::frame_counts();
        let usual = Limits::default();
        let limits = Limits { memory_bytes: usual.memory_bytes.min(free * PAGE_SIZE as usize / 8), ..usual };
        let mut machine = Machine::new(dsdt.revision, limits);
        let mut host = KernelHost::new(acpi)?;
        let further = acpi.tables().filter(|table| matches!(&table.signature, b"SSDT" | b"PSDT"));
        let mut tables = Vec::new();
        for table in [dsdt].into_iter().chain(further) {
            let name = match table.name().as_str() {
                "" => String::from(table.signature()),
                name => format!("{} \"{name}\"", table.signature()),
            };
            let loaded = machine.load(&mut host, &name, table.body());
            tables.push((name, loaded));
        }
        log_remarks(&mut machine);
        let namespace = Namespace { tables, objects: machine.objects(), devices: machine.devices().count(), bytes: machine.held_bytes() };
        *FIRMWARE.lock() = Some(Firmware {
            machine,
            host,
            roots: Vec::new(),
            #[cfg(feature = "crash-test")]
            users: Default::default(),
        });
        Some(namespace)
    })?
}

/// What came of getting the devices of the firmware ready.
pub struct Ready {
    pub started: Started,
    /// Why the firmware was not told that the interrupts go to the I/O APICs, if it has
    /// a method for that.
    pub not_told: Option<Error>,
    /// The embedded controller, if this computer has one.
    pub controller: Option<Found>,
}

/// Tells the firmware which interrupt controllers are in use and which spaces its
/// tables can reach, and has it get its devices ready.
pub fn start_devices() -> Option<Ready> {
    ask(|firmware| {
        let Firmware { machine, host, roots, .. } = firmware;
        /// What `\_PIC` is given for the I/O APICs.
        const IO_APICS: u64 = 1;
        let told = machine.find("\\_PIC").map(|_| machine.evaluate(host, "\\_PIC", &[Value::Integer(IO_APICS)]));
        // Before the start they are only noted, and each device is told when it is its
        // turn.
        machine.connect_region(host, PCI_CONFIGURATION);
        machine.connect_region(host, CLOCK);
        ec::connect_early(machine, host);
        let started = machine.start(host);
        *roots = machine.pci_roots(host);
        Ready { started, not_told: told.and_then(Result::err), controller: ec::connect(machine, host) }
    })
}

/// What the firmware says when the computer is to be switched off.
pub struct Prepared {
    /// Whether it wanted to be told, and what came of it.
    pub told: Option<Result<(), Error>>,
    /// What is written into the registers that switch it off, as the tables say.
    pub sleep_type: Result<Option<SleepType>, Error>,
}

/// Somebody else is asking the tables something, and does not come to an end.
pub struct Busy;

/// Tells the firmware that the computer is about to be switched off, and asks how that is
/// done. `None` if nobody runs its tables.
pub fn prepare_power_off() -> Option<Result<Prepared, Busy>> {
    /// The state in which the computer is off.
    const SOFT_OFF: u8 = 5;
    with_room(|| {
        let Some(mut firmware) = FIRMWARE.lock_timeout(BUSY_TIMEOUT_MS) else {
            return Some(Err(Busy));
        };
        let Firmware { machine, host, .. } = firmware.as_mut()?;
        machine.limit_time(PREPARE_MS);
        let sleep_type = machine.sleep_type(host, SOFT_OFF).map(|found| found.map(|found| SleepType { a: found.a, b: found.b }));
        let told = machine.find("\\_PTS").map(|_| machine.evaluate(host, "\\_PTS", &[Value::Integer(SOFT_OFF.into())]).map(|_| ()));
        log_remarks(machine);
        Some(Ok(Prepared { told, sleep_type }))
    })?
}
