//! An allocator that refuses, for the tests of what a driver does where there is no
//! memory. A test program that takes this in has it as its own.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// What is smaller than this is always granted. In the system there is something put
/// aside for that.
const LARGE: usize = 4096;

thread_local! {
    /// How many more large requests of this thread are granted. `None` if all are.
    static GRANTED: Cell<Option<usize>> = const { Cell::new(None) };
    /// How many are refused after those, and how many were.
    static TO_REFUSE: Cell<usize> = const { Cell::new(0) };
    static REFUSED: Cell<usize> = const { Cell::new(0) };
}

/// The allocator of the system, which does not always answer.
struct Refusing;

/// Whether there is no memory for this one.
fn is_refused(bytes: usize, least: usize) -> bool {
    let Some(granted) = GRANTED.get().filter(|_| bytes >= least) else { return false };
    if granted > 0 {
        GRANTED.set(Some(granted - 1));
        return false;
    }
    let refuses = TO_REFUSE.get() > 0;
    TO_REFUSE.set(TO_REFUSE.get().saturating_sub(1));
    REFUSED.set(REFUSED.get() + usize::from(refuses));
    refuses
}

// SAFETY: What is not refused is passed on to the allocator of the system as it came, and
// a null pointer is what says that there is no memory. Counting does not allocate: the
// cells are constants that need no destructor.
unsafe impl GlobalAlloc for Refusing {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_refused(layout.size(), LARGE) {
            return std::ptr::null_mut();
        }
        // SAFETY: The caller keeps the rules of `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }

    /// This is what `vec![0; bytes]` comes down to, which nobody can refuse without
    /// ending the program. So a single page is granted to it.
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if is_refused(layout.size(), LARGE + 1) {
            return std::ptr::null_mut();
        }
        // SAFETY: The caller keeps the rules of `GlobalAlloc::alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: The caller keeps the rules of `GlobalAlloc::dealloc`, and
        // the pointer came from the allocator of the system.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        // Making something smaller always succeeds, in the system too.
        if bytes > layout.size() && is_refused(bytes, LARGE) {
            return std::ptr::null_mut();
        }
        // SAFETY: The caller keeps the rules of `GlobalAlloc::realloc`, and
        // the pointer came from the allocator of the system.
        unsafe { System.realloc(pointer, layout, bytes) }
    }
}

#[global_allocator]
static ALLOCATOR: Refusing = Refusing;

/// Does something with so many large requests granted and `refused` refused after them.
/// Returns with it how many were refused.
pub fn with_refusals<T>(granted: usize, refused: usize, action: impl FnOnce() -> T) -> (T, usize) {
    TO_REFUSE.set(refused);
    REFUSED.set(0);
    GRANTED.set(Some(granted));
    let result = action();
    GRANTED.set(None);
    (result, REFUSED.get())
}
