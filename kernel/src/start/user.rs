//! The start of user space, where the programs run.

use crate::arch::{gate, interrupts};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::keeper;
use crate::mm::memmap::PAGE_SIZE;
use crate::task;
use crate::user;
use crate::util::Mib;

/// Prepares the system for programs that are not part of the kernel, and
/// proves with a test program that they run and can be contained.
pub fn start_user_space() {
    let space = match user::init() {
        Ok(space) => space,
        Err(error) => {
            log_fail!("User space — {error}; programs cannot be started");
            return;
        }
    };
    log_ok!(
        "Made the segments of the programs usable (ring 3 code and data in the GDT; the TSS names the kernel stack of the running task)"
    );
    log_ok!(
        "Opened the system call gate (interrupt {:#x}, the only one a program may raise; contract version {})",
        interrupts::SYSCALL_VECTOR,
        duffos_abi::ABI_VERSION
    );
    let support = |on: bool| if on { "on" } else { "not supported by this CPU" };
    log_ok!(
        "Shielded the kernel from programs (execution prevention {}, access prevention {}, hiding of its tables {})",
        support(space.protection.smep),
        support(space.protection.smap),
        support(space.protection.umip)
    );
    log_ok!("Guarded against speculation ({})", space.measures);
    if gate::splits_tables() {
        log_info!(
            "Programs run without the kernel in their page tables, but for {} pages that lead into it (and one for each further processor)",
            gate::parts().map(|(_, pages, _)| pages).sum::<usize>()
        );
    }
    for hole in space.measures.open() {
        log_info!("Left open to speculation: {hole}");
    }
    log_ok!(
        "Enabled the floating-point and vector registers for programs ({}; {} bytes for each thread, saved with {})",
        space.registers,
        space.registers.bytes,
        space.registers.instruction()
    );
    log_ok!(
        "Started user space (an address space for each program, {}-level tables; up to {} programs, {} each at most, {} kept back for the kernel)",
        space.levels,
        user::MAX_PROGRAMS,
        Mib(space.program_limit),
        Mib(space.reserved)
    );
    match keeper::start() {
        Ok(least) => {
            log_ok!("Started memory keeper (if less than {} are left, it ends a program)", Mib(least));
        }
        Err(error) => log_warn!("Memory keeper — {error}; if memory runs out, no program is ended"),
    }
    log_ok!(
        "Started threads of programs (up to {} in each, {} in all; {} KiB of stack in the kernel for each)",
        duffos_abi::thread::MAX_THREADS,
        task::MAX_PROGRAM_TASKS,
        task::STACK_PAGES as u64 * PAGE_SIZE / 1024
    );
    log_ok!(
        "Started program loader (ELF64 for x86_64 with a DuffOS note, at a {} address)",
        if cfg!(feature = "fixed-places") { "fixed" } else { "random" }
    );
    match user::carried_copy_bytes() {
        0 => log_warn!(
            "This kernel carries no copy of the Command Prompt: if the volume cannot be read, no program can be started"
        ),
        bytes => log_info!(
            "The kernel carries a copy of the Command Prompt ({} KiB), for when its file on the volume cannot be read",
            bytes.div_ceil(1024)
        ),
    }
    match user::self_test() {
        Ok(test) => {
            log_ok!(
                "Verified user space ({} test programs in {} ms: system calls from ring 3, bad pointers and unknown calls refused, two copies with memory and threads of their own, a write to kernel memory contained, an endless loop ended from outside)",
                test.programs,
                test.elapsed_ms
            );
            log_info!(
                "A system call takes about {} ns ({} clock cycles, the average of {} calls)",
                test.nanoseconds_per_call,
                test.cycles_per_call,
                test.timed_calls
            );
            if test.frames_lost == 0 {
                log_info!("The test programs gave back every frame they had");
            } else {
                log_warn!(
                    "User space — {} frames did not come back after the test programs had ended",
                    test.frames_lost
                );
            }
        }
        Err(error) => {
            user::close();
            log_fail!("User space self-test — {error}; programs cannot be started");
        }
    }
}
