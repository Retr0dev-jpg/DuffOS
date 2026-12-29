//! The phases of the start, a file for each part of the system. `kernel_main`
//! calls them in their order. A phase does its steps one after the other and
//! logs the real outcome of each once it has finished: whatever has to start
//! with the system adds its step to the phase it belongs to, or is a phase
//! of its own.

use crate::arch::{cpu, percpu, smp};
use crate::boot::origin::Answers;
use crate::boot::{ImageInfo, LiveImage, RsdpLocation, Stored};
use crate::drivers::serial;
use crate::klog::{log_fail, log_info};
use crate::mm::memmap::PhysicalMemoryMap;
use crate::mm::phys;
use crate::proof;

pub mod acpi;
pub mod desktop;
#[cfg(feature = "fails-at-start")]
pub mod failure;
pub mod firmware;
pub mod memory;
pub mod processor;
pub mod root;
pub mod screen;
pub mod storage;
pub mod swap;
pub mod user;
mod waiting;

/// What the firmware phase passes on to the rest of the boot sequence.
pub struct Handoff {
    pub image: Option<ImageInfo>,
    pub rsdp: Option<RsdpLocation>,
    /// What the firmware says about this start.
    pub said: Answers,
    /// The disk image of a live medium, if the kernel was started from one.
    pub live_image: Option<LiveImage>,
    pub memory_map: &'static PhysicalMemoryMap,
    /// What was chosen of the things that have to be known before there is a disk.
    pub stored: Stored,
}

/// If a step fails and no more memory is left than this, a mebibyte, it has failed for want of memory.
const FEW_FRAMES: usize = 256;

/// Stops the boot after a step has failed that the kernel cannot do without.
fn boot_halt(missing: &str) -> ! {
    if proof::goes_back_to().is_some() {
        // The computer goes back to the version before, which gets further.
        panic!("the start cannot continue without {missing}");
    }
    log_fail!("Boot — cannot continue without {missing}; system halted");
    let (free, managed) = phys::frame_counts();
    if managed != 0 && free < FEW_FRAMES {
        // What is missing is a word for those who know the system. This is for whoever sits there.
        log_info!("This computer has too little memory for DuffOS. It should have 128 MiB or more");
    }
    if percpu::running_count() > 1 {
        smp::park_others();
    }
    serial::flush();
    cpu::halt_forever()
}
