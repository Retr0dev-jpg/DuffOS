//! What a program did that the processor stopped it for, and how that is said:
//! in the log, in a notice, and to the program that waits for it.

use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, say, t};

use super::library::LibraryName;
use super::thread::FIRST;
use crate::arch::interrupts::{self, InterruptFrame, vector};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::paging::{USER_BASE, USER_END};

/// Why the system has ended a program.
#[derive(Clone, Copy, Debug)]
pub enum Fault {
    /// Because of what it did.
    Exception(Exception),
    /// It has done nothing wrong, but cannot go on: the disk does not give back what was moved there.
    LostMemory,
}

impl Say for Fault {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Fault::Exception(exception) => exception.say(to),
            Fault::LostMemory => say!(to, "a part of its memory was moved to the disk and cannot be read back"),
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A CPU exception that a program raised.
#[derive(Clone, Copy, Debug)]
pub struct Exception {
    vector: u64,
    error_code: u64,
    /// Where the instruction is that raised it.
    instruction: u64,
    /// What the instruction wanted, if the fault is about memory.
    address: u64,
    /// The thread whose stack is full, if that is what the address says.
    full: Option<u32>,
    /// Which address the instruction has in the file of the program, if it is another one there.
    in_the_file: Option<InFile>,
}

/// An address in a file that was loaded somewhere else than the file says.
#[derive(Clone, Copy, Debug)]
pub struct InFile {
    pub address: u64,
    /// The library that it is the file of, if it is not the one of the program.
    pub library: Option<LibraryName>,
}

/// Where the instruction is, for whoever looks for it: in memory, and behind that in the file. The
/// first is another one each time the program is started.
struct At {
    instruction: u64,
    in_the_file: Option<InFile>,
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.instruction)?;
        match self.in_the_file {
            Some(InFile { address, library: None }) => write!(f, " (+{address:#x})"),
            Some(InFile { address, library: Some(library) }) => write!(f, " (+{address:#x} in the library {library})"),
            None => Ok(()),
        }
    }
}

/// Whether a frame that came from a program says that it wanted something of a page that is not there. That page
/// may be on the disk.
pub fn is_missing_page(frame: &InterruptFrame) -> bool {
    // Bit 0 of the error code: the page is there, and the program may not do that with it.
    frame.vector == vector::PAGE_FAULT && frame.error_code & 1 == 0
}

impl Exception {
    /// What a frame says that came from a program. `address` is what the
    /// processor names for a page fault, and `full` the thread below whose stack it lies.
    /// `in_the_file` is the address of the instruction in the file, if that is another one.
    pub fn new(frame: &InterruptFrame, address: u64, full: Option<u32>, in_the_file: Option<InFile>) -> Self {
        Self {
            vector: frame.vector,
            error_code: frame.error_code,
            instruction: frame.rip,
            address,
            full,
            in_the_file,
        }
    }

    /// What a page fault was about, in two parts: what the program tried to do
    /// at the address, and what there is.
    fn page_fault(&self) -> (&'static str, &'static str) {
        // Bit 0: the page was there. Bit 1: a write. Bit 4: the fetch of an
        // instruction.
        let is = |bit: u64| self.error_code & 1 << bit != 0;
        let tried = if is(4) {
            t!("run code at")
        } else if is(1) {
            t!("write to")
        } else {
            t!("read from")
        };
        let place = if self.address < PAGE_SIZE {
            t!("which is a null pointer")
        } else if !(USER_BASE..USER_END).contains(&self.address) {
            t!("which is memory of the kernel")
        } else if self.full == Some(FIRST) {
            t!("which lies below its stack: the stack is full")
        } else if !is(0) {
            t!("which is memory it does not have")
        } else if is(4) {
            t!("which holds no code")
        } else {
            t!("which it may only read")
        };
        (tried, place)
    }
}

impl Say for Exception {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let at = At {
            instruction: self.instruction,
            in_the_file: self.in_the_file,
        };
        let at = Plain(&at);
        match self.vector {
            vector::PAGE_FAULT => {
                let (tried, place) = self.page_fault();
                if let Some(thread) = self.full.filter(|&thread| thread != FIRST) {
                    return say!(
                        to,
                        "it tried to {act} {address}, which lies below the stack of its thread {thread}: the stack is full (page fault at instruction {at})",
                        act = Word(tried),
                        address = Plain(format_args!("{:#x}", self.address)),
                        thread = Plain(thread),
                        at = at
                    );
                }
                say!(
                    to,
                    "it tried to {act} {address}, {place} (page fault at instruction {at})",
                    act = Word(tried),
                    address = Plain(format_args!("{:#x}", self.address)),
                    place = Word(place),
                    at = at
                )
            }
            0 => say!(
                to,
                "it divided by zero, or the result of a division did not fit (instruction at {at})",
                at = at
            ),
            // The seventh, which reports a vector instruction that is not
            // allowed, is switched off; if it came, it would mean the same.
            6 | 7 => say!(
                to,
                "it ran an instruction that does not exist or that programs may not use (invalid opcode at {at})",
                at = at
            ),
            // From the x87 unit and from SSE and AVX. Both only come if a
            // program has changed what a new one finds in the control registers.
            16 | 19 => say!(
                to,
                "it did a floating-point calculation that it had asked to be stopped for (instruction at {at})",
                at = at
            ),
            13 => say!(
                to,
                "it used an instruction or a part of the machine that is the kernel's alone (general protection fault at instruction {at})",
                at = at
            ),
            other => say!(
                to,
                "{exception} at instruction {at}",
                exception = Plain(interrupts::exception_name(other)),
                at = at
            ),
        }
    }
}
