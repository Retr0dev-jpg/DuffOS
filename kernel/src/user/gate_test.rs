//! Test builds only: what there is to see of the way into the kernel and out of it
//! ([`crate::arch::gate`]).
//!
//! * Where parts of the kernel are ([`places`]), for a program that tries to read them, and
//!   what the processor said to that ([`error_code_of`]): that the page is not there, or that
//!   it is there and not to be touched.
//! * NMIs that come back ([`send_nmis`]). One processor sends them to the others for a while,
//!   and they arrive wherever those are: in a program, in the kernel, or between any two
//!   instructions on the way from the one to the other. Each looks whether it has found the
//!   page tables and IBRS as they have to be at that place, and puts them back. A
//!   mistake is a panic. Outside of this test an NMI stops the system.
//! * A way out that the processor refuses ([`leave_for_nowhere`]).

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_abi::{Error, test};

use super::Process;
use super::access::copy_out;
use crate::arch::cpu::{self, IrqGuard};
use crate::arch::interrupts::{InterruptFrame, vector};
use crate::arch::percpu::{self, MAX_CPUS};
use crate::arch::{apic, gate, gdt, interrupts};
use crate::klog::log_info;
use crate::mm::paging::{self, USER_END};
use crate::task;
use crate::time::Deadline;
use crate::util::FixedString;

/// How long the last NMIs may take to arrive.
const PATIENCE_MS: u64 = 10_000;
/// A pause between two of them has up to so many turns, so that they do not come at the same
/// moments over and over.
const MOST_TURNS: u64 = 256;

/// The last page fault that ended a program: its number in the upper half, and what the
/// processor said in the lower one.
static LAST_FAULT: AtomicU64 = AtomicU64::new(0);

/// An NMI is one of the test, and comes back.
static EXPECTED: AtomicBool = AtomicBool::new(false);
/// How many each processor was sent, and how many it has got.
static SENT: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
static ARRIVED: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
/// How many have found a program, and how many the kernel.
static IN_PROGRAMS: AtomicU64 = AtomicU64::new(0);
static IN_KERNEL: AtomicU64 = AtomicU64::new(0);
/// How many came on the way in or out, and at which bytes of its code, a bit for each.
static ON_THE_WAY: AtomicU64 = AtomicU64::new(0);
static AT: [AtomicU64; gate::CODE_BYTES / 64] = [const { AtomicU64::new(0) }; gate::CODE_BYTES / 64];

pub fn call(process: &Process, what: u64, a: u64) -> Result<u64, Error> {
    match what {
        test::GATE_PLACES => {
            let mut record = [0u8; size_of::<[u64; test::GATE_PLACE_COUNT]>()];
            for (bytes, place) in record.as_chunks_mut().0.iter_mut().zip(places(process)) {
                *bytes = place.to_le_bytes();
            }
            copy_out(process, a, &record)?;
            Ok(0)
        }
        test::GATE_FAULT => error_code_of(a).ok_or(Error::NotFound),
        test::GATE_NMI => send_nmis(u16::try_from(a).map_err(|_| Error::BadArgument)?),
        test::GATE_REFUSED => leave_for_nowhere(),
        _ => Err(Error::BadArgument),
    }
}

/// Addresses of parts of the kernel, in the order that [`test::GATE_PLACES`] says; zero for
/// one that there is not.
fn places(process: &Process) -> [u64; test::GATE_PLACE_COUNT] {
    let on_the_stack = 0u64;
    let _irq = IrqGuard::new();
    let [segments, states] = gdt::pages().map(|(start, _)| start);
    let entry_page = gate::test_hooks::entry_page();
    let hidden = [
        // What the kernel knows of a program lies in its heap.
        &raw const *process as u64,
        &raw const on_the_stack as u64,
        call as fn(&Process, u64, u64) -> Result<u64, Error> as usize as u64,
        &raw const LAST_FAULT as u64,
        paging::kernel_root(),
        gdt::emergency_stacks(percpu::index())[1] - size_of::<u64>() as u64,
        interrupts::table_of_the_short_way(),
    ];
    let shown = [gate::code(), interrupts::table_of_the_gate(), segments, states, entry_page];
    let mut all = [0; test::GATE_PLACE_COUNT];
    for (place, found) in all.iter_mut().zip(hidden.into_iter().chain(shown)) {
        *place = found;
    }
    all
}

/// A page fault is about to end the program with this number.
pub fn note_fault(program: u32, frame: &InterruptFrame) {
    if frame.vector == vector::PAGE_FAULT {
        LAST_FAULT.store((program as u64) << 32 | frame.error_code & 0xFFFF_FFFF, Ordering::Release);
    }
}

