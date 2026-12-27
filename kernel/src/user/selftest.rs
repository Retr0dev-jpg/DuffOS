//! The self-test of user space, run once at boot.
//!
//! The kernel carries a program of a few dozen instructions inside itself,
//! written in assembly because nothing else is there yet to build programs
//! with at this point of the boot. It is wrapped as an executable file in
//! memory and started through the same loader as every program from the
//! volume, so that the whole way is proven before anything depends on it:
//! reading the file format, building an address space, leaving for ring 3,
//! system calls, faults, ending from outside, and giving everything back.
//!
//! The first argument tells the program what to do:
//!
//! * `c`: a round of checks. It writes a line, passes a pointer into the
//!   kernel and a number that names no call (both must be refused, not
//!   fatal), looks whether a call leaves its registers alone and whether the
//!   ones for vectors are clean, keeps its own number at a fixed address and in
//!   two of those registers across three sleeps, asks for memory and gives
//!   it back, and starts another thread, which it waits for in both ways there are.
//!   Two copies run at once: each must find its own number. It ends
//!   with code 0, or with the number of the check that failed.
//! * `k`: writes into the kernel's memory. The CPU refuses, and the kernel
//!   ends the program.
//! * `l`: never ends, unless the number changes that it has in one of the
//!   registers for vectors. The kernel uses them itself in between, and ends the
//!   program from outside.
//! * `t`: makes [`TIMED_CALLS`] of the cheapest call and ends with the
//!   number of clock cycles one took.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::arch::global_asm;
use core::fmt;

use duffos_abi::layout::STACK_TOP;
use duffos_abi::{ABI_VERSION, Error, ThreadSpec, call};

use super::start::{Options, start_image};
use super::{Child, Ended, StartError};
use crate::arch::fpu;
use crate::mm::{paging, phys};
use crate::{task, time};

/// System calls the timing run makes.
const TIMED_CALLS: u32 = 20_000;
/// An address in the kernel's half of the address space: its heap.
const KERNEL_ADDRESS: u64 = crate::mm::paging::HEAP_BASE;
/// An address inside the stack of every program, far below what the test
/// program uses of it.
const OWN_SLOT: u64 = STACK_TOP - 0x8000;
/// What the path of the test program says in place of a file.
const PATH: &str = "/(the kernel's own test program)";
/// How long each program of the test may take.
const TIMEOUT_MS: u64 = 5_000;
/// How long the program that never ends is left to run, before and after the
/// kernel uses the registers it has its number in.
const LOOP_MS: u64 = 10;

