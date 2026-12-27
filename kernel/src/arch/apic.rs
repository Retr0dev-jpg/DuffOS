//! Local APIC: interrupt acknowledgement, the system timer, and what processors
//! send each other.
//!
//! Both access methods are supported: the classic memory-mapped xAPIC and,
//! when the firmware has already switched the CPU to it, x2APIC through MSRs.
//! All processors use the one that the first of them was found in.

use core::fmt;
use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use super::cpu::{self, IrqGuard};
use super::interrupts::{self, APIC_ERROR_VECTOR, InterruptFrame, SPURIOUS_VECTOR, TIMER_VECTOR};
use super::percpu;
use crate::mm::paging;
use crate::time::Deadline;

const MSR_APIC_BASE: u32 = 0x1B;
const APIC_BASE_X2APIC: u64 = 1 << 10;
const APIC_BASE_ENABLE: u64 = 1 << 11;
const APIC_BASE_ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;
/// MSR of the x2APIC register that corresponds to xAPIC offset 0.
const MSR_X2APIC_BASE: u32 = 0x800;

// Register offsets in the xAPIC page. The x2APIC MSR is `0x800 + offset / 16`.
const REG_ID: u32 = 0x020;
const REG_VERSION: u32 = 0x030;
const REG_TASK_PRIORITY: u32 = 0x080;
const REG_EOI: u32 = 0x0B0;
const REG_SPURIOUS: u32 = 0x0F0;
const REG_ERROR_STATUS: u32 = 0x280;
/// Interrupt command register: its lower half sends, its upper half says to
/// whom. In x2APIC mode it is a single register of 64 bits.
const REG_COMMAND: u32 = 0x300;
const REG_COMMAND_TARGET: u32 = 0x310;
const REG_LVT_TIMER: u32 = 0x320;
const REG_LVT_LINT0: u32 = 0x350;
const REG_LVT_LINT1: u32 = 0x360;
const REG_LVT_ERROR: u32 = 0x370;
const REG_TIMER_INITIAL: u32 = 0x380;
const REG_TIMER_CURRENT: u32 = 0x390;
const REG_TIMER_DIVIDE: u32 = 0x3E0;

const SPURIOUS_APIC_ENABLE: u32 = 1 << 8;
/// The interrupt sent before this one has not left yet (xAPIC mode only).
const COMMAND_PENDING: u32 = 1 << 12;
/// Has to be set for every kind of interrupt but one that DuffOS does not send.
const COMMAND_ASSERT: u32 = 1 << 14;
/// The kinds of interrupts that have no vector of their own.
const COMMAND_NMI: u32 = 0b100 << 8;
const COMMAND_INIT: u32 = 0b101 << 8;
const COMMAND_STARTUP: u32 = 0b110 << 8;
/// How long an interrupt may take to leave. It takes a few cycles; an APIC that
/// does not get rid of it any more must not stop the system.
const SEND_TIMEOUT_US: u64 = 1_000;
const LVT_MASKED: u32 = 1 << 16;
const LVT_DELIVERY_NMI: u32 = 0b100 << 8;
const LVT_TIMER_PERIODIC: u32 = 1 << 17;
/// Divide configuration value for "divide by 16".
const TIMER_DIVIDE_BY_16: u32 = 0b0011;
/// The divisor selected by [`TIMER_DIVIDE_BY_16`].
pub const TIMER_DIVISOR: u64 = 16;

const MODE_DISABLED: u8 = 0;
const MODE_XAPIC: u8 = 1;
const MODE_X2APIC: u8 = 2;

/// The highest APIC ID that can be reached in xAPIC mode. The one after it means
/// all processors.
const LAST_XAPIC_ID: u32 = 254;

static MODE: AtomicU8 = AtomicU8::new(MODE_DISABLED);
/// Address of the xAPIC register page.
static MMIO_BASE: AtomicU64 = AtomicU64::new(0);
/// What the first processor has in the register that says where its APIC is and in
/// which mode, without the bit that says that it is the first one.
static BASE_MSR: AtomicU64 = AtomicU64::new(0);
/// Number of APIC error interrupts and the most recent error status.
static ERROR_COUNT: AtomicU64 = AtomicU64::new(0);
static LAST_ERROR: AtomicU64 = AtomicU64::new(0);

