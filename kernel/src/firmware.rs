//! The firmware, after it was left behind: the services that it goes on offering
//! while the system runs.
//!
//! There are two things that nobody else can do. It keeps the *variables* that say
//! which system the computer starts ([`read`], [`write`]), and where neither ACPI nor
//! the chipset turns the computer off, it may ([`reset`]).
//!
//! # A call
//!
//! It is code that nobody here has seen, with every right the kernel has. So
//!
//! * there is one call at a time, on whichever processor;
//! * interrupts are masked, and the vector registers are lent to it
//!   ([`fpu::lend`]): it knows nothing of tasks and of what a program is calculating.
//!   It must not wait for anything then, and mostly it does not. Writing to a slow
//!   memory chip takes it some milliseconds, in which the other processors go on;
//! * it has page tables of its own ([`crate::mm::firmware`]), and its memory can be
//!   written to and run with those alone;
//! * what goes in and out is in a buffer of the kernel at a physical address, since
//!   there are firmwares that hand the address on to a part of theirs that knows no
//!   other.
//!
//! # When it goes wrong
//!
//! A mistake in there is one in the kernel: the system stops, and the panic screen
//! says what the firmware was asked for. That must not happen at every start. So the
//! kernel asks the firmware for nothing by itself, and before a program of the system
//! does, a file says on the disk what is about to happen ([`MARK`]). It is taken away
//! when nothing was asked for a while. A start that finds it knows that the last one
//! did not come back from there. That can have been the power, so the first time it only
//! remembers what was asked for ([`ONCE`]) and goes on as before. If a start ends with the
//! same once more, before the firmware has come back from it, that was no coincidence: from
//! then on it is asked for no variable any more, until somebody wants it to be tried again
//! ([`try_again`]), after an update of the firmware for instance. The page Start of Settings
//! and Recovery say so, and have a button for that. What counts as the same is in
//! [`duffos_boot::ended`].
//!
//! What a program may ask for at all is in [`duffos_boot::variables`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use duffos_boot::ended::Ended;
use duffos_boot::runtime::{self, Access, HEAD_BYTES, Kind, Layout};
use duffos_boot::variables::MAX_BYTES;
use duffos_fs::{FileSystem, FsError, WriteMode};
use duffos_lang::{Plain, Say, Speaker, say};
use uefi::runtime::{ResetType, VariableAttributes, VariableVendor};
use uefi::{Guid, Status, guid};

use crate::arch::{cpu, fpu};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::memmap::{PhysicalMemoryMap, RegionKind};
use crate::mm::{firmware as tables, paging};
use crate::sync::{HardwareCell, InitCell, Mutex};
use crate::task::{self, TaskId};
use crate::{fs, time};

/// Says that the firmware is being asked for a variable. It is there as long as that
/// may go wrong, and for a moment longer.
const MARK: &str = "/System/firmware.txt";
/// What a start has ended with once ([`Ended`]). It is there until the firmware has come back
/// from that.
const ONCE: &str = "/System/firmware-once.txt";
/// How long nothing is asked for before the file is taken away.
const QUIET_MS: u64 = 2_000;
/// How long the file system is waited for before a call and in the shutdown, for that
/// file.
const BUSY_MS: u64 = 5_000;
/// How long the task `kernel` waits for it, which has other things to do.
const TICK_BUSY_MS: u64 = 250;
/// When it is tried again to take the file away after the disk has failed.
const RETRY_MS: u64 = 60_000;
/// What is left free in the memory of the firmware. There are computers that do not
/// start any more once it is full, and what was written over takes room as well until
/// the next start.
const RESERVE_BYTES: u64 = 5 * 1024;

/// The table of the firmware that says which of its memory is what.
const MEMORY_ATTRIBUTES: Guid = guid!("dcfa911d-26eb-469f-a220-38b7dc461220");
/// The table that says which services there are after the start.
const RUNTIME_PROPERTIES: Guid = guid!("eb66918a-7eef-402a-842e-931d21c38ae9");

type GetVariable = unsafe extern "efiapi" fn(*const u16, *const Guid, *mut u32, *mut usize, *mut u8) -> Status;
type SetVariable = unsafe extern "efiapi" fn(*const u16, *const Guid, u32, usize, *const u8) -> Status;
type QueryVariableInfo = unsafe extern "efiapi" fn(u32, *mut u64, *mut u64, *mut u64) -> Status;
/// As the specification declares it, except that this type admits that the call can
/// come back.
type ResetSystem = unsafe extern "efiapi" fn(ResetType, Status, usize, *const u8);

