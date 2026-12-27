//! Memory management.
//!
//! * [`memmap`]: the firmware's physical memory map,
//! * [`phys`]: the physical frame allocator,
//! * [`paging`]: the kernel page tables,
//! * [`tlb`]: making the processors forget pages that were taken away,
//! * [`user`]: the address space of a program,
//! * [`aside`]: what is set aside while somebody takes it,
//! * [`shared`]: pages that several programs have and none can change,
//! * [`split`]: the table that a program runs with where it must not have the kernel's
//!   pages in it,
//! * [`firmware`]: the address space of the firmware,
//! * [`heap`]: the kernel heap behind `alloc`,
//! * [`large`]: large pieces of the kernel's memory, with pages of their own,
//! * [`cushion`]: a little that is kept for small requests when there is no more,
//! * [`keeper`]: the task that makes room when memory runs out,
//! * [`stacks`]: guarded kernel stacks for tasks,
//! * [`image`]: the layout of the kernel's own executable image,
//! * [`workspace`]: memory in one piece that goes back soon,
//! * [`mmio`]: access to memory-mapped device registers,
//! * [`dma`]: memory that devices read and write by themselves.

mod aside;
pub mod cushion;
pub mod dma;
pub mod firmware;
pub mod heap;
pub mod image;
pub mod keeper;
pub mod large;
pub mod memmap;
pub mod mmio;
pub mod paging;
pub mod phys;
#[cfg(feature = "crash-test")]
pub mod refusals;
#[cfg(feature = "crash-test")]
pub mod scarce;
pub mod shared;
pub mod split;
pub mod stacks;
pub mod swap;
pub mod tlb;
pub mod user;
pub mod workspace;

pub use aside::SetAside;
pub use memmap::low_page;
