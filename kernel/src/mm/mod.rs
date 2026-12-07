//! Memory management.
//!
//! * [`memmap`]: the firmware's physical memory map,
//! * [`phys`]: the physical frame allocator,
//! * [`paging`]: the kernel page tables,
//! * [`user`]: the address space of a program,
//! * [`heap`]: the kernel heap behind `alloc`,
//! * [`stacks`]: guarded kernel stacks for tasks,
//! * [`image`]: the layout of the kernel's own executable image,
//! * [`mmio`]: access to memory-mapped device registers,
//! * [`dma`]: memory that devices read and write by themselves.

pub mod dma;
pub mod heap;
pub mod image;
pub mod memmap;
pub mod mmio;
pub mod paging;
pub mod phys;
pub mod stacks;
pub mod user;