// The test program. It must not depend on where it is loaded: it is copied
// out of the kernel's image. The local labels start at 2, because the
// assembler would read `0b` and `1b` as binary numbers.
global_asm!(
    r#"
    .section .rdata,"dr"
    .global duffos_user_selftest
    .global duffos_user_selftest_end
    duffos_user_selftest:
        mov r15, rdi                      // the StartInfo
        mov rbx, [r15 + 16]               // its arguments
        movzx ebx, byte ptr [rbx]         // first letter of the first one
        cmp bl, 0x6B                      // k
        je 3f
        cmp bl, 0x6C                      // l
        je 4f
        cmp bl, 0x74                      // t
        je 5f

        // Check 1: writing three bytes.
        mov r14d, 1
        lea rdi, [rip + 9f]
        mov esi, 3
        mov eax, {write}
        int 0x80
        cmp rax, 3
        jne 8f

        // Check 2: a pointer into the kernel is refused.
        mov r14d, 2
        mov rdi, {kernel}
        mov esi, 8
        mov eax, {write}
        int 0x80
        cmp rax, {bad_address}
        jne 8f

        // Check 3: a number that names no call is refused, and so is one that
        // does if there is something in the upper half of the register.
        mov r14d, 3
        mov eax, 4095
        int 0x80
        cmp rax, {bad_call}
        jne 8f
        mov rax, {yield_now} + (1 << 32)
        int 0x80
        cmp rax, {bad_call}
        jne 8f

        // Check 4: a call changes no register but the one with the answer.
        mov r14d, 4
        mov r12, 0x1212121212121212
        mov rcx, 0x2323232323232323
        mov r11, 0x3434343434343434
        mov rbp, 0x4545454545454545
        mov rsi, 0x5656565656565656
        mov rdx, r12
        mov eax, {yield_now}
        int 0x80
        test rax, rax
        jnz 8f
        cmp rdx, r12
        jne 8f
        mov rax, 0x2323232323232323
        cmp rcx, rax
        jne 8f
        mov rax, 0x3434343434343434
        cmp r11, rax
        jne 8f
        mov rax, 0x4545454545454545
        cmp rbp, rax
        jne 8f
        mov rax, 0x5656565656565656
        cmp rsi, rax
        jne 8f

        // Check 5: nobody has left anything in the registers for vectors,
        // and SSE calculates as it usually does.
        mov r14d, 5
        movq rax, xmm6
        test rax, rax
        jnz 8f
        stmxcsr [rsp - 8]
        cmp dword ptr [rsp - 8], 0x1F80
        jne 8f

        // Check 6: the number of this program stays where it was put,
        // while the other copy puts its own at the same address and in the
        // same registers, one of SSE and one of x87.
        mov r14d, 6
        mov r12d, [r15 + 4]
        mov rbx, {own_slot}
        mov [rbx], r12
        movq xmm6, r12
        fild qword ptr [rbx]
        mov r13d, 3
    6:
        mov edi, 10
        mov eax, {sleep}
        int 0x80
        cmp [rbx], r12
        jne 8f
        movq rax, xmm6
        cmp rax, r12
        jne 8f
        dec r13d
        jnz 6b
        fistp qword ptr [rsp - 8]
        cmp [rsp - 8], r12
        jne 8f

        // Check 7: two pages on request; the last byte can be written.
        mov r14d, 7
        mov edi, 8192
        mov eax, {memory_map}
        int 0x80
        test rax, rax
        js 8f
        mov r12, rax
        mov byte ptr [r12 + 8191], 1

        // Check 8: and they can be given back.
        mov r14d, 8
        mov rdi, r12
        mov esi, 8192
        mov eax, {memory_unmap}
        int 0x80
        test rax, rax
        jnz 8f

        // Check 9: another thread runs in the same memory, with a stack of its own. FS
        // points for it, and for it alone, to a number that it changes, while this one
        // waits for that. What these calls do not look at has to be zero.
        mov r14d, 9
        sub rsp, 96
        mov rbx, rsp
        mov dword ptr [rbx + 64], 0       // the number, behind the record
        lea rax, [rip + 13f]
        mov [rbx], rax                    // where it begins
        mov [rbx + 8], rbx                // what it is given
        mov qword ptr [rbx + 16], 0       // the usual stack
        lea rax, [rbx + 64]
        mov [rbx + 24], rax               // where FS points
        mov qword ptr [rbx + 32], 0       // no name, no level, no flags
        mov qword ptr [rbx + 40], 0
        mov qword ptr [rbx + 48], 0
        mov rdi, rbx
        mov esi, {thread_spec}
        xor edx, edx
        mov eax, {thread_start}
        int 0x80
        test rax, rax
        js 8f
        mov r12, rax
    14:
        lea rdi, [rbx + 64]
        xor esi, esi
        mov edx, {patience}
        mov eax, {futex_wait}
        int 0x80
        cmp rax, 1                        // woken, or it was changed before
        ja 8f
        cmp dword ptr [rbx + 64], 0
        je 14b
        mov rdi, r12
        mov esi, {patience}
        xor edx, edx
        mov eax, {thread_join}
        int 0x80
        cmp rax, 33
        jne 8f
        add rsp, 96

        xor r14d, r14d
    8:
        mov edi, r14d
        mov eax, {exit}
        int 0x80
        ud2

    13:
        mov dword ptr fs:[0], 1
        lea rdi, [rdi + 64]
        mov esi, 1
        mov eax, {futex_wake}
        int 0x80
        mov edi, 33
        xor esi, esi
        mov eax, {thread_exit}
        int 0x80
        ud2

    3:
        mov rax, {kernel}
        mov qword ptr [rax], 1
        mov r14d, 77
        jmp 8b

    4:
        mov r12d, [r15 + 4]
        movq xmm6, r12
        mov r14d, 9
    12:
        movq rax, xmm6
        cmp rax, r12
        je 12b
        jmp 8b

    5:
        rdtsc
        shl rdx, 32
        or rax, rdx
        mov r12, rax
        mov r13d, {timed_calls}
    7:
        mov eax, {uptime}
        int 0x80
        dec r13d
        jnz 7b
        rdtsc
        shl rdx, 32
        or rax, rdx
        sub rax, r12
        xor edx, edx
        mov ecx, {timed_calls}
        div rcx
        mov r14d, eax
        jmp 8b

    9:
        .ascii "ok\n"
    duffos_user_selftest_end:
    .text
    "#,
    write = const call::WRITE,
    yield_now = const call::YIELD,
    sleep = const call::SLEEP,
    memory_map = const call::MEMORY_MAP,
    memory_unmap = const call::MEMORY_UNMAP,
    uptime = const call::UPTIME,
    exit = const call::EXIT,
    thread_start = const call::THREAD_START,
    thread_join = const call::THREAD_JOIN,
    thread_exit = const call::THREAD_EXIT,
    futex_wait = const call::FUTEX_WAIT,
    futex_wake = const call::FUTEX_WAKE,
    thread_spec = const size_of::<ThreadSpec>(),
    patience = const TIMEOUT_MS,
    kernel = const KERNEL_ADDRESS,
    own_slot = const OWN_SLOT,
    bad_address = const -(Error::BadAddress as i64),
    bad_call = const -(Error::BadCall as i64),
    timed_calls = const TIMED_CALLS,
);

