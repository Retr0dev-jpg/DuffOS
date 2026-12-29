//! x86_64 architecture support.
//!
//! This is the only place (together with the device drivers) where the kernel
//! talks to the CPU directly. Each submodule keeps its `unsafe` code local and
//! exposes safe functions to the rest of the kernel.

pub mod apic;
pub mod cpu;
pub mod cpuinfo;
pub mod fpu;
pub mod gate;
pub mod gdt;
pub mod idle;
pub mod interrupts;
pub mod ioapic;
pub mod percpu;
pub mod pic;
pub mod pit;
pub mod port;
pub mod random;
pub mod smp;
pub mod speculation;
pub mod speed;
pub mod trampoline;