/// A service of the firmware that is used here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Service {
    GetVariable = 1,
    SetVariable,
    QueryVariableInfo,
    ResetSystem,
}

impl Service {
    const ALL: [Self; 4] = [Self::GetVariable, Self::SetVariable, Self::QueryVariableInfo, Self::ResetSystem];

    /// Its name in the specification.
    fn name(self) -> &'static str {
        match self {
            Service::GetVariable => "GetVariable",
            Service::SetVariable => "SetVariable",
            Service::QueryVariableInfo => "QueryVariableInfo",
            Service::ResetSystem => "ResetSystem",
        }
    }

    /// Its bit in the table that says which services there are.
    fn bit(self) -> u32 {
        match self {
            Service::GetVariable => 0x10,
            Service::SetVariable => 0x40,
            Service::ResetSystem => 0x400,
            Service::QueryVariableInfo => 0x2000,
        }
    }
}

/// What was found at the start, and stays.
struct Services {
    /// The page tables for the time of a call.
    root: u64,
    get_variable: Option<GetVariable>,
    set_variable: Option<SetVariable>,
    query_variable_info: Option<QueryVariableInfo>,
    reset_system: Option<ResetSystem>,
}

static SERVICES: InitCell<Services> = InitCell::new();

/// The [`Service`] that is being asked for, zero for none. For the panic screen, and so
/// that [`reset`] does not call the firmware in the middle of something else.
static INSIDE: AtomicU8 = AtomicU8::new(0);

/// What belongs to the one who is asking.
struct Asking {
    /// Two starts have ended with this, so nobody is asked for anything.
    spoiled: Option<String>,
    /// What one start has ended with, and none has come back from since.
    ended: Ended,
    /// The disk has another list of that than this one.
    is_ended_news: bool,
    /// What the file on the disk says, if it is there or may be there.
    marked: Option<String>,
    /// When something was asked for last, or the file could not be taken away.
    last: u64,
    /// How long after that it is taken away.
    wait_ms: u64,
    /// How often variables were read and written.
    reads: u32,
    writes: u32,
}

static ASKING: Mutex<Asking> = Mutex::new("firmware", Asking {
    spoiled: None,
    ended: Ended::new(),
    is_ended_news: false,
    marked: None,
    last: 0,
    wait_ms: QUIET_MS,
    reads: 0,
    writes: 0,
});

/// Whether it is left alone. For who only wants to know that, and must not wait for a call.
static IS_LEFT_ALONE: AtomicBool = AtomicBool::new(false);

/// The shutdown is past the point up to which the firmware may be asked for its
/// variables.
static STOPPED: AtomicBool = AtomicBool::new(false);

/// What goes into a call and comes out of it. It is a part of the kernel's image, which
/// lies at its physical address.
#[repr(C, align(4096))]
struct Exchange {
    name: [u16; NAME_CHARS + 1],
    vendor: Guid,
    attributes: u32,
    size: usize,
    /// The three answers of `QueryVariableInfo`: how much room there is for variables,
    /// how much of it is free, and how large one can be.
    room: [u64; 3],
    data: [u8; MAX_BYTES],
}

/// The longest name there is among those that may be used has 22 characters.
const NAME_CHARS: usize = 31;

/// Only for the holder of [`ASKING`].
static EXCHANGE: HardwareCell<Exchange> = HardwareCell::new(Exchange {
    name: [0; NAME_CHARS + 1],
    vendor: VariableVendor::GLOBAL_VARIABLE.0,
    attributes: 0,
    size: 0,
    room: [0; 3],
    data: [0; MAX_BYTES],
});

/// Why the firmware did not do what it was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// It has no such service while the system runs, or none that can be used.
    NotOffered,
    /// Two starts have ended in the middle of this.
    Spoiled(String),
    /// There is hardly any room left in its memory.
    NoRoom,
    /// What it has is longer than anything that belongs there.
    TooLong,
    /// What it said, and for which service.
    Said { service: &'static str, status: Status },
}

