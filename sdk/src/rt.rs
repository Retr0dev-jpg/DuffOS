//! What runs around the program's own code: the entry point the kernel
//! jumps to, the allocator behind `Box`, `Vec` and `String`, and what
//! happens when the program panics.

use core::alloc::{GlobalAlloc, Layout};
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_abi::{EXIT_PANIC, StartInfo};
use duffos_kcore::heap::FreeList;

use crate::sync::Mutex;
use crate::{env, io, mem, process, thread, time};

/// Where the kernel starts the program. It leaves the address of the start
/// information in `rdi` and a stack pointer the calling convention can
/// use; a frame pointer of zero ends every walk up the stack here.
///
/// # Safety
///
/// Only the kernel comes here, once, with a fresh stack.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _start() -> ! {
    core::arch::naked_asm!(
        "xor ebp, ebp",
        "and rsp, -16",
        "call {start}",
        "ud2",
        start = sym start,
    )
}

unsafe extern "Rust" {
    /// The program's own beginning, which [`crate::program`] defines.
    safe fn duffos_main() -> i32;
}

extern "sysv64" fn start(info: *const StartInfo) -> ! {
    // SAFETY: this is the value the kernel left in `rdi`.
    unsafe { env::set(info) };
    process::exit(duffos_main())
}

/// The allocator asks the system for at least this much at a time.
const GROW_BYTES: usize = 256 * 1024;
/// From this size on a request gets pages of its own, which go back to the
/// system the moment they are freed.
const LARGE_BYTES: usize = 256 * 1024;

/// The memory of `Box`, `Vec` and `String`: a list of free pieces inside
/// memory the system handed out. What is freed stays with the program,
/// for its next request; only large pieces go back to the system.
///
/// The threads of the program share it, and wait for each other here.
/// Nothing that happens with the lock held asks for memory itself.
struct Heap(Mutex<FreeList>);

/// Whether a request gets pages of its own.
fn is_large(layout: Layout) -> bool {
    layout.size() >= LARGE_BYTES && layout.align() <= mem::PAGE_BYTES
}

/// Takes so many bytes from the system. A thread that ends alone has to leave something to
/// the others.
fn take(bytes: usize) -> Option<NonNull<u8>> {
    /// Two of those look and take one after the other. Both would find room, and take what
    /// is there for one.
    static TAKING: Mutex<()> = Mutex::new(());
    let Some(leaves) = thread::leaves() else { return mem::map(bytes).ok() };
    let _taking = TAKING.lock();
    let info = mem::info();
    if info.used.saturating_add(bytes as u64).saturating_add(leaves) > info.limit {
        return None;
    }
    mem::map(bytes).ok()
}

// SAFETY: memory comes from the system or from the list, which hands out
// every piece once; `dealloc` gives it back to where it came from, which
// the size of the request decides in both directions.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_large(layout) {
            return take(layout.size()).map_or(core::ptr::null_mut(), NonNull::as_ptr);
        }
        let mut list = self.0.lock();
        if let Some(found) = list.alloc(layout.size(), layout.align()) {
            return found.as_ptr();
        }
        // Enough for the request wherever it has to begin to be aligned.
        let wanted = layout.size().saturating_add(layout.align()).max(GROW_BYTES);
        let Some(bytes) = mem::whole_pages(wanted) else {
            return core::ptr::null_mut();
        };
        let Some(region) = take(bytes) else {
            return core::ptr::null_mut();
        };
        // SAFETY: the system handed these pages to this program just now;
        // nothing else uses them, and they stay for as long as it runs.
        unsafe { list.add_region(region.as_ptr() as usize, bytes) };
        list.alloc(layout.size(), layout.align()).map_or(core::ptr::null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        let Some(pointer) = NonNull::new(pointer) else {
            return;
        };
        if is_large(layout) {
            // SAFETY: the piece came from `mem::map` with this size, and
            // its owner is done with it.
            let _ = unsafe { mem::unmap(pointer, layout.size()) };
            return;
        }
        // SAFETY: the piece came from the list with this size and
        // alignment, and its owner is done with it.
        unsafe { self.0.lock().dealloc(pointer, layout.size(), layout.align()) };
    }
}

#[global_allocator]
static HEAP: Heap = Heap(Mutex::new(FreeList::new()));

/// A program that panics says where and why, and ends with the code
/// [`EXIT_PANIC`]. A thread that ends alone says the same, and the program goes on. Nothing
/// here asks for memory: the panic may be about memory.
#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    /// The number of the thread that has panicked. There is no thread 0.
    static PANICKED: AtomicU32 = AtomicU32::new(0);
    let number = thread::number();
    if thread::leaves().is_some() {
        let mut output = io::Output::new();
        let _ = write!(output, "Thread {number} of the program panicked");
        tell(output, info);
        thread::end_alone();
    }
    match PANICKED.compare_exchange(0, number, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {
            let mut output = io::Output::new();
            let _ = output.write_str("The program panicked");
            if number != thread::FIRST {
                let _ = write!(output, " in its thread {number}");
            }
            tell(output, info);
        }
        // A panic while the first one is being told ends the program at once.
        Err(first) if first == number => {}
        // Another thread was quicker. It ends the program when it has said why.
        Err(_) => loop {
            let _ = time::sleep_ms(1000);
        },
    }
    process::exit(EXIT_PANIC)
}

/// Says where and why it panicked, behind who did.
fn tell(mut output: io::Output, info: &PanicInfo<'_>) {
    let _ = match info.location() {
        Some(place) => writeln!(output, " at {}:{}: {}", place.file(), place.line(), info.message()),
        None => writeln!(output, ": {}", info.message()),
    };
    output.flush();
}
