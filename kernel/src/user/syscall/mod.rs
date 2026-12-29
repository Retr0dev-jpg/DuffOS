//! The system calls: what a program can ask the kernel for.
//!
//! A program raises interrupt 0x80 with the number of the call in `rax` and
//! its arguments in `rdi`, `rsi`, `rdx`, `r10`, `r8` and `r9`; the answer
//! comes back in `rax`. The numbers, the structures and the error codes are
//! in the `duffos-abi` crate, which the programs are built from as well.
//!
//! A call runs on the kernel stack of the program's task, with interrupts
//! on, like any other code of the kernel: it can wait, and the timer can
//! give the CPU to another task in the middle of it.
//!
//! Nothing a program passes is trusted. A number that names no call is an
//! error. A pointer is never used as one: the bytes behind it are copied
//! out of or into the program's memory by way of its page tables
//! ([`super::access`]), which fails, without a fault, where the program
//! itself could not read or write. That can happen in the middle of a call as well:
//! another thread of the program may have taken the memory away since the call looked at it.
//! Text is checked to be UTF-8 after it was
//! copied, so the program cannot change it in between.
//!
//! Nor is it enough to check a number: the processor goes on before the answer
//! is there, with the wrong number if it guesses wrong, and leaves traces of what
//! it has read. So between the check of a number that a program has chosen and its
//! first use as a place in memory there is a
//! [`speculation_barrier`](cpu::speculation_barrier). That is so for the number of
//! the call here, for every copy out of and into the memory of a program
//! ([`crate::mm::user`]), for the programs it has started, its threads, its windows and its
//! sockets, for the batteries, for the place in a file (`duffos-fs`), for the parts of an
//! executable (`duffos-exe`), for the texts of a menu (`duffos-gfx`) and for the place of a
//! picture in a window.
//! Whatever is found by comparing names, is only counted, or is the length of a copy
//! that has its own end needs none. A new call that takes a number of something looks
//! at this once more.
//!
//! # Where a call is answered
//!
//! The numbers come in groups of sixteen, and each group has a file here with
//! a function `call`, which looks at the number and at the arguments. A group
//! that is given out in `duffos-abi` and of which nothing is built yet stands
//! in [`dispatch`] with [`not_built`]. Whoever builds the first call of it
//! makes the file, with everything the call does or with one line that leads
//! to where it is done, and changes that one line of [`dispatch`].
//!
//! A call answered in the file of another group would never be reached, and
//! the compiler does not see that. The test of the contract
//! (`crates/abi/tests/frozen.rs`) does: it reads the lines of [`dispatch`] and
//! looks for each call, written as `call::NAME =>`, in the file of its group.

mod basic;
mod desktop;
mod files;
mod firewall;
mod general;
mod handles;
mod network;
mod power;
mod programs;
mod registry;
mod sockets;
mod sound;
mod starting;
mod system;
mod threads;
mod usb;
mod users;
mod volumes;
mod window;

use duffos_abi::contract::LAST_CALL;
use duffos_abi::{Error, call};

pub use files::failed;
pub(super) use files::{date_time, file_error};
pub(super) use programs::{child_of, hold};

use super::ending::{Leaves, finish};
use super::{Ended, Thread, current_thread};
use crate::arch::cpu;
use crate::arch::interrupts::InterruptFrame;

/// What a call comes to.
enum Outcome {
    /// The value for `rax`.
    Answer(u64),
    /// The program has asked to be ended, with this code.
    Exit(i32),
    /// The thread has asked to be ended, with this value.
    Leave(u32),
}

impl From<Result<u64, Error>> for Outcome {
    fn from(result: Result<u64, Error>) -> Self {
        Outcome::Answer(match result {
            Ok(value) => value,
            Err(error) => error.to_answer(),
        })
    }
}

