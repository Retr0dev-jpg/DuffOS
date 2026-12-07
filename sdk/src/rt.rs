//! What runs around the program's own code: the entry point the kernel
//! jumps to, the allocator behind `Box`, `Vec` and `String`, and what
//! happens when the program panics.

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_abi::{EXIT_PANIC, StartInfo};
use duffos_kcore::heap::FreeList;

use crate::{env, io, mem, process};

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
struct Heap {
    /// A program has one thread, so nothing ever waits here. The flag
    /// makes a request that arrives while another is being served fail
    /// instead of breaking the list.
    busy: AtomicBool,
    list: UnsafeCell<FreeList>,
}

// SAFETY: the list is only touched while `busy` is held.
unsafe impl Sync for Heap {}

impl Heap {
    fn with<T>(&self, work: impl FnOnce(&mut FreeList) -> T) -> Option<T> {
        if self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        // SAFETY: `busy` was free and is now held, so this is the only
        // reference to the list.
        let result = work(unsafe { &mut *self.list.get() });
        self.busy.store(false, Ordering::Release);
        Some(result)
    }
}

/// Whether a request gets pages of its own.
fn is_large(layout: Layout) -> bool {
    layout.size() >= LARGE_BYTES && layout.align() <= mem::PAGE_BYTES
}

// SAFETY: memory comes from the system or from the list, which hands out
// every piece once; `dealloc` gives it back to where it came from, which
// the size of the request decides in both directions.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_large(layout) {
            return mem::map(layout.size()).map_or(core::ptr::null_mut(), NonNull::as_ptr);
        }
        self.with(|list| {
            if let Some(found) = list.alloc(layout.size(), layout.align()) {
                return found.as_ptr();
            }
            // Enough for the request wherever it has to begin to be aligned.
            let wanted = layout.size().saturating_add(layout.align()).max(GROW_BYTES);
            let Some(bytes) = mem::whole_pages(wanted) else {
                return core::ptr::null_mut();
            };
            let Ok(region) = mem::map(bytes) else {
                return core::ptr::null_mut();
            };
            // SAFETY: the system handed these pages to this program just
            // now; nothing else uses them, and they stay for as long as it
            // runs.
            unsafe { list.add_region(region.as_ptr() as usize, bytes) };
            list.alloc(layout.size(), layout.align()).map_or(core::ptr::null_mut(), NonNull::as_ptr)
        })
        .unwrap_or(core::ptr::null_mut())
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
        self.with(|list| unsafe { list.dealloc(pointer, layout.size(), layout.align()) });
    }
}

#[global_allocator]
static HEAP: Heap = Heap {
    busy: AtomicBool::new(false),
    list: UnsafeCell::new(FreeList::new()),
};

/// A program that panics says where and why, and ends with the code
/// [`EXIT_PANIC`]. Nothing here asks for memory: the panic may be about
/// memory.
#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    static PANICKING: AtomicBool = AtomicBool::new(false);
    // A panic while the first one is being told ends the program at once.
    if !PANICKING.swap(true, Ordering::AcqRel) {
        let mut output = io::Output::new();
        let _ = match info.location() {
            Some(place) => writeln!(output, "The program panicked at {}:{}: {}", place.file(), place.line(), info.message()),
            None => writeln!(output, "The program panicked: {}", info.message()),
        };
        output.flush();
    }
    process::exit(EXIT_PANIC)
}