/// Why the local APIC could not be enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApicError {
    /// CPUID reports no local APIC.
    NotSupported,
    /// The register page could not be mapped.
    MapFailed(paging::MapError),
}

impl fmt::Display for ApicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApicError::NotSupported => f.write_str("CPU has no local APIC"),
            ApicError::MapFailed(error) => write!(f, "cannot map the APIC registers: {error}"),
        }
    }
}

/// Facts about the local APIC, for the boot log.
#[derive(Debug, Clone, Copy)]
pub struct ApicReport {
    pub id: u32,
    pub version: u8,
    pub x2apic: bool,
}

fn read(register: u32) -> u32 {
    match MODE.load(Ordering::Relaxed) {
        // SAFETY: in xAPIC mode MMIO_BASE is the mapped register page and
        // `register` is a valid offset inside it.
        MODE_XAPIC => unsafe {
            core::ptr::read_volatile((MMIO_BASE.load(Ordering::Relaxed) + register as u64) as *const u32)
        },
        // SAFETY: in x2APIC mode every register used here exists as an MSR.
        MODE_X2APIC => unsafe { cpu::rdmsr(MSR_X2APIC_BASE + register / 16) as u32 },
        _ => 0,
    }
}

fn write(register: u32, value: u32) {
    match MODE.load(Ordering::Relaxed) {
        // SAFETY: as in `read`.
        MODE_XAPIC => unsafe {
            core::ptr::write_volatile((MMIO_BASE.load(Ordering::Relaxed) + register as u64) as *mut u32, value)
        },
        // SAFETY: as in `read`.
        MODE_X2APIC => unsafe { cpu::wrmsr(MSR_X2APIC_BASE + register / 16, value as u64) },
        _ => {}
    }
}

/// Where the registers of the local APIC are in memory, or would be if it were not
/// in x2APIC mode. Zero before [`init`].
pub fn address() -> u64 {
    BASE_MSR.load(Ordering::Acquire) & APIC_BASE_ADDRESS
}

/// Enables the local APIC of the boot CPU with all local interrupt sources
/// masked except the error interrupt and the NMI line.
pub fn init() -> Result<ApicReport, ApicError> {
    if cpu::cpuid(1, 0).edx & (1 << 9) == 0 {
        return Err(ApicError::NotSupported);
    }
    // SAFETY: the APIC base MSR exists on every CPU with a local APIC.
    let mut base_msr = unsafe { cpu::rdmsr(MSR_APIC_BASE) };
    if base_msr & APIC_BASE_ENABLE == 0 {
        base_msr |= APIC_BASE_ENABLE;
        // SAFETY: setting the global enable bit is always permitted.
        unsafe { cpu::wrmsr(MSR_APIC_BASE, base_msr) };
    }
    // Test builds only: neither QEMU's nor VMware's firmware hands the CPU
    // over in x2APIC mode, so this build plays the part of one that does,
    // to run the code below that deals with it.
    #[cfg(feature = "force-x2apic")]
    if base_msr & APIC_BASE_X2APIC == 0 && cpu::cpuid(1, 0).ecx & (1 << 21) != 0 {
        base_msr |= APIC_BASE_X2APIC;
        // SAFETY: the CPU reports x2APIC support and its APIC is enabled in
        // xAPIC mode, which is the state the switch is permitted from.
        unsafe { cpu::wrmsr(MSR_APIC_BASE, base_msr) };
    }
    let base = base_msr & APIC_BASE_ADDRESS;
    let x2apic = base_msr & APIC_BASE_X2APIC != 0;
    BASE_MSR.store(base_msr & (APIC_BASE_ADDRESS | APIC_BASE_ENABLE | APIC_BASE_X2APIC), Ordering::Release);
    if x2apic {
        MODE.store(MODE_X2APIC, Ordering::Release);
    } else {
        let mapped = paging::map_mmio(base, 0x1000).map_err(ApicError::MapFailed)?;
        MMIO_BASE.store(mapped, Ordering::Release);
        MODE.store(MODE_XAPIC, Ordering::Release);
    }

    interrupts::register_handler(APIC_ERROR_VECTOR, on_error);
    set_up();
    Ok(ApicReport {
        id: id(),
        version: read(REG_VERSION) as u8,
        x2apic,
    })
}

