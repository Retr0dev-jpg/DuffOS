//! The start of the memory manager, and what the firmware keeps of the memory.

use super::{Handoff, boot_halt};
use crate::drivers::framebuffer;
use crate::firmware;
use crate::gui::console;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::{self, heap, keeper, large, paging, phys};
use crate::util::Mib;

/// Starts the memory manager: frame allocator, page tables and heap, and page tables
/// for the firmware.
pub fn set_up_memory(handoff: &Handoff) {
    let map = handoff.memory_map;
    log_info!(
        "Physical memory: {} in {} regions, highest RAM address {:#x}",
        Mib(map.ram_bytes()),
        map.regions().len(),
        map.highest_ram_address()
    );

    let kernel_image = handoff.image.and_then(|info| match mm::image::init(info) {
        Ok(image) => {
            log_ok!("Read kernel image headers ({} sections)", image.sections().len());
            for section in image.sections() {
                log_info!(
                    "Kernel section {:<8} at {:#x} ({} KiB, {}{})",
                    section.name(),
                    section.start,
                    section.size.div_ceil(1024),
                    if section.writable { "writable" } else { "read-only" },
                    if section.executable { ", executable" } else { "" }
                );
            }
            Some(image)
        }
        Err(error) => {
            log_warn!("Kernel image headers — {error}; the image stays writable and executable");
            None
        }
    });

    match phys::init(map, memory_to_take(handoff)) {
        Ok(report) => log_ok!(
            "Started physical memory manager ({} free in {} frames, {} KiB bitmap at {:#x})",
            Mib(report.free_frames as u64 * PAGE_SIZE),
            report.free_frames,
            report.bitmap_bytes.div_ceil(1024),
            report.bitmap_address
        ),
        Err(error) => {
            log_fail!("Physical memory manager — {error}");
            boot_halt("a frame allocator");
        }
    }

    match paging::build(map, kernel_image, framebuffer::info()) {
        Ok(report) => log_ok!(
            "Built kernel page tables ({}-level, identity map of {} GiB, {} image sections protected)",
            report.levels,
            report.identity_limit >> 30,
            report.protected_sections
        ),
        Err(error) => {
            log_fail!("Kernel page tables — {error}");
            boot_halt("its own page tables");
        }
    }
    match paging::activate() {
        Ok(state) => {
            log_ok!(
                "Switched to kernel page tables (root at {:#x}, write protection on, no-execute {})",
                state.root,
                if state.no_execute { "on" } else { "not supported by this CPU" }
            );
            if framebuffer::info().is_some() {
                log_info!(
                    "Framebuffer is mapped {}",
                    if state.write_combining { "write-combining" } else { "with default caching (CPU has no PAT)" }
                );
            }
        }
        Err(error) => {
            log_fail!("Switch to kernel page tables — {error}");
            boot_halt("its own page tables");
        }
    }
    match paging::self_test() {
        Ok(()) => log_ok!("Verified page tables (addresses that are mapped anew lead to their new memory)"),
        Err(reason) => {
            log_fail!("Kernel page tables self-test — {reason}");
            boot_halt("working page tables");
        }
    }

    match heap::init() {
        Ok(bytes) => log_ok!("Initialized kernel heap ({} KiB at {:#x})", bytes / 1024, paging::HEAP_BASE),
        Err(error) => {
            log_fail!("Kernel heap — {error}");
            boot_halt("a heap");
        }
    }
    match heap::self_test() {
        Ok(mapped) => log_ok!(
            "Verified kernel heap (allocate, grow to {} KiB, release)",
            mapped / 1024
        ),
        Err(reason) => {
            log_fail!("Kernel heap self-test — {reason}");
            boot_halt("a working heap");
        }
    }
    console::remember();
    match large::self_test() {
        Ok(()) => log_ok!(
            "Verified large pieces of memory (pages of their own from {} KiB on at {:#x}, which come back)",
            large::LEAST_BYTES / 1024,
            paging::LARGE_BASE
        ),
        Err(reason) => {
            log_fail!("Large pieces of memory — {reason}");
            boot_halt("a working heap");
        }
    }
    firmware::prepare(map);
    let (free, tracked) = phys::frame_counts();
    log_info!(
        "Memory after kernel setup: {} free of {} managed",
        Mib(free as u64 * PAGE_SIZE),
        Mib(tracked as u64 * PAGE_SIZE)
    );
}

/// How many bytes of the free memory the kernel takes. A test build can be told to take no more than so
/// much, as if the computer had no more, and leaves the rest alone. So a scenario says how much the
/// kernel has when it begins, whatever the firmware keeps for itself and however large the kernel is.
#[cfg(feature = "crash-test")]
fn memory_to_take(handoff: &Handoff) -> u64 {
    match handoff.said.free_memory() {
        Some(kib) => {
            log_warn!("Physical memory — this test build was told to take {kib} KiB of what is free, and leaves the rest alone");
            kib.saturating_mul(1024)
        }
        None => u64::MAX,
    }
}
#[cfg(not(feature = "crash-test"))]
fn memory_to_take(_: &Handoff) -> u64 {
    u64::MAX
}

/// Starts the task that makes room when memory runs out. That is one of the last things of the boot
/// sequence: whatever is short of memory before says so and does without, and nobody would clean up
/// after a program that was ended.
pub fn start_keeper() {
    match keeper::start() {
        Ok(0) => log_ok!("Started memory keeper (there are no programs that it could end)"),
        Ok(least) => log_ok!("Started memory keeper (if less than {} are left, it ends a program)", Mib(least)),
        Err(error) => log_warn!("Memory keeper — {error}; if memory runs out, no program is ended"),
    }
}