impl Say for Failure {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Failure::NotOffered => say!(to, "the firmware does not let its variables be used while the system runs"),
            Failure::Spoiled(what) => {
                say!(to, "two starts ended when the firmware was asked for this: {what}", what = Plain(what))
            }
            Failure::NoRoom => say!(to, "the memory of the firmware is almost full"),
            Failure::TooLong => say!(to, "the firmware has something in it that is too long"),
            Failure::Said { service, status } => {
                let status = format!("{status:?}");
                say!(to, "{service} answers {status}", service = Plain(service), status = Plain(&status))
            }
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Looks at what the firmware has left, and builds the page tables for it. Called once,
/// when there is a heap and before any other processor runs.
pub fn prepare(map: &PhysicalMemoryMap) {
    let Some(found) = find_services() else {
        log_warn!("Services of the firmware — it has none for a system that runs");
        return;
    };
    let regions: Vec<runtime::Region> = map
        .regions()
        .iter()
        .filter(|region| region.runtime || matches!(region.kind, RegionKind::RuntimeCode | RegionKind::RuntimeData))
        .map(|region| runtime::Region {
            start: region.start,
            end: region.end(),
            kind: match region.kind {
                RegionKind::RuntimeCode => Kind::Code,
                RegionKind::RuntimeData => Kind::Data,
                _ => Kind::Other,
            },
            cached: region.cached && region.kind != RegionKind::Mmio,
        })
        .collect();
    let table = found.attributes.and_then(attributes_table);
    let layout = Layout::new(&regions, table);
    let (root, count) = match tables::build(&layout) {
        Ok(built) => built,
        Err(error) => {
            log_warn!("Services of the firmware — no page tables for them: {error}");
            return;
        }
    };
    let kib = |access| layout.bytes(access) / 1024;
    log_ok!(
        "Built page tables for the services of the firmware ({count} tables; {} KiB of code, {} KiB of data, {} KiB of device memory)",
        kib(Access::Code) + kib(Access::CodeAndData),
        kib(Access::Data) + kib(Access::ReadOnly),
        kib(Access::Device)
    );
    if layout.passed_over != 0 {
        log_info!("{} entries of its memory attributes table do not fit its memory map", layout.passed_over);
    }
    match layout.bytes(Access::CodeAndData) {
        0 => {}
        bytes => log_info!(
            "The firmware does not say whether {} KiB of its memory are code or data: they can be both while one of its services runs",
            bytes / 1024
        ),
    }

    let Found { get_variable, set_variable, query_variable_info, reset_system, offered, .. } = found;
    let services = Services {
        root,
        get_variable: usable(get_variable, get_variable as usize, Service::GetVariable, &layout, offered),
        set_variable: usable(set_variable, set_variable as usize, Service::SetVariable, &layout, offered),
        query_variable_info: query_variable_info
            .and_then(|query| usable(query, query as usize, Service::QueryVariableInfo, &layout, offered)),
        reset_system: usable(reset_system, reset_system as usize, Service::ResetSystem, &layout, offered),
    };
    // Nobody else does this.
    let _ = SERVICES.set(services);
}

/// The service itself, if its code is where code of the firmware may be.
fn usable<F>(function: F, address: usize, service: Service, layout: &Layout, offered: u32) -> Option<F> {
    if offered & service.bit() == 0 {
        log_info!("The firmware does not offer {} while the system runs", service.name());
        return None;
    }
    if !layout.can_run(address as u64, 1) {
        log_warn!("Service {} of the firmware — it is not in the memory for its code", service.name());
        return None;
    }
    Some(function)
}

/// What the tables of the firmware say.
struct Found {
    get_variable: GetVariable,
    set_variable: SetVariable,
    query_variable_info: Option<QueryVariableInfo>,
    reset_system: ResetSystem,
    /// A bit for each service that there is.
    offered: u32,
    /// Where the memory attributes table is.
    attributes: Option<u64>,
}

fn find_services() -> Option<Found> {
    /// The table of the services has this one since that version of UEFI.
    const QUERY_SINCE: u32 = 2 << 16;

    let system_table = uefi::table::system_table_raw()?;
    // SAFETY: the firmware keeps the system table and those it leads to in memory of the
    // type "runtime services data", which stays as it is, and which the kernel's page
    // tables map at its physical address. This only reads.
    let (services, tables) = unsafe {
        let system = system_table.as_ref();
        let services = system.runtime_services.as_ref()?;
        let tables = if system.configuration_table.is_null() {
            &[][..]
        } else {
            core::slice::from_raw_parts(system.configuration_table, system.number_of_configuration_table_entries)
        };
        (services, tables)
    };
    let table = |guid: Guid| {
        tables.iter().find(|entry| entry.vendor_guid == guid).map(|entry| entry.vendor_table as u64).filter(|&at| at != 0)
    };
    let offered = match table(RUNTIME_PROPERTIES) {
        Some(at) if at.is_multiple_of(4) && paging::is_identity_mapped(at, 8) => {
            // SAFETY: the address is mapped and aligned, and nobody writes there. The
            // table is its version and its length in half a word each, and then the bits.
            unsafe { ((at + 4) as *const u32).read() }
        }
        // Without the table all of them are there.
        _ => u32::MAX,
    };
    // SAFETY: every pair is one function of the specification, whose arguments have the
    // same size and meaning in both types: numbers instead of types that `uefi` has made
    // for them, and `ResetSystem` that may come back.
    let (get_variable, set_variable, query_variable_info, reset_system) = unsafe {
        (
            core::mem::transmute::<*const (), GetVariable>(services.get_variable as *const ()),
            core::mem::transmute::<*const (), SetVariable>(services.set_variable as *const ()),
            core::mem::transmute::<*const (), QueryVariableInfo>(services.query_variable_info as *const ()),
            core::mem::transmute::<*const (), ResetSystem>(services.reset_system as *const ()),
        )
    };
    let has_query = services.header.revision.0 >= QUERY_SINCE;
    Some(Found {
        get_variable,
        set_variable,
        query_variable_info: has_query.then_some(query_variable_info),
        reset_system,
        offered,
        attributes: table(MEMORY_ATTRIBUTES),
    })
}

/// The bytes of the memory attributes table at this address, if it is one.
fn attributes_table(at: u64) -> Option<&'static [u8]> {
    if !paging::is_identity_mapped(at, HEAD_BYTES as u64) {
        return None;
    }
    // SAFETY: the address is mapped. The table is in memory of the boot services, which
    // the kernel leaves as it is, so nobody writes there.
    let head = unsafe { &*(at as *const [u8; HEAD_BYTES]) };
    let bytes = runtime::table_bytes(head)?;
    // SAFETY: as above.
    paging::is_identity_mapped(at, bytes as u64).then(|| unsafe { core::slice::from_raw_parts(at as *const u8, bytes) })
}