fn error_code_of(program: u64) -> Option<u64> {
    let last = LAST_FAULT.load(Ordering::Acquire);
    (last != 0 && last >> 32 == program).then_some(last & 0xFFFF_FFFF)
}

/// Whether the NMI in `frame` belongs to the test. Then it has been counted, and what it has
/// interrupted can go on.
pub fn is_expected(frame: &InterruptFrame) -> bool {
    if !EXPECTED.load(Ordering::Acquire) {
        return false;
    }
    let way = frame.rip.wrapping_sub(gate::code());
    if frame.cs & 3 == 3 {
        IN_PROGRAMS.fetch_add(1, Ordering::Relaxed);
    } else if way < gate::CODE_BYTES as u64 {
        ON_THE_WAY.fetch_add(1, Ordering::Relaxed);
        AT[way as usize / 64].fetch_or(1 << (way % 64), Ordering::Relaxed);
    } else {
        IN_KERNEL.fetch_add(1, Ordering::Relaxed);
    }
    if gate::is_used() {
        gate::test_hooks::check_what_was_found(frame);
    }
    ARRIVED[percpu::index()].fetch_add(1, Ordering::Release);
    true
}

/// Sends NMIs to all other processors for so many milliseconds, to each the next one when the
/// last has arrived, and says in the log where they came. With one processor it only waits for
/// those that somebody else sends. Returns how many have arrived.
fn send_nmis(milliseconds: u16) -> Result<u64, Error> {
    for counter in SENT.iter().chain(&ARRIVED).chain([&IN_PROGRAMS, &IN_KERNEL, &ON_THE_WAY]).chain(&AT) {
        counter.store(0, Ordering::Relaxed);
    }
    EXPECTED.store(true, Ordering::Release);
    // Whoever sends some from outside has to wait for this: before it, one stops the system.
    log_info!("NMIs come back for the next {milliseconds} ms");
    let is_there = |number: usize| ARRIVED[number].load(Ordering::Acquire) >= SENT[number].load(Ordering::Relaxed);
    let end = Deadline::after_ms(milliseconds as u64);
    while !end.expired() {
        if percpu::running_count() == 1 {
            task::sleep_ms(10);
            continue;
        }
        {
            // This one gets none, so it must stay the one it is until all are sent.
            let _irq = IrqGuard::new();
            let own = percpu::index();
            for (number, cpu) in percpu::running().filter(|&(number, _)| number != own && is_there(number)) {
                SENT[number].fetch_add(1, Ordering::Relaxed);
                apic::send_nmi(cpu.apic_id.load(Ordering::Relaxed));
            }
        }
        for _ in 0..cpu::rdtsc() % MOST_TURNS {
            cpu::pause();
        }
    }
    let patience = Deadline::after_ms(PATIENCE_MS);
    while !(0..MAX_CPUS).all(is_there) {
        assert!(!patience.expired(), "a processor does not get its NMI");
        task::sleep_ms(1);
    }
    EXPECTED.store(false, Ordering::Release);

    let [programs, kernel, way] = [&IN_PROGRAMS, &IN_KERNEL, &ON_THE_WAY].map(|counter| counter.load(Ordering::Relaxed));
    let places = || {
        let is_set = |byte: &usize| AT[byte / 64].load(Ordering::Relaxed) & 1 << (byte % 64) != 0;
        (0..gate::CODE_BYTES).filter(is_set)
    };
    log_info!(
        "NMIs that came back: {programs} in programs, {kernel} in the kernel, {way} on the way in or out, at {} different instructions",
        places().count()
    );
    let mut line = FixedString::<160>::new();
    for (index, place) in places().enumerate() {
        let _ = write!(line, " {place:x}");
        if index % 24 == 23 {
            log_info!("They came at{}", line.as_str());
            line = FixedString::new();
        }
    }
    if !line.as_str().is_empty() {
        log_info!("They came at{}", line.as_str());
    }
    Ok(programs + kernel + way)
}

/// Takes the careful way out, to a segment for code that there is not. The processor refuses it on
/// the last instruction, with everything as a program needs it.
fn leave_for_nowhere() -> Result<u64, Error> {
    if !gate::is_used() {
        return Err(Error::NotOffered);
    }
    let frame = InterruptFrame { rip: USER_END, cs: 3, rflags: 0x202, rsp: USER_END, ss: 3, ..InterruptFrame::default() };
    cpu::disable_interrupts();
    // SAFETY: not safe at all, on purpose: there is no program that the frame belongs to, and the
    // kernel is to stop with a panic.
    unsafe { gate::leave(&frame) }
}