unsafe extern "C" {
    /// First byte of the test program; see the assembly above.
    static duffos_user_selftest: u8;
    /// The byte after its last one.
    static duffos_user_selftest_end: u8;
}

/// Result of [`self_test`].
pub struct SelfTest {
    /// Programs that were started and ended.
    pub programs: usize,
    /// What a system call costs: clock cycles and nanoseconds, the average
    /// of [`Self::timed_calls`] calls.
    pub cycles_per_call: u64,
    pub nanoseconds_per_call: u64,
    pub timed_calls: u32,
    /// Frames that were free before the test and are not free after it.
    pub frames_lost: usize,
    /// Milliseconds the test took.
    pub elapsed_ms: u64,
}

/// Why [`self_test`] failed.
pub enum SelfTestError {
    /// The test program could not be wrapped as an executable.
    Build,
    /// It could not be started.
    Start(StartError),
    /// A step did not go as it must.
    Step {
        step: &'static str,
        found: String,
    },
}

impl fmt::Display for SelfTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelfTestError::Build => f.write_str("the test program does not fit its file"),
            SelfTestError::Start(error) => write!(f, "the test program cannot be started: {error}"),
            SelfTestError::Step { step, found } => write!(f, "{step}: {found}"),
        }
    }
}

/// How one program of the test went.
fn outcome(result: Result<Ended, Error>) -> String {
    match result {
        Ok(Ended::Exited(code)) => format!("it ended with code {code}"),
        Ok(Ended::Faulted(reason)) => format!("the system ended it, because {reason}"),
        Ok(Ended::Killed) => String::from("it was ended from outside"),
        Err(Error::TimedOut) => format!("it was still running after {} seconds", TIMEOUT_MS / 1000),
        Err(error) => format!("waiting for it failed ({})", error.message()),
    }
}

fn step_failed(step: &'static str, result: Result<Ended, Error>) -> SelfTestError {
    SelfTestError::Step {
        step,
        found: outcome(result),
    }
}

/// The test program as an executable file.
fn executable() -> Result<Vec<u8>, SelfTestError> {
    let start = &raw const duffos_user_selftest;
    let end = &raw const duffos_user_selftest_end;
    // SAFETY: the two symbols mark the start and the end of the code in the
    // assembly above, which lies in the read-only data of the kernel.
    let code = unsafe { core::slice::from_raw_parts(start, end as usize - start as usize) };
    let manifest = format!("abi = {ABI_VERSION}\nid = self-test\nname = self-test\n");
    let mut file = vec![0u8; duffos_exe::BUILT_HEADER_BYTES + code.len()];
    let length = duffos_exe::build(code, &manifest, &mut file).ok_or(SelfTestError::Build)?;
    file.truncate(length);
    Ok(file)
}