/// Looks whether the last start ended in the middle of a call, and whether that was so before.
/// Once the root file system is there.
pub fn start() {
    let Some(services) = SERVICES.get() else {
        return;
    };
    if services.get_variable.is_none() && services.set_variable.is_none() {
        log_info!("The variables of the firmware cannot be used while the system runs");
        return;
    }
    if !fs::is_mounted() {
        return;
    }
    let mut asking = ASKING.lock();
    asking.ended = match fs::read_first(ONCE, 4096) {
        Ok(bytes) => Ended::parse(&bytes),
        Err(FsError::NotFound) => Ended::new(),
        Err(error) => {
            log_warn!("Variables of the firmware — {ONCE}: {error}");
            Ended::new()
        }
    };
    let text = match fs::read_first(MARK, 256) {
        Ok(bytes) => bytes,
        // Nothing is asked for here: the firmware shows what it is worth when somebody
        // needs it.
        Err(FsError::NotFound) => {
            log_ok!("Started access to the variables of the firmware (none is read before a program asks)");
            return;
        }
        Err(error) => {
            log_warn!("Variables of the firmware — {MARK}: {error}");
            return;
        }
    };
    let text = String::from_utf8_lossy(&text);
    let what = text.lines().next().unwrap_or("").trim();
    if asking.ended.add(what) {
        log_warn!(
            "Variables of the firmware — two starts ended when the firmware was asked for this: {what}; they are not used until somebody has it tried again (Settings, page Start)"
        );
        asking.spoiled = Some(what.into());
        IS_LEFT_ALONE.store(true, Ordering::Release);
        return;
    }
    log_warn!(
        "Variables of the firmware — the last start ended when the firmware was asked for this: {what}; that can have been the power, so they are used until it happens once more"
    );
    // In this order: if the power goes in between nothing is remembered, and the firmware has
    // one attempt more. The other way round this would count twice.
    let is_kept = fs::quietly(BUSY_MS, |volume| volume.remove(MARK).and_then(|()| keep(&asking.ended, volume)));
    if let Err(error) = is_kept.unwrap_or(Err(FsError::InUse)) {
        log_warn!("Variables of the firmware — {ONCE}: {error}; what is on the disk stays as it is");
    }
}

/// Whether nobody asks the firmware for its variables, because starts have ended with that.
pub fn is_left_alone() -> bool {
    IS_LEFT_ALONE.load(Ordering::Acquire)
}