/// Called for interrupt 0x80 from ring 3, with interrupts masked.
pub fn handle(frame: &mut InterruptFrame) {
    let Some(thread) = current_thread() else {
        frame.rax = Error::BadCall.to_answer();
        return;
    };
    // SAFETY: the interrupt came from ring 3, so no lock of the kernel is
    // held, and the CPU has put this code on the kernel stack of the task.
    // An interrupt that arrives now returns to this place.
    unsafe { cpu::enable_interrupts() };
    let outcome = dispatch(&thread, frame);
    // The way back to ring 3 is not to be interrupted half way.
    cpu::disable_interrupts();
    match outcome {
        Outcome::Answer(value) => frame.rax = value,
        Outcome::Exit(code) => finish(thread, Leaves::WithAll(Ended::Exited(code))),
        Outcome::Leave(value) => finish(thread, Leaves::Alone(value)),
    }
    // The border: this is where a program is ended that somebody wants
    // ended. It was woken for it if it waited inside the call.
    if thread.process.is_killed() {
        finish(thread, Leaves::WithAll(Ended::Killed));
    }
}

/// Hands a call to the group its number belongs to. The numbers are given out
/// in `duffos-abi`, for all groups at once.
fn dispatch(thread: &Thread, frame: &InterruptFrame) -> Outcome {
    let process = &thread.process;
    // The number is the lower half of the register. In a call about a window the
    // upper half says which of its windows the program means, by the number of that
    // one; zero is its main window. In any other call nothing but zero is right.
    let (number, window) = (frame.rax & 0xFFFF_FFFF, frame.rax >> 32);
    if number > LAST_CALL || window != 0 && !is_about_a_window(number) {
        return Err(Error::BadCall).into();
    }
    // From here on the number decides which code runs.
    cpu::speculation_barrier();
    let a = [frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9];
    match number >> 4 {
        // 0: the end, the output, the time, memory.
        0 => basic::call(process, number, a),
        // 16: files and folders.
        1 => files::call(process, number, a),
        // 32: programs that a program starts.
        2 => programs::call(process, number, a),
        // 48: the registry.
        3 => registry::call(process, number, a),
        // 64: the window, the clipboard, dragging.
        4 => window::call(process, number, window, a),
        // 80: the system, its log, its tasks, its power.
        5 => system::call(process, number, a),
        // 96: test builds, the state of the network.
        6 => network::call(process, number, a),
        // 112: sockets.
        7 => sockets::call(process, number, a),
        // 128: random numbers, universal time, libraries, more about programs.
        8 => general::call(process, number, a),
        // 144: threads.
        9 => threads::call(thread, number, a),
        // 160: volumes, more about files.
        10 => volumes::call(process, number, a),
        // 176: handles, pipes.
        11 => handles::call(process, number, a),
        // 192: more windows, notifications, the look of things, screens.
        12 => desktop::call(process, number, window, a),
        // 208: disks, starting the system, the variables of the firmware.
        13 => starting::call(process, number, a),
        // 224: users, their rights, the lock of the disk.
        14 => users::call(process, number, a),
        // 240: power, batteries.
        15 => power::call(process, number, a),
        // 256: the network with addresses of both kinds, the firewall.
        16 => firewall::call(process, number, a),
        // 272: sound.
        17 => sound::call(process, number, a),
        // 288: devices on the USB, Bluetooth.
        18 => usb::call(process, number, a),
        _ => Err(Error::BadCall).into(),
    }
}

/// Whether a call is about one window, which its program can name. (The clipboard is
/// everybody's, and what is about all windows of a program or about any window says so
/// in its arguments.)
fn is_about_a_window(number: u64) -> bool {
    matches!(
        number,
        call::WINDOW_INFO..=call::WINDOW_DRAW_PART
            | call::DRAG_BEGIN..=call::DRAG_READ
            | call::WINDOW_CLOSE
            | call::WINDOW_POST
    )
}

/// The answer to a number that is given out and of which nothing is
/// built yet: to the program, there is no such call.
fn not_built() -> Outcome {
    Err(Error::BadCall).into()
}