/// Test builds only: the test program as the bytes of an executable file,
/// to be put on the volume and started like any other program.
#[cfg(feature = "crash-test")]
pub fn test_program() -> Option<Vec<u8>> {
    executable().ok()
}

/// Proves that programs can be run and contained before the system relies
/// on it.
pub fn self_test() -> Result<SelfTest, SelfTestError> {
    let started = time::ticks();
    // It is linked to its address, so nothing in the file changes and one is good for all starts.
    let mut file = executable()?;
    let mut run = |mode: &[u8], capture: bool| -> Result<Child, SelfTestError> {
        let options = Options {
            capture,
            quiet: true,
            place: crate::apps::Place::default(),
            sitting: crate::users::Sitting::now(),
            picks_for: None,
            given: None,
        };
        start_image(&mut file, PATH, mode, duffos_fs::path::ROOT, options).map_err(SelfTestError::Start)
    };
    let never = || false;
    let wait = |child: &Child| child.wait_freed(TIMEOUT_MS, &never);

    // Once through before frames are counted, so that everything the kernel
    // itself keeps for good (page tables for its stacks, a larger heap) is
    // there already.
    let warm_up = run(b"t\0", false)?;
    match wait(&warm_up) {
        Ok(Ended::Exited(_)) => {}
        other => return Err(step_failed("a program that only makes system calls", other)),
    }
    drop(warm_up);
    let (free_before, _) = phys::frame_counts();

    // Two copies at once, each with its own memory at the same addresses.
    let first = run(b"c\0", true)?;
    let second = run(b"c\0", true)?;
    for copy in [&first, &second] {
        match wait(copy) {
            Ok(Ended::Exited(0)) => {}
            other => return Err(step_failed("two copies of a program that checks its system calls", other)),
        }
    }
    let mut written = [0u8; 8];
    match first.read_output(&mut written, 0, &never) {
        Ok(3) if &written[..3] == b"ok\n" => {}
        _ => {
            return Err(SelfTestError::Step {
                step: "what a program writes",
                found: String::from("it did not arrive as written"),
            });
        }
    }
    drop((first, second));

    // What a program does wrong ends the program.
    let writer = run(b"k\0", false)?;
    match wait(&writer) {
        Ok(Ended::Faulted(_)) => {}
        other => return Err(step_failed("a program that writes to the kernel's memory", other)),
    }
    drop(writer);

    // A program that never ends is ended from outside. No other program runs
    // meanwhile, so its numbers are still in the vector registers each time it
    // goes on, and are loaded again only if `lend` has taken note that they are
    // not.
    let endless = run(b"l\0", false)?;
    task::sleep_ms(LOOP_MS);
    fpu::lend(fpu::spoil);
    task::sleep_ms(LOOP_MS);
    if let Some(how) = endless.ended() {
        return Err(step_failed("a program that never ends", Ok(how)));
    }
    endless.kill();
    match wait(&endless) {
        Ok(Ended::Killed) => {}
        other => return Err(step_failed("ending a program that never ends", other)),
    }
    drop(endless);

    // What a system call costs.
    let timed = run(b"t\0", false)?;
    let cycles = match wait(&timed) {
        Ok(Ended::Exited(cycles)) if cycles > 0 => cycles as u64,
        other => return Err(step_failed("timing system calls", other)),
    };
    drop(timed);

    // The kernel's tasks run in the address space they find, which was that
    // of a test program all this time. The last one has gone, and the CPU
    // must not go on with page tables that are free memory now.
    if !paging::kernel_tables_loaded() {
        return Err(SelfTestError::Step {
            step: "leaving the address space of a program that has ended",
            found: String::from("the CPU still uses its page tables"),
        });
    }

    let (free_after, _) = phys::frame_counts();
    Ok(SelfTest {
        programs: 6,
        cycles_per_call: cycles,
        nanoseconds_per_call: (cycles as u128 * 1_000_000_000 / time::tsc_hz().max(1) as u128) as u64,
        timed_calls: TIMED_CALLS,
        frames_lost: free_before.saturating_sub(free_after),
        elapsed_ms: (time::ticks() - started) * time::MS_PER_TICK,
    })
}