/// Somebody wants the firmware to be asked again, and everything that was held against it to
/// be forgotten.
pub fn try_again() -> Result<(), FsError> {
    let mut asking = ASKING.lock();
    // It may be asked for something at this moment, which has its own file.
    if asking.spoiled.is_none() {
        return Ok(());
    }
    for file in [MARK, ONCE] {
        match fs::remove(file) {
            Ok(()) | Err(FsError::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    asking.is_good_again();
    asking.is_ended_news = false;
    log_info!("The firmware is asked for its variables again, as somebody has wished");
    Ok(())
}

/// Writes the list on the disk anew, or takes it away if there is nothing on it.
fn keep(ended: &Ended, volume: &mut dyn FileSystem) -> Result<(), FsError> {
    match ended.text() {
        Some(text) => volume.write(ONCE, text.as_bytes(), WriteMode::Replace),
        None => match volume.remove(ONCE) {
            Err(FsError::NotFound) => Ok(()),
            result => result,
        },
    }
}

/// Whether its variables can be read and written, as far as that is known without asking for
/// one. If they are left alone because two starts ended with them, whoever asks for one
/// hears that.
pub fn has_variables() -> bool {
    SERVICES.get().is_some_and(|services| services.get_variable.is_some() && services.set_variable.is_some())
}

/// Asks the firmware for something, with everything the head of this file says.
/// `None` if it is being asked for something else, which can only be if that never came
/// back.
fn call<R>(services: &Services, service: Service, f: impl FnOnce() -> R) -> Option<R> {
    INSIDE.compare_exchange(0, service as u8, Ordering::SeqCst, Ordering::SeqCst).ok()?;
    let result = fpu::lend(|| {
        let before = cpu::read_cr3();
        // SAFETY: the tables map the kernel, this stack and what `f` uses as those that
        // were loaded do. Interrupts are masked, so nothing else runs with them on this
        // processor.
        unsafe { cpu::write_cr3(services.root) };
        let result = f();
        // It may have come back with interrupts on, against the rules.
        cpu::disable_interrupts();
        // SAFETY: the tables that were loaded before. They have not gone away: that takes
        // an answer of this processor.
        unsafe { cpu::write_cr3(before) };
        result
    });
    INSIDE.store(0, Ordering::SeqCst);
    Some(result)
}

/// The service that a processor is inside of at this moment, for the panic screen.
pub fn inside() -> Option<&'static str> {
    let number = INSIDE.load(Ordering::SeqCst);
    Service::ALL.into_iter().find(|service| *service as u8 == number).map(Service::name)
}

/// Goes back to the kernel's page tables, in a panic: what comes then needs the
/// registers of devices. Interrupts must be masked.
pub fn leave_its_tables() {
    let root = SERVICES.get().map(|services| services.root);
    if root == Some(cpu::read_cr3()) {
        // SAFETY: the kernel's own tables map all of the kernel, this stack included, as
        // those of the firmware do.
        unsafe { cpu::write_cr3(paging::kernel_root()) };
    }
}

impl Asking {
    /// Makes sure that the firmware may be asked, and writes down what is about to
    /// happen: which variable is written, or that some are read. (To write the file for
    /// each of those would cost more than it tells.)
    fn begin(&mut self, service: Service, name: &str) -> Result<(), Failure> {
        if STOPPED.load(Ordering::Relaxed) {
            return Err(Failure::NotOffered);
        }
        if let Some(what) = &self.spoiled {
            if fs::metadata(MARK) != Err(FsError::NotFound) {
                return Err(Failure::Spoiled(what.clone()));
            }
            log_info!("{MARK} is gone: the firmware is asked for its variables again");
            self.is_good_again();
        }
        let what = match service {
            Service::SetVariable => format!("{} {name}", service.name()),
            _ => String::from(service.name()),
        };
        if self.marked.as_ref() != Some(&what) {
            let text = format!(
                "{what}\n\n\
                 DuffOS asks the firmware of this computer for this at the moment. If the file is still\n\
                 there after a start, the last one did not get over it. The second time DuffOS leaves the\n\
                 variables of the firmware alone. Settings, page Start, has them tried again.\n"
            );
            // Without the file the firmware is asked all the same: it is there for the
            // case that this goes wrong, and it goes right nearly always.
            // What it has come back from before that goes first: a start that ends now is no
            // second time for it.
            let written = fs::quietly(BUSY_MS, |volume| {
                if self.is_ended_news {
                    keep(&self.ended, volume)?;
                }
                volume.write(MARK, text.as_bytes(), WriteMode::Replace)
            });
            match written {
                Some(Ok(())) => self.is_ended_news = false,
                Some(Err(error)) => log_warn!("Variables of the firmware — {MARK}: {error}"),
                None => log_warn!("Variables of the firmware — {MARK}: the file system is in use"),
            }
            // Also if that has failed: a part of it may be there, and the next call for the
            // same is not to wait for the disk again.
            self.marked = Some(what);
        }
        self.last = time::uptime_ms();
        self.wait_ms = QUIET_MS;
        // It takes the file away later on.
        task::wake(TaskId::KERNEL);
        Ok(())
    }

    /// The firmware has come back, and goes on being asked for a while perhaps.
    fn came_back(&mut self) {
        self.last = time::uptime_ms();
        if let Some(what) = &self.marked {
            self.is_ended_news |= self.ended.came_back(what);
        }
    }

    /// Nothing is held against the firmware any more.
    fn is_good_again(&mut self) {
        self.spoiled = None;
        IS_LEFT_ALONE.store(false, Ordering::Release);
        self.is_ended_news |= self.ended != Ended::new();
        self.ended = Ended::new();
    }

    /// Takes the file away, for which it waits for the file system for at most
    /// `timeout_ms` milliseconds. One that stays there would make the next start believe
    /// that this one ended in the firmware, so whoever does not get that done tries again.
    fn end(&mut self, timeout_ms: u64) -> Result<(), Stays> {
        if self.marked.is_none() {
            return Ok(());
        }
        let is_news = self.is_ended_news;
        let result = fs::quietly(timeout_ms, |volume| {
            match volume.remove(MARK) {
                Ok(()) | Err(FsError::NotFound) => {}
                Err(error) => return Err(error),
            }
            if is_news { keep(&self.ended, volume) } else { Ok(()) }
        });
        let result = match result {
            Some(Ok(())) => {
                self.marked = None;
                self.is_ended_news = false;
                return Ok(());
            }
            Some(Err(error)) => Stays::Failed(error),
            None => Stays::InUse,
        };
        self.last = time::uptime_ms();
        Err(result)
    }
}

/// Why the file is still there.
enum Stays {
    /// The file system is in use.
    InUse,
    Failed(FsError),
}

impl Stays {
    /// Says it, and what comes of it.
    fn log(&self) {
        let why = match self {
            Stays::InUse => String::from("the file system is in use"),
            Stays::Failed(error) => format!("{error}"),
        };
        log_warn!(
            "Variables of the firmware — {MARK} cannot be taken away: {why}; if it is still there at the next start, that takes it for a sign that this one ended there"
        );
    }
}

/// Puts the name into the buffer.
fn set_name(exchange: &mut Exchange, name: &str) {
    exchange.name = [0; NAME_CHARS + 1];
    // Those that may be used are short, and all of their characters are ASCII.
    exchange.name.iter_mut().take(NAME_CHARS).zip(name.encode_utf16()).for_each(|(unit, value)| *unit = value);
    exchange.vendor = VariableVendor::GLOBAL_VARIABLE.0;
}

/// Reads a variable with the GUID of the specification. `None` if there is none with
/// this name. The caller has made sure that it is one that may be read.
pub fn read(name: &str) -> Result<Option<Vec<u8>>, Failure> {
    let mut asking = ASKING.lock();
    read_with(&mut asking, name)
}

fn read_with(asking: &mut Asking, name: &str) -> Result<Option<Vec<u8>>, Failure> {
    let services = SERVICES.get().ok_or(Failure::NotOffered)?;
    let get_variable = services.get_variable.ok_or(Failure::NotOffered)?;
    asking.begin(Service::GetVariable, name)?;
    // SAFETY: the buffer belongs to the holder of the lock, which `asking` is from.
    let exchange = unsafe { &mut *EXCHANGE.get() };
    set_name(exchange, name);
    exchange.size = MAX_BYTES;
    let status = call(services, Service::GetVariable, || {
        // SAFETY: this is the function of the firmware, in its own page tables, which was
        // found where its code is. It reads the name and the GUID and writes at most as
        // many bytes as `size` says, all of them in the buffer.
        unsafe {
            get_variable(
                exchange.name.as_ptr(),
                &raw const exchange.vendor,
                &raw mut exchange.attributes,
                &raw mut exchange.size,
                exchange.data.as_mut_ptr(),
            )
        }
    });
    asking.came_back();
    asking.reads += 1;
    match status.ok_or(Failure::NotOffered)? {
        Status::SUCCESS => Ok(Some(exchange.data[..exchange.size.min(MAX_BYTES)].to_vec())),
        Status::NOT_FOUND => Ok(None),
        Status::BUFFER_TOO_SMALL => Err(Failure::TooLong),
        Status::UNSUPPORTED => Err(Failure::NotOffered),
        status => Err(Failure::Said { service: Service::GetVariable.name(), status }),
    }
}

/// Writes a variable with the GUID of the specification, which is kept over a restart;
/// without any data, takes it away. The caller has made sure that it is one that may be
/// written, and that `data` belongs into it.
///
/// What is there already is not written again: the memory behind it wears out, and
/// every call is a risk.
pub fn write(name: &str, data: &[u8]) -> Result<(), Failure> {
    /// What the specification asks for with these variables.
    const KEPT: VariableAttributes = VariableAttributes::NON_VOLATILE
        .union(VariableAttributes::BOOTSERVICE_ACCESS)
        .union(VariableAttributes::RUNTIME_ACCESS);

    let mut asking = ASKING.lock();
    let services = SERVICES.get().ok_or(Failure::NotOffered)?;
    let set_variable = services.set_variable.ok_or(Failure::NotOffered)?;
    if services.get_variable.is_some() {
        let there = read_with(&mut asking, name)?;
        if there.as_deref().unwrap_or(&[]) == data {
            return Ok(());
        }
    }
    asking.begin(Service::SetVariable, name)?;
    // SAFETY: the buffer belongs to the holder of the lock.
    let exchange = unsafe { &mut *EXCHANGE.get() };
    if !data.is_empty() && !has_room(services, exchange, KEPT.bits(), data.len()) {
        asking.came_back();
        return Err(Failure::NoRoom);
    }
    set_name(exchange, name);
    exchange.data[..data.len()].copy_from_slice(data);
    // Taking one away is writing nothing, with no attributes either.
    let attributes = if data.is_empty() { 0 } else { KEPT.bits() };
    #[cfg(feature = "crash-test")]
    let set_variable = test_hooks::in_place_of(set_variable);
    let status = call(services, Service::SetVariable, || {
        // SAFETY: as in `read_with`. It reads as many bytes as it is told there are.
        unsafe {
            set_variable(
                exchange.name.as_ptr(),
                &raw const exchange.vendor,
                attributes,
                data.len(),
                exchange.data.as_ptr(),
            )
        }
    });
    asking.came_back();
    match status.ok_or(Failure::NotOffered)? {
        Status::SUCCESS => {}
        // Somebody else has taken it away, the firmware itself perhaps.
        Status::NOT_FOUND if data.is_empty() => {}
        Status::UNSUPPORTED => return Err(Failure::NotOffered),
        status => return Err(Failure::Said { service: Service::SetVariable.name(), status }),
    }
    asking.writes += 1;
    if data.is_empty() {
        log_info!("Took the variable {name} of the firmware away");
    } else {
        log_info!("Wrote the variable {name} of the firmware ({} bytes)", data.len());
    }
    Ok(())
}

/// Whether so many bytes more leave enough of the firmware's memory free. If it does not
/// say how much there is, nobody knows, and it is left to decide for itself.
fn has_room(services: &Services, exchange: &mut Exchange, attributes: u32, bytes: usize) -> bool {
    let Some(query) = services.query_variable_info else {
        return true;
    };
    exchange.room = [0; 3];
    let room = exchange.room.as_mut_ptr();
    let status = call(services, Service::QueryVariableInfo, || {
        // SAFETY: as in `read_with`. It writes three numbers, for which there is room.
        unsafe { query(attributes, room, room.add(1), room.add(2)) }
    });
    let [all, free, _] = exchange.room;
    let needed = (bytes + size_of_val(&exchange.name)) as u64 + RESERVE_BYTES;
    status != Some(Status::SUCCESS) || all == 0 || free >= needed
}

/// Takes the file away that says what the firmware is asked for, once nothing was for a
/// while. For the task `kernel`. Answers how many milliseconds there are until it has to
/// look again; `None` if there is nothing to look for.
pub fn tick() -> Option<u64> {
    let Some(mut asking) = ASKING.try_lock() else {
        return Some(QUIET_MS);
    };
    asking.marked.as_ref()?;
    let since = time::uptime_ms().saturating_sub(asking.last);
    if since < asking.wait_ms {
        return Some(asking.wait_ms - since);
    }
    match asking.end(TICK_BUSY_MS) {
        Ok(()) => return None,
        // It will not be in use for ever.
        Err(Stays::InUse) => asking.wait_ms = QUIET_MS,
        Err(failed) => {
            if asking.wait_ms != RETRY_MS {
                asking.wait_ms = RETRY_MS;
                failed.log();
            }
        }
    }
    Some(asking.wait_ms)
}

/// Asks the firmware for no variable any more. Before the root file system goes.
pub fn stop() {
    if SERVICES.get().is_none_or(|services| services.get_variable.is_none() && services.set_variable.is_none()) {
        return;
    }
    STOPPED.store(true, Ordering::Relaxed);
    let Some(mut asking) = ASKING.lock_timeout(BUSY_MS) else {
        log_fail!("Variables of the firmware — a task that did not stop is still using them");
        return;
    };
    if let Err(stays) = asking.end(BUSY_MS) {
        stays.log();
    }
    let (reads, writes) = (asking.reads, asking.writes);
    log_ok!("Stopped access to the variables of the firmware (read {reads} times, changed {writes} times)");
}

/// What the firmware can be asked to do with the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reset {
    PowerOff,
    Restart,
}

/// Asks the firmware to turn the machine off or to restart it, with the service
/// `ResetSystem`.
///
/// Returns `false` if the firmware offers no such thing. Returns `true` if the service
/// was called and came back without having done anything, which the specification rules
/// out but firmware does anyway.
///
/// For the end of the shutdown: interrupts are masked, and no other task runs.
pub fn reset(kind: Reset) -> bool {
    let Some((services, reset_system)) = SERVICES.get().and_then(|services| Some((services, services.reset_system?))) else {
        return false;
    };
    let kind = match kind {
        Reset::PowerOff => ResetType::SHUTDOWN,
        Reset::Restart => ResetType::COLD,
    };
    // SAFETY: this is the function of the firmware, in its own page tables. The arguments
    // ask for a plain reset without anything more to say about it.
    call(services, Service::ResetSystem, || unsafe { reset_system(kind, Status::SUCCESS, 0, core::ptr::null()) }).is_some()
}

/// Lets a test see a firmware that does what it must not. Only in test builds.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use super::*;

    /// What the next `SetVariable` does instead of writing: zero for nothing special.
    static NEXT: AtomicU8 = AtomicU8::new(0);
    const CRASHES: u8 = 1;
    const HANGS: u8 = 2;

    /// The next variable that is written makes the firmware crash, or stand still.
    /// `None` if none can be written.
    pub fn spoil_next_write(hangs: bool) -> Option<()> {
        SERVICES.get()?.set_variable?;
        NEXT.store(if hangs { HANGS } else { CRASHES }, Ordering::Relaxed);
        Some(())
    }

    /// What is called for `SetVariable`.
    pub(super) fn in_place_of(real: SetVariable) -> SetVariable {
        match NEXT.swap(0, Ordering::Relaxed) {
            CRASHES => crashes,
            HANGS => hangs,
            _ => real,
        }
    }

    unsafe extern "efiapi" fn crashes(name: *const u16, _: *const Guid, _: u32, _: usize, _: *const u8) -> Status {
        // SAFETY: not safe at all, on purpose. Nothing is mapped at the beginning of the
        // memory, so this is a page fault.
        unsafe { core::ptr::null_mut::<u16>().write_volatile(name.read_volatile()) };
        Status::SUCCESS
    }

    unsafe extern "efiapi" fn hangs(_: *const u16, _: *const Guid, _: u32, _: usize, _: *const u8) -> Status {
        loop {
            cpu::pause();
        }
    }

    /// Writes to the code of the firmware what is there already, with its own page tables
    /// loaded. That is a page fault if it has said what its code is. `None` if there is
    /// none to write to.
    pub fn write_to_its_code() -> Option<()> {
        let _asking = ASKING.lock();
        let services = SERVICES.get()?;
        let code = services.get_variable? as *mut u8;
        call(services, Service::GetVariable, || {
            // SAFETY: the byte stays the one it is, if this does not fail.
            unsafe { code.write_volatile(code.read_volatile()) }
        })
    }

    /// Runs the code of the firmware with the page tables of the kernel, as somebody
    /// might who gets the kernel to jump there: a page fault.
    pub fn run_it_outside() -> Option<()> {
        let _asking = ASKING.lock();
        let get_variable = SERVICES.get()?.get_variable?;
        let (name, vendor) = (core::ptr::null(), core::ptr::null());
        let (attributes, size, data) = (core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());
        // SAFETY: it refuses a call without a name, if it is reached at all.
        let _ = fpu::lend(|| unsafe { get_variable(name, vendor, attributes, size, data) });
        Some(())
    }
}