/// Masks the sources of interrupts inside the local APIC of this processor, but
/// for errors, and lets those from outside in. The line with which the board
/// reports that something is badly wrong (NMI) leads to all of them; one is enough
/// to say so, and that is the first.
fn set_up() {
    let from_board = if percpu::index() == 0 { LVT_DELIVERY_NMI } else { LVT_MASKED };
    write(REG_TASK_PRIORITY, 0);
    write(REG_LVT_TIMER, LVT_MASKED);
    write(REG_LVT_LINT0, LVT_MASKED);
    write(REG_LVT_LINT1, from_board);
    write(REG_LVT_ERROR, APIC_ERROR_VECTOR as u32);
    write(REG_ERROR_STATUS, 0);
    write(REG_SPURIOUS, SPURIOUS_APIC_ENABLE | SPURIOUS_VECTOR as u32);
    // Clear any interrupt the firmware left in service.
    write(REG_EOI, 0);
    percpu::this().apic_id.store(id(), Ordering::Relaxed);
}

/// Enables the local APIC of a further processor, in the mode of the first one.
/// Interrupts must be masked.
pub fn init_this_cpu() {
    const MODE_BITS: u64 = APIC_BASE_ENABLE | APIC_BASE_X2APIC;
    let wanted = BASE_MSR.load(Ordering::Acquire);
    // SAFETY: the first processor has this register, and the others are of the
    // same kind.
    let found = unsafe { cpu::rdmsr(MSR_APIC_BASE) };
    let rest = found & !(MODE_BITS | APIC_BASE_ADDRESS) | wanted & APIC_BASE_ADDRESS;
    let write_mode = |mode: u64| {
        // SAFETY: the address is the one that the first processor has its own
        // APIC at, and the steps below are the ones that are allowed.
        unsafe { cpu::wrmsr(MSR_APIC_BASE, rest | mode) }
    };
    if found & MODE_BITS != wanted & MODE_BITS {
        // The way back from x2APIC mode leads through "off", and the way there
        // through xAPIC mode.
        if found & APIC_BASE_X2APIC != 0 {
            write_mode(0);
        }
        write_mode(APIC_BASE_ENABLE);
    }
    write_mode(wanted & MODE_BITS);
    set_up();
}

/// Whether an interrupt can be sent to the processor with this APIC ID.
pub fn can_reach(target: u32) -> bool {
    MODE.load(Ordering::Relaxed) == MODE_X2APIC || target <= LAST_XAPIC_ID
}

/// APIC ID of the CPU the kernel runs on.
pub fn id() -> u32 {
    let raw = read(REG_ID);
    if MODE.load(Ordering::Relaxed) == MODE_X2APIC { raw } else { raw >> 24 }
}

/// Sends the interrupt `vector` to the processor with the APIC ID `target`,
/// which may be this one. What was written to memory before is there for it.
pub fn send(target: u32, vector: u8) {
    // An ordinary interrupt, for which every vector has a gate.
    command(target, vector as u32);
}

/// Puts a processor back to where it was when it was switched on, whatever it is
/// doing: it waits for [`send_startup`] then.
pub fn send_init(target: u32) {
    command(target, COMMAND_INIT);
}

/// Has a processor that waits for it begin in the page with the number `page`, in
/// 16-bit mode.
pub fn send_startup(target: u32, page: u8) {
    command(target, COMMAND_STARTUP | page as u32);
}

/// Interrupts a processor that has its interrupts masked.
pub fn send_nmi(target: u32) {
    command(target, COMMAND_NMI);
}

/// Sends an interrupt of the kind and with the vector that `command` says.
fn command(target: u32, command: u32) {
    let command = COMMAND_ASSERT | command;
    // An interrupt handler must not send one of its own between the halves.
    let _irq = IrqGuard::new();
    if MODE.load(Ordering::Relaxed) == MODE_X2APIC {
        cpu::fence_before_msr();
        // SAFETY: the register exists in x2APIC mode. What the functions above
        // send does no harm to memory by itself: where a processor begins that is
        // started is up to its caller.
        unsafe { cpu::wrmsr(MSR_X2APIC_BASE + REG_COMMAND / 16, (target as u64) << 32 | command as u64) };
        return;
    }
    let deadline = Deadline::after_us(SEND_TIMEOUT_US);
    while read(REG_COMMAND) & COMMAND_PENDING != 0 && !deadline.expired() {
        cpu::pause();
    }
    write(REG_COMMAND_TARGET, target << 24);
    write(REG_COMMAND, command);
}

/// Signals the end of the interrupt currently being serviced.
#[inline]
pub fn end_of_interrupt() {
    write(REG_EOI, 0);
}

/// Reads and clears the error status register.
fn take_error_status() -> u32 {
    write(REG_ERROR_STATUS, 0);
    read(REG_ERROR_STATUS)
}

/// Handler of the APIC error interrupt: records the error for later report.
fn on_error(_frame: &mut InterruptFrame) {
    LAST_ERROR.store(take_error_status() as u64, Ordering::Relaxed);
    ERROR_COUNT.fetch_add(1, Ordering::Relaxed);
}

/// Number of APIC errors seen so far and the status bits of the last one.
pub fn error_statistics() -> (u64, u32) {
    (ERROR_COUNT.load(Ordering::Relaxed), LAST_ERROR.load(Ordering::Relaxed) as u32)
}

/// Starts the timer as a free-running down counter from `u32::MAX` with its
/// interrupt masked. Used to measure the timer frequency.
pub fn timer_start_measurement() {
    write(REG_TIMER_DIVIDE, TIMER_DIVIDE_BY_16);
    write(REG_LVT_TIMER, LVT_MASKED);
    write(REG_TIMER_INITIAL, u32::MAX);
}

/// Number of timer ticks elapsed since [`timer_start_measurement`].
pub fn timer_elapsed() -> u32 {
    u32::MAX - read(REG_TIMER_CURRENT)
}

/// Starts the timer in periodic mode: an interrupt on [`TIMER_VECTOR`] every
/// `count` timer ticks.
pub fn timer_start_periodic(count: u32) {
    timer_start(TIMER_VECTOR as u32 | LVT_TIMER_PERIODIC, count);
}

/// Starts the timer so that it interrupts once, on [`TIMER_VECTOR`], after `count` timer ticks.
pub fn timer_start_once(count: u32) {
    timer_start(TIMER_VECTOR as u32, count);
}

/// Starts the timer with this entry in the vector table, which says how it goes.
///
/// It is stopped before that. Otherwise the count that is still there from the last time would
/// hold for the new way until the new one is written. If the timer was to come once and very
/// soon, that would be a period of some nanoseconds. A virtual machine takes it at its
/// word: it has a timer that is due again before it is done with it, never gets to the end of
/// that, and stands still as a whole, before the processor has written the new count.
fn timer_start(entry: u32, count: u32) {
    write(REG_TIMER_INITIAL, 0);
    write(REG_TIMER_DIVIDE, TIMER_DIVIDE_BY_16);
    write(REG_LVT_TIMER, entry);
    write(REG_TIMER_INITIAL, count.max(1));
}

/// What the timer still counts down to its next interrupt.
pub fn timer_left() -> u32 {
    read(REG_TIMER_CURRENT)
}

/// Stops the timer and masks its interrupt.
pub fn timer_stop() {
    write(REG_LVT_TIMER, LVT_MASKED);
    write(REG_TIMER_INITIAL, 0);
}
