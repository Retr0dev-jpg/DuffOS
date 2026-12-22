//! DuffOS kernel.
//!
//! The kernel is a single UEFI application. The firmware loads it as
//! `\EFI\BOOT\BOOTX64.EFI`; `efi_main` runs the whole boot sequence, logging
//! every step, and ends by starting the desktop.

#![no_std]
#![no_main]
#![deny(unsafe_op_in_unsafe_fn)]

extern crate alloc;

mod acpi;
mod apps;
mod arch;
mod boot;
mod clipboard;
mod display;
mod drivers;
mod fs;
mod gui;
mod input;
mod installer;
mod klog;
mod mm;
mod net;
mod panic;
mod power;
mod registry;
mod settings;
mod sync;
mod task;
mod time;
mod user;
mod util;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use duffos_fs::{FileSystem, FsError};
use duffos_fs::block::{Partition, SECTOR_SIZE};
use duffos_fs::fat32::Fat32;
use duffos_fs::gpt::{self, GptError, GptPartition, Guid};
use duffos_kcore::acpi::{AddressSpace, GenericAddress};
use duffos_kcore::display::{Reason, Size};
use duffos_registry::programs;

use crate::arch::{apic, cpu, cpuinfo, gdt, interrupts, ioapic, pic};
use crate::boot::{ImageInfo, LiveImage, LiveImageError, RsdpLocation, ScreenInfo, StoredScreen};
use crate::drivers::ahci::{self, PortOutcome};
use crate::drivers::ramdisk::RamDisk;
use crate::drivers::ps2::{DeviceError, Ps2Error};
use crate::drivers::{disk, framebuffer, pci, ps2, rtc, serial, usb};
use crate::apps::Place;
use crate::gui::desktop::{self, Desktop};
use crate::gui::{console, icons};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::memmap::{PAGE_SIZE, PhysicalMemoryMap};
use crate::mm::{heap, paging, phys};
use crate::task::TaskId;
use crate::time::Deadline;
use crate::util::{FixedString, Mib};

/// Kernel version, taken from the crate manifest.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[uefi::entry]
fn efi_main() -> uefi::Status {
    kernel_main()
}

/// The boot sequence. Each step logs its real outcome once it has finished.
fn kernel_main() -> ! {
    let handoff = take_over_from_firmware();
    set_up_cpu();
    set_up_memory(&handoff);
    set_up_platform(&handoff);
    start_scheduler();
    start_user_space();
    enumerate_pci();
    usb::start();
    start_storage_driver(handoff.live_image);
    mount_root_file_system();
    registry::load();
    installer::recover();
    // After the registry, which holds the settings of the network; before
    // the desktop, which shows how the network stands.
    net::start();
    start_input();
    let desktop_task = start_desktop();
    if desktop_task.is_none() {
        // A clean shutdown is asked for on the desktop. Without one the
        // system keeps running, and the log says so instead of leaving the
        // reader to wonder why nothing more happens.
        log_warn!("Desktop — not available; the computer has to be switched off or reset by hand");
    }
    serial::flush();

    // The boot sequence is over. From here on this task cleans up after the
    // programs that end, and waits for somebody to ask for the system to be
    // shut down.
    loop {
        apps::reap();
        user::reap();
        // The registry may name other programs for the Menu than before.
        apps::refresh();
        // A program that the user wants ended and that does not end by
        // itself is ended by force after a while.
        let ending = apps::end_overdue();
        if let Some(action) = power::requested() {
            // Only comes back if the user called the shutdown off.
            power::shut_down(action, desktop_task);
        }
        if ending {
            task::wait_timeout(apps::END_POLL_MS);
        } else {
            task::wait();
        }
    }
}

/// Stops the boot after a step has failed that the kernel cannot do without.
fn boot_halt(missing: &str) -> ! {
    log_fail!("Boot — cannot continue without {missing}; system halted");
    serial::flush();
    cpu::halt_forever()
}

/// What the firmware phase passes on to the rest of the boot sequence.
struct Handoff {
    image: Option<ImageInfo>,
    rsdp: Option<RsdpLocation>,
    /// The disk image of a live medium, if the kernel was started from one.
    live_image: Option<LiveImage>,
    memory_map: &'static PhysicalMemoryMap,
}

/// Collects everything that only UEFI boot services can provide, then leaves
/// the firmware behind.
fn take_over_from_firmware() -> Handoff {
    // The serial port comes first so that everything after it reaches the host.
    match serial::init() {
        Ok(()) => log_ok!("Initialized serial port (COM1, 115200 baud, 8N1)"),
        Err(error) => log_warn!("Serial port (COM1) — {error}; the log is not mirrored"),
    }
    log_info!("DuffOS {VERSION} (x86_64) is starting");

    let firmware = boot::firmware_info();
    log_ok!(
        "Received control from UEFI firmware ({}, revision {:#x}, UEFI {}.{})",
        firmware.vendor,
        firmware.firmware_revision,
        firmware.uefi_major,
        firmware.uefi_minor
    );
    let image = boot::loaded_image();
    match image {
        Some(image) => log_info!("Kernel image loaded at {:#x} ({} KiB)", image.base, image.size / 1024),
        None => log_warn!("Kernel image location — Loaded Image Protocol unavailable"),
    }

    // The size of the screen can only be asked for now, so the firmware has
    // to read what the user chose: the kernel has no file system yet.
    let chosen = match boot::stored_screen_size() {
        StoredScreen::Size(size, stored_in) => {
            log_ok!("Read the screen size chosen in Settings ({size}, from {})", stored_in.path());
            Some(size)
        }
        StoredScreen::Automatic => {
            log_info!("The settings leave the size of the screen to the system");
            None
        }
        StoredScreen::NoSettings => {
            log_info!("No settings are stored yet; the size of the screen is up to the system");
            None
        }
        StoredScreen::NoVolume => {
            log_info!(
                "The firmware shows no DuffOS volume beside the one it started the kernel from; the size of the screen is up to the system"
            );
            None
        }
        StoredScreen::Unreadable(stored_in, status) => {
            log_warn!(
                "Stored screen size — the firmware cannot read {} ({status:?}); the size is up to the system",
                stored_in.path()
            );
            None
        }
    };
    match boot::init_graphics(chosen) {
        Ok(report) => {
            let fb = report.framebuffer;
            framebuffer::register(fb);
            if report.set_mode_failed {
                log_warn!("Video mode selection — firmware rejected the preferred mode, keeping its own");
            }
            log_ok!(
                "Configured GOP framebuffer ({}x{}, 32 bpp {}, {} modes offered{})",
                fb.width,
                fb.height,
                fb.layout.name(),
                report.mode_count,
                if report.mode_changed { ", mode switched" } else { "" }
            );
            report_screen_size(&report, chosen);
            log_info!(
                "Framebuffer at {:#x}, {} KiB, {} pixels per scan line",
                fb.base,
                fb.size / 1024,
                fb.stride
            );
            let (columns, rows) = console::init(fb);
            log_ok!("Started boot console on framebuffer ({columns}x{rows} characters)");
        }
        Err(error) => log_fail!("GOP framebuffer setup — {error}"),
    }

    // The ACPI root pointer is only reachable through a boot services table.
    let rsdp = boot::find_rsdp();
    match rsdp {
        Some(rsdp) => log_ok!(
            "Located ACPI root pointer at {:#x} (ACPI {})",
            rsdp.address,
            if rsdp.acpi2 { "2.0+" } else { "1.0" }
        ),
        None => log_warn!("ACPI root pointer — not present in the UEFI configuration table"),
    }

    // A live medium (the ISO) is one DuffOS has no driver for, but the
    // firmware can read it for as long as boot services run.
    let live_image = match boot::load_live_image() {
        Ok(Some(image)) => {
            log_ok!(
                "Loaded live image from the boot volume ({}, {} in {} pieces of {} KiB)",
                boot::LIVE_IMAGE_NAME,
                Mib(image.bytes),
                image.chunks,
                image.chunk_bytes / 1024
            );
            Some(image)
        }
        Ok(None) => {
            log_info!("The boot volume carries no live image; the root file system is expected on a disk");
            None
        }
        Err(LiveImageError::NoBootVolume) => {
            log_warn!("Live image — {}; none is looked for", LiveImageError::NoBootVolume);
            None
        }
        Err(error) => {
            log_fail!("Live image — {error}");
            None
        }
    };

    // SAFETY: every boot-services object used above has been dropped.
    let firmware_map = unsafe { boot::exit_boot_services() };
    log_ok!("Exited UEFI boot services");

    let memory_map = mm::memmap::init(&firmware_map);
    // The buffer behind the firmware's map was allocated by boot services,
    // which no longer exist; it must never be handed back to them.
    core::mem::forget(firmware_map);
    let Some(memory_map) = memory_map else {
        log_fail!("Memory map — already initialized");
        boot_halt("the memory map");
    };
    log_ok!(
        "Parsed memory map from firmware ({} regions, {} RAM, {} usable)",
        memory_map.reported_regions(),
        Mib(memory_map.ram_bytes()),
        Mib(memory_map.usable_bytes())
    );
    if memory_map.reported_regions() > memory_map.regions().len() {
        log_warn!(
            "Memory map — firmware reported {} regions, only {} are tracked",
            memory_map.reported_regions(),
            memory_map.regions().len()
        );
    }

    Handoff {
        image,
        rsdp,
        live_image,
        memory_map,
    }
}

/// Says in the log why the screen has the size it has, and keeps what was
/// found out about the screen for the Settings program.
fn report_screen_size(report: &boot::GraphicsReport, chosen: Option<Size>) {
    let fb = report.framebuffer;
    let current = Size::new(fb.width as u32, fb.height as u32);
    let sizes = report.sizes.as_slice();
    let screen = match report.screen {
        ScreenInfo::Native(native) => format_fixed(format_args!("the screen's own size is {native}, by its EDID")),
        ScreenInfo::Unusable(error) => format_fixed(format_args!("the screen's EDID is of no use: {error}")),
        ScreenInfo::Unknown => format_fixed(format_args!("the firmware passes on no EDID of the screen")),
    };
    // The firmware may have refused the size, or there was none to ask for.
    let reason = report.choice.filter(|choice| choice.size == current).map(|choice| choice.reason);
    if let (Some(chosen), Some(choice)) = (chosen, report.choice)
        && choice.chosen_missing
        && !cfg!(feature = "small-screen")
    {
        log_warn!("Screen size — {chosen} was chosen in Settings, but the firmware does not offer it");
    }
    match reason {
        Some(Reason::Chosen) => log_info!("Screen size {current}: chosen in Settings ({screen})"),
        Some(Reason::Native) => log_info!("Screen size {current}: {screen}"),
        Some(Reason::NearNative) => log_info!(
            "Screen size {current}: the largest size offered that fits the screen and is not above {} ({screen})",
            duffos_kcore::display::AUTOMATIC_LIMIT
        ),
        Some(Reason::Default) if cfg!(feature = "small-screen") => {
            log_info!("Screen size {current}: this test build takes the smallest screen the desktop is meant for")
        }
        Some(Reason::Default) => log_info!(
            "Screen size {current}: the largest size offered up to {} ({screen})",
            duffos_kcore::display::DEFAULT_LIMIT
        ),
        Some(Reason::Smallest) => log_info!("Screen size {current}: the smallest size offered ({screen})"),
        None => log_info!("Screen size {current}: the firmware's own choice ({screen})"),
    }
    match (sizes.first(), sizes.last()) {
        (Some(first), Some(last)) if sizes.len() > 1 => log_info!(
            "{} screen sizes can be chosen in Settings for the next start, from {first} to {last}",
            sizes.len()
        ),
        _ => log_info!("The firmware offers no other screen size to choose from"),
    }
    display::register(display::Display {
        current,
        native: report.screen.native(),
        sizes: report.sizes,
    });
}

/// Text for the log, made without the heap, which does not exist yet when
/// the screen is set up.
fn format_fixed(arguments: core::fmt::Arguments<'_>) -> FixedString<96> {
    let mut text = FixedString::new();
    let _ = text.write_fmt(arguments);
    text
}

/// Identifies the CPU and gives it the kernel's own descriptor tables and
/// exception handlers.
fn set_up_cpu() {
    let info = cpuinfo::detect();
    log_ok!(
        "Identified CPU ({}, family {} model {} stepping {})",
        info.vendor,
        info.family,
        info.model,
        info.stepping
    );
    log_info!("CPU model: {}", info.brand);
    let mut features = FixedString::<160>::new();
    for name in info.features.names() {
        let _ = write!(features, "{}{name}", if features.is_empty() { "" } else { " " });
    }
    log_info!("CPU features: {features}");
    if let Some(hypervisor) = &info.hypervisor {
        log_info!("Running under a hypervisor ({hypervisor})");
    }
    if let Some(missing) = info.features.missing_requirement() {
        log_fail!("CPU feature check — required feature '{missing}' is missing");
        boot_halt("that CPU feature");
    }

    gdt::init();
    if gdt::is_loaded() {
        log_ok!(
            "Loaded GDT and TSS (flat 64-bit segments, {} emergency stacks)",
            gdt::EMERGENCY_STACK_COUNT
        );
    } else {
        log_fail!("GDT and TSS — the CPU does not report the kernel's tables as loaded");
        boot_halt("its own segment tables");
    }

    interrupts::init();
    if interrupts::is_loaded() {
        log_ok!("Loaded IDT (256 vectors)");
    } else {
        log_fail!("IDT — the CPU does not report the kernel's table as loaded");
        boot_halt("its interrupt table");
    }
    if interrupts::self_test() {
        log_ok!("Installed CPU exception handlers (breakpoint round trip verified)");
    } else {
        log_fail!("CPU exception handlers — the breakpoint test exception was not handled");
        boot_halt("working exception handling");
    }
}

/// Starts the memory manager: frame allocator, page tables and heap.
fn set_up_memory(handoff: &Handoff) {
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

    match phys::init(map) {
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
    let (free, tracked) = phys::frame_counts();
    log_info!(
        "Memory after kernel setup: {} free of {} managed",
        Mib(free as u64 * PAGE_SIZE),
        Mib(tracked as u64 * PAGE_SIZE)
    );
}

/// Text for a register location found in an ACPI table.
struct RegisterLocation(Option<GenericAddress>);

impl core::fmt::Display for RegisterLocation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            None => f.write_str("absent"),
            Some(register) => match register.space {
                AddressSpace::Io => write!(f, "I/O port {:#x}", register.address),
                AddressSpace::Memory => write!(f, "memory {:#x}", register.address),
                AddressSpace::PciConfig => write!(f, "PCI configuration {:#x}", register.address),
                AddressSpace::Other(space) => write!(f, "address space {space} at {:#x}", register.address),
            },
        }
    }
}

/// Reads the ACPI tables and logs what they say.
fn read_acpi_tables(rsdp: Option<RsdpLocation>) -> Option<&'static acpi::Acpi> {
    let acpi = match acpi::init(rsdp?) {
        Ok(acpi) => acpi,
        Err(error) => {
            log_fail!("ACPI tables — {error}");
            return None;
        }
    };
    log_ok!(
        "Read ACPI root table ({}, OEM {}, {} tables)",
        if acpi.uses_xsdt { "XSDT" } else { "RSDT" },
        acpi.oem_id(),
        acpi.table_count()
    );
    if acpi.unreadable_tables > 0 {
        log_warn!("ACPI tables — {} entries of the root table are unreadable", acpi.unreadable_tables);
    }
    for table in acpi.tables().chain(acpi.dsdt.iter()) {
        log_info!(
            "ACPI table {} revision {} at {:#x} ({} bytes{})",
            table.signature(),
            table.revision,
            table.address,
            table.bytes().len(),
            if table.checksum_ok { "" } else { ", wrong checksum" }
        );
    }

    match &acpi.madt {
        Some(madt) => log_ok!(
            "Parsed ACPI MADT (processors: {}, I/O APICs: {}, interrupt overrides: {}, legacy PICs: {})",
            madt.enabled_cpus,
            madt.io_apics().len(),
            madt.overrides().len(),
            if madt.has_legacy_pics { "present" } else { "absent" }
        ),
        None => log_fail!("ACPI MADT — table not found; device interrupts cannot be routed"),
    }
    match &acpi.fadt {
        Some(fadt) => {
            log_ok!(
                "Parsed ACPI FADT (revision {}, PM1a control: {}, reset register: {})",
                fadt.revision,
                RegisterLocation(fadt.pm1a_control),
                RegisterLocation(fadt.reset_register)
            );
            match acpi.soft_off {
                Some(sleep) => log_ok!(
                    "Found ACPI soft-off state S5 (sleep type {} / {})",
                    sleep.a,
                    sleep.b
                ),
                None => log_warn!("ACPI soft-off state S5 — not found; power-off will go through UEFI"),
            }
        }
        None => log_warn!("ACPI FADT — table not found; power-off and reboot will go through UEFI"),
    }
    Some(acpi)
}

/// Brings up the interrupt controllers and the system timer, then unmasks
/// interrupts.
fn set_up_platform(handoff: &Handoff) {
    let acpi = read_acpi_tables(handoff.rsdp);
    let madt = acpi.and_then(|acpi| acpi.madt.as_ref());
    let fadt = acpi.and_then(|acpi| acpi.fadt.as_ref());

    if pic::remap_and_mask(interrupts::IRQ_BASE_VECTOR) {
        log_ok!("Masked legacy PICs (8259, remapped to vectors 0x20-0x2f)");
    } else {
        log_warn!("Legacy PICs (8259) — mask registers did not read back as written");
    }

    match apic::init() {
        Ok(report) => log_ok!(
            "Enabled local APIC (ID {}, version {:#x}, {})",
            report.id,
            report.version,
            if report.x2apic { "x2APIC mode" } else { "xAPIC mode" }
        ),
        Err(error) => {
            log_fail!("Local APIC — {error}");
            boot_halt("a local APIC");
        }
    }
    if let Some(madt) = madt {
        if madt.enabled_cpus > 1 {
            log_info!("{} processors present; DuffOS runs on the boot processor only", madt.enabled_cpus);
        }
        for entry in madt.io_apics() {
            match ioapic::register(entry) {
                Ok(report) => log_ok!(
                    "Initialized I/O APIC {} (version {:#x}, {} lines from GSI {}, all masked)",
                    report.id,
                    report.version,
                    report.lines,
                    report.gsi_base
                ),
                Err(error) => log_fail!("I/O APIC at {:#x} — {error}", entry.address),
            }
        }
        ioapic::set_overrides(madt.overrides());
        for entry in madt.overrides() {
            log_info!(
                "ISA IRQ {} is wired to GSI {} ({}, {})",
                entry.source,
                entry.gsi,
                if entry.level_triggered() { "level" } else { "edge" },
                if entry.active_low() { "active low" } else { "active high" }
            );
        }
    }

    let calibration = match time::calibrate(fadt) {
        Ok(calibration) => calibration,
        Err(error) => {
            log_fail!("Timer calibration — {error}");
            boot_halt("a calibrated timer");
        }
    };
    if let Some(clock) = calibration.rejected {
        log_warn!("{clock} — it gave no usable time measurement; the {} is used instead", calibration.reference);
    }
    log_ok!(
        "Calibrated local APIC timer against {} ({} kHz after divider {})",
        calibration.reference,
        calibration.apic_timer_hz / 1000,
        apic::TIMER_DIVISOR
    );
    log_ok!("Calibrated time-stamp counter ({} MHz)", calibration.tsc_hz / 1_000_000);

    time::start(&calibration);
    log_ok!("Started system timer ({} Hz, local APIC periodic mode)", time::TICK_HZ);

    // SAFETY: the IDT is loaded, every vector has a gate, the interrupt
    // controllers are initialized and all device lines are masked.
    unsafe { cpu::enable_interrupts() };
    log_ok!("Enabled interrupts");
    let wanted = 3;
    let timeout_ms = 500;
    let seen = time::wait_for_ticks(wanted, timeout_ms);
    if seen >= wanted {
        log_ok!("Verified timer interrupts ({seen} ticks arrived, {} ms each)", time::MS_PER_TICK);
    } else {
        log_fail!("Timer interrupts — only {seen} ticks arrived within {timeout_ms} ms");
        boot_halt("a system timer");
    }

    match rtc::init(fadt.map_or(0, |fadt| fadt.century_register)) {
        Ok(now) => log_ok!("Read real-time clock ({now})"),
        Err(error) => log_warn!("Real-time clock — {error}; file time stamps will be wrong"),
    }
}

/// Starts multitasking. From here on the boot sequence is one task among
/// several.
fn start_scheduler() {
    if let Err(error) = task::init() {
        log_fail!("Scheduler — {error}");
        boot_halt("a scheduler");
    }
    log_ok!(
        "Started scheduler (round robin, {} ms time slice, up to {} tasks)",
        time::MS_PER_TICK,
        task::MAX_TASKS
    );
    match task::self_test() {
        Ok(result) => log_ok!(
            "Verified task switching ({} switches in {} ms; the timer preempts a busy task)",
            result.switches,
            result.elapsed_ms
        ),
        Err(error) => {
            log_fail!("Task switching — {error}");
            boot_halt("working task switches");
        }
    }
}

/// Prepares the system for programs that are not part of the kernel, and
/// proves with a test program that they run and can be contained.
fn start_user_space() {
    let space = match user::init() {
        Ok(space) => space,
        Err(error) => {
            log_fail!("User space — {error}; programs cannot be started");
            return;
        }
    };
    log_ok!(
        "Made the segments of the programs usable (ring 3 code and data in the GDT; the TSS names the kernel stack of the running task)"
    );
    log_ok!(
        "Opened the system call gate (interrupt {:#x}, the only one a program may raise; contract version {})",
        interrupts::SYSCALL_VECTOR,
        duffos_abi::ABI_VERSION
    );
    let support = |on: bool| if on { "on" } else { "not supported by this CPU" };
    log_ok!(
        "Shielded the kernel from programs (floating-point and vector instructions trap; execution prevention {}, access prevention {})",
        support(space.protection.smep),
        support(space.protection.smap)
    );
    log_ok!(
        "Started user space (an address space for each program, {}-level tables; up to {} programs, {} each at most, {} kept back for the kernel)",
        space.levels,
        user::MAX_PROGRAMS,
        Mib(space.program_limit),
        Mib(space.reserved)
    );
    log_ok!("Started program loader (ELF64 for x86_64 with a DuffOS note, linked to a fixed address)");
    match user::carried_copy_bytes() {
        0 => log_warn!(
            "This kernel carries no copy of the Command Prompt: if the volume cannot be read, no program can be started"
        ),
        bytes => log_info!(
            "The kernel carries a copy of the Command Prompt ({} KiB), for when its file on the volume cannot be read",
            bytes.div_ceil(1024)
        ),
    }
    match user::self_test() {
        Ok(test) => {
            log_ok!(
                "Verified user space ({} test programs in {} ms: system calls from ring 3, bad pointers and unknown calls refused, two copies with memory of their own, a write to kernel memory contained, an endless loop ended from outside)",
                test.programs,
                test.elapsed_ms
            );
            log_info!(
                "A system call takes about {} ns ({} clock cycles, the average of {} calls)",
                test.nanoseconds_per_call,
                test.cycles_per_call,
                test.timed_calls
            );
            if test.frames_lost == 0 {
                log_info!("The test programs gave back every frame they had");
            } else {
                log_warn!(
                    "User space — {} frames did not come back after the test programs had ended",
                    test.frames_lost
                );
            }
        }
        Err(error) => {
            user::close();
            log_fail!("User space self-test — {error}; programs cannot be started");
        }
    }
}

/// Finds the devices on the PCI bus.
fn enumerate_pci() {
    let devices = match pci::enumerate() {
        Ok(devices) => devices,
        Err(error) => {
            log_fail!("PCI enumeration — {error}");
            return;
        }
    };
    let mut buses = 0;
    let mut last_bus = None;
    for device in devices {
        if last_bus != Some(device.location.bus) {
            last_bus = Some(device.location.bus);
            buses += 1;
        }
    }
    log_ok!(
        "Enumerated PCI devices ({} on {buses} {})",
        devices.len(),
        if buses == 1 { "bus" } else { "buses" }
    );
    for device in devices {
        let mut behind = FixedString::<16>::new();
        if let Some(bus) = device.secondary_bus {
            let _ = write!(behind, " to bus {bus:02x}");
        }
        log_info!(
            "PCI {}: {}{behind} [{:04x}:{:04x}, revision {}]",
            device.location,
            device.class_name(),
            device.vendor_id,
            device.device_id,
            device.revision
        );
    }
}

/// Starts the storage driver: takes over the AHCI controllers and registers
/// the disks behind them, then the disks on the USB ports. The disk image of
/// a live medium becomes a disk of its own, ahead of all others, so that its
/// file system is the one that gets mounted.
fn start_storage_driver(live_image: Option<LiveImage>) {
    let mut ram_disk = false;
    if let Some(image) = live_image {
        // SAFETY: the firmware set the pieces of the image aside for the
        // kernel (memory of the type "loader data"), so the frame allocator
        // never hands them out and nothing else refers to them; all RAM is
        // identity mapped writable.
        match unsafe { RamDisk::new(image.chunk_addresses(), image.chunk_bytes, image.bytes) } {
            Some(disk) => {
                let number = disk::register("RAM disk".into(), Box::new(disk));
                ram_disk = true;
                log_ok!(
                    "Registered live image as disk {number} (RAM disk, {}, {} sectors)",
                    Mib(image.bytes),
                    image.bytes / SECTOR_SIZE as u64
                );
                log_info!(
                    "Disk {number} exists in memory only: what is written to it is lost when the computer is switched off or restarted"
                );
            }
            None => log_fail!("RAM disk — the live image in memory is not a whole number of sectors"),
        }
    }

    let mut controllers = 0;
    let mut disks = 0;
    for device in pci::devices().iter().filter(|device| device.is_ahci()) {
        controllers += 1;
        let host = match ahci::init(device) {
            Ok(host) => host,
            Err(error) => {
                log_fail!("AHCI controller at {} — {error}", device.location);
                continue;
            }
        };
        log_ok!(
            "Initialized AHCI controller at {} (AHCI {}, {} ports, {} command slots, {}-bit addresses{})",
            device.location,
            host.version,
            host.port_count,
            host.command_slots,
            if host.wide_addresses { 64 } else { 32 },
            if host.taken_from_firmware { ", taken over from the firmware" } else { "" }
        );
        let mut empty = 0;
        for (port, outcome) in host.ports {
            match outcome {
                PortOutcome::Empty => empty += 1,
                PortOutcome::Other(kind) => log_info!("AHCI port {port}: {kind}, not used"),
                PortOutcome::Failed(error) => log_fail!("AHCI port {port} — {error}"),
                PortOutcome::Disk(found) => {
                    let identity = *found.identity();
                    let name = format!("{} on AHCI port {port}", identity.model);
                    let number = disk::register(name, Box::new(found));
                    disks += 1;
                    log_ok!(
                        "Detected SATA disk on AHCI port {port} as disk {number} ({}, {}, {} sectors)",
                        identity.model,
                        Mib(identity.sectors * SECTOR_SIZE as u64),
                        identity.sectors
                    );
                    log_info!(
                        "Disk {number}: serial number {}, firmware {}, write cache {}",
                        identity.serial,
                        identity.firmware,
                        if identity.write_cache_enabled { "on" } else { "off" }
                    );
                }
            }
        }
        if empty > 0 {
            log_info!("AHCI controller at {}: {empty} ports without a device", device.location);
        }
    }
    // USB disks come after the SATA disks, in the order of their ports.
    let usb_disks = usb::register_disks();
    let count = |disks: usize| if disks == 1 { "disk" } else { "disks" };
    match (disks, usb_disks) {
        (0, 0) => {
            // What could have held a disk decides what is said to be missing.
            let (missing, hint) = match (controllers, usb::has_controller()) {
                (0, false) => ("AHCI controller", "; the disk must be attached to a SATA controller"),
                (_, false) => ("SATA disk", ""),
                (0, true) => (
                    "AHCI controller and no USB disk",
                    "; the disk must be attached to a SATA controller or to a USB port",
                ),
                (_, true) => ("SATA disk and no USB disk", ""),
            };
            if ram_disk {
                // A system started from a live medium needs no disk of its own.
                log_info!("No {missing} found; the RAM disk is the only disk");
            } else {
                log_fail!("Storage driver — no {missing} found{hint}");
            }
        }
        (_, 0) => log_ok!("Started storage driver (AHCI, {disks} {})", count(disks)),
        (0, _) => log_ok!("Started storage driver (USB, {usb_disks} {})", count(usb_disks)),
        _ => log_ok!(
            "Started storage driver (AHCI, {disks} {}; USB, {usb_disks} {})",
            count(disks),
            count(usb_disks)
        ),
    }
}

/// GPT name of the partition that holds the root file system. The image
/// builder (`xtask`) gives the partition this name.
const ROOT_PARTITION_NAME: &str = "DuffOS";

/// Reads the partition table of every disk and returns the disk number and
/// the table entry of the root partition.
fn find_root_partition() -> Option<(usize, GptPartition)> {
    let mut root = None;
    for number in 0..disk::count() {
        let Some(mut device) = disk::open(number) else {
            continue;
        };
        let table = match gpt::read(&mut device) {
            Ok(table) => table,
            Err(GptError::NoTable) => {
                log_info!("Disk {number} has no GUID partition table and is not used");
                continue;
            }
            Err(error) => {
                log_fail!("Partition table of disk {number} — {error}");
                continue;
            }
        };
        if table.from_backup {
            log_warn!("Partition table of disk {number} — the primary copy is damaged; using the backup copy");
        }
        log_ok!(
            "Read partition table of disk {number} (GPT, {} {})",
            table.partitions.len(),
            if table.partitions.len() == 1 { "partition" } else { "partitions" }
        );
        for partition in table.partitions {
            log_info!(
                "Disk {number} partition {}: {} \"{}\", {}, first sector {}",
                partition.number,
                partition.type_name(),
                partition.name,
                Mib(partition.sectors() * SECTOR_SIZE as u64),
                partition.first_lba
            );
            if partition.type_guid != Guid::BASIC_DATA || partition.name != ROOT_PARTITION_NAME {
                continue;
            }
            match root.as_ref().map(|(first, _)| *first) {
                None => root = Some((number, partition)),
                Some(first) => log_info!(
                    "Disk {number} partition {} is not used: disk {first} already provides the root file system",
                    partition.number
                ),
            }
        }
    }
    root
}

/// Mounts the root file system and starts the file system service.
fn mount_root_file_system() {
    let Some((number, partition)) = find_root_partition() else {
        log_fail!("Root file system — no basic data partition named \"{ROOT_PARTITION_NAME}\" found");
        return;
    };
    let device =
        disk::open(number).and_then(|disk| Partition::new(disk, partition.first_lba, partition.sectors()).ok());
    let Some(device) = device else {
        log_fail!("Root file system — partition {} of disk {number} cannot be opened", partition.number);
        return;
    };
    let mut volume = match Fat32::mount(device, fs::clock) {
        Ok(volume) => volume,
        Err(error) => {
            log_fail!("Root file system (disk {number}, partition {}) — {error}", partition.number);
            return;
        }
    };

    if volume.was_dirty() {
        log_warn!("Root file system — it was not unmounted cleanly; checking it");
        match volume.check() {
            Ok(report) => match report.damage {
                None => log_ok!(
                    "Checked root file system ({} files, {} folders; freed {} lost clusters, cleared {} stray name entries, removed {} names left by renaming, repaired {} FAT sectors)",
                    report.files,
                    report.folders,
                    report.reclaimed_clusters,
                    report.orphaned_slots,
                    report.second_names,
                    report.mirrored_sectors
                ),
                Some(damage) => log_warn!(
                    "Root file system check — {damage}; nothing was repaired and the volume stays marked for checking"
                ),
            },
            Err(error) => log_fail!("Root file system check — {error}"),
        }
    }
    match volume.info() {
        Ok(info) => log_ok!(
            "Mounted FAT32 volume \"{}\" as / (disk {number}, partition {}; {} total, {} free, {}-byte clusters)",
            info.label,
            partition.number,
            Mib(info.total_bytes),
            Mib(info.free_bytes),
            info.cluster_bytes
        ),
        Err(error) => log_warn!("Root file system — mounted, but its free space is unknown ({error})"),
    }

    if !fs::set_root(volume) {
        log_fail!("File system service — a root file system is already mounted");
        return;
    }
    match fs::list("/") {
        Ok(entries) => {
            log_ok!("Started file system service (/ has {} entries)", entries.len());
            prepare_home_folders();
            prepare_desktop_folders();
        }
        Err(error) => log_fail!("File system service — cannot list /: {error}"),
    }
}

/// The folders that the File Explorer has places for and that Notepad
/// saves to first.
const HOME_FOLDERS: [&str; 3] = ["/Home", "/Home/Documents", "/Home/Pictures"];

/// Makes sure the folders are there that the file explorer has places for
/// and that Notepad saves to first.
fn prepare_home_folders() {
    let folders = HOME_FOLDERS;
    let mut made = 0;
    for folder in folders {
        let result = match fs::metadata(folder) {
            Ok(found) if found.is_dir => Ok(()),
            Ok(_) => Err(FsError::NotAFolder),
            Err(FsError::NotFound) => fs::create_dir(folder).map(|()| made += 1),
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            log_warn!("Home folders — {folder}: {error}");
            return;
        }
    }
    log_ok!("Home folders are in place ({}; {made} of them new)", folders.join(", "));
}

/// Makes sure the folders are there that hold the icons of the desktop
/// and what was deleted. A volume that was made by the build tool has both.
/// One that an older DuffOS has used has neither: it gets them here, and its
/// desktop the icons of a new one, which the log says.
fn prepare_desktop_folders() {
    use duffos_desk::standard;
    use duffos_fs::WriteMode;

    match fs::metadata(standard::BIN) {
        Ok(found) if found.is_dir => {}
        Ok(_) => log_warn!("Recycle Bin — {} is a file and not a folder", standard::BIN),
        Err(FsError::NotFound) => match fs::create_dir(standard::BIN) {
            Ok(()) => log_ok!("Made the folder of the Recycle Bin ({})", standard::BIN),
            Err(error) => log_warn!("Recycle Bin — {}: {error}", standard::BIN),
        },
        Err(error) => log_warn!("Recycle Bin — {}: {error}", standard::BIN),
    }
    match fs::metadata(standard::FOLDER) {
        Ok(found) if found.is_dir => return,
        Ok(_) => {
            log_warn!("Desktop — {} is a file and not a folder; the desktop has no icons", standard::FOLDER);
            return;
        }
        Err(FsError::NotFound) => {}
        Err(error) => {
            log_warn!("Desktop — {}: {error}", standard::FOLDER);
            return;
        }
    }
    if let Err(error) = fs::create_dir(standard::FOLDER) {
        log_warn!("Desktop — {}: {error}", standard::FOLDER);
        return;
    }
    let mut made = Vec::new();
    for icon in standard::SEVEN {
        let path = format!("{}/{}", standard::FOLDER, icon.file_name());
        match fs::write(&path, icon.shortcut().text().as_bytes(), WriteMode::Replace) {
            Ok(()) => made.push(icon.label),
            Err(error) => log_warn!("Desktop — {path}: {error}"),
        }
    }
    log_ok!(
        "Made the folder of the desktop ({}, with the {} icons of a new desktop: {})",
        standard::FOLDER,
        made.len(),
        made.join(", ")
    );
}

/// Starts the keyboard and mouse drivers and the input subsystem that
/// collects what they report.
fn start_input() {
    let fadt = acpi::get().and_then(|acpi| acpi.fadt.as_ref());
    if fadt.and_then(|fadt| fadt.has_8042) == Some(false) {
        log_info!("ACPI reports no PS/2 controller; looking for one anyway");
    }
    // The USB devices come first: a PS/2 keyboard or mouse that is not
    // there is no failure when a USB one does the work.
    let (usb_keyboards, usb_mice) = usb::start_input();
    let mut keyboard_runs = usb_keyboards > 0;
    let mut mouse_runs = usb_mice > 0;
    match ps2::init_controller() {
        Ok(controller) => {
            log_ok!(
                "Initialized PS/2 controller ({}, self-test passed)",
                if controller.two_ports { "two ports" } else { "one port" }
            );
            let keyboard = match ps2::setup_keyboard(&controller) {
                Ok(()) => true,
                Err(DeviceError::NoDevice) if usb_keyboards > 0 => {
                    log_info!("No PS/2 keyboard is connected; the keyboard is a USB device");
                    false
                }
                Err(error) => {
                    log_fail!("PS/2 keyboard — {error}");
                    false
                }
            };
            let mouse = match ps2::setup_mouse(&controller) {
                Ok(info) => Some(info),
                Err(DeviceError::NoDevice | DeviceError::NoPort) if usb_mice > 0 => {
                    log_info!("No PS/2 mouse is connected; the mouse is a USB device");
                    None
                }
                Err(error) => {
                    log_fail!("PS/2 mouse — {error}");
                    None
                }
            };
            let started = ps2::start(keyboard, mouse);
            match started.keyboard {
                Some(Ok(line)) => {
                    keyboard_runs = true;
                    log_ok!("Started PS/2 keyboard driver (scan code set 2, US layout, IRQ 1 on interrupt line {line})");
                }
                Some(Err(error)) => log_fail!("PS/2 keyboard — {error}"),
                None => {}
            }
            match (started.mouse, mouse) {
                (Some(Ok(line)), Some(info)) => {
                    mouse_runs = true;
                    log_ok!(
                        "Started PS/2 mouse driver ({}, IRQ 12 on interrupt line {line})",
                        if info.has_wheel { "with wheel" } else { "without wheel" }
                    );
                }
                (Some(Err(error)), _) => log_fail!("PS/2 mouse — {error}"),
                _ => {}
            }
        }
        Err(Ps2Error::NotPresent) if usb_keyboards > 0 => {
            log_info!("No PS/2 controller found; keyboard and mouse have to be USB devices");
        }
        Err(error) => log_fail!("PS/2 controller — {error}"),
    }

    input::start();
    log_ok!(
        "Started input subsystem (keyboard: {}, mouse: {}, queue for {} events)",
        if keyboard_runs { "yes" } else { "no" },
        if mouse_runs { "yes" } else { "no" },
        input::CAPACITY
    );
    if !keyboard_runs {
        log_warn!("Input — there is no keyboard; the command prompt cannot be typed into");
    }
}

/// Distance between the edges of the screen and the windows that the start
/// places.
const WINDOW_MARGIN: usize = 24;
/// The two windows that a test build opens at the start overlap, and are at
/// least this many pixels apart in both directions, so that both title bars
/// show.
const OVERLAP_STEP: usize = 2 * WINDOW_MARGIN;
/// How long the desktop may take to put its first picture on the screen.
const DESKTOP_START_TIMEOUT_MS: u64 = 3000;
/// The folder the file explorer of a test build shows at the start.
const FIRST_FOLDER: &str = "/Home";

/// What is open when the desktop shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AtStart {
    /// Nothing: the user opens what they want, from the Menu or an icon.
    Nothing,
    /// The Command Prompt that the kernel carries. Without a volume there
    /// is no file to start a program from, and no other way to look around.
    CarriedPrompt,
    /// A File Explorer and a Command Prompt, as up to DuffOS 0.4: only in a
    /// test build with the feature `start-windows`, for the scenarios that
    /// were written while the system started that way.
    TwoWindows,
}

impl AtStart {
    /// What this kernel opens.
    fn choose() -> AtStart {
        if cfg!(feature = "start-windows") {
            AtStart::TwoWindows
        } else if fs::is_mounted() {
            AtStart::Nothing
        } else {
            AtStart::CarriedPrompt
        }
    }
}

/// How many windows are open, in words for the log.
fn windows_in_words(windows: usize) -> String {
    match windows {
        0 => String::from("no window is open"),
        1 => String::from("1 window"),
        more => format!("{more} windows"),
    }
}

/// Starts the desktop with its taskbar. No program is open when it shows,
/// unless there is no volume (then the Command Prompt that the kernel
/// carries is) or this is a test build that opens two. Returns the task of
/// the desktop, if it runs.
fn start_desktop() -> Option<TaskId> {
    let Some(fb) = framebuffer::info() else {
        log_fail!("Desktop — there is no framebuffer to draw on");
        return None;
    };
    let Some(desktop) = Desktop::new(fb) else {
        log_fail!(
            "Desktop — not enough memory for a copy of the screen ({} KiB)",
            fb.width * fb.height * 4 / 1024
        );
        return None;
    };
    let pictures = icons::init();
    log_ok!(
        "Drew the icons of the desktop ({pictures} pictures of {} and {} pixels)",
        icons::SMALL,
        icons::LARGE
    );
    log_ok!("Started clipboard (empty)");
    // What the programs are called is in their files, and which programs
    // there are is in the registry.
    apps::refresh();
    let listed = apps::listed();
    let names: Vec<&str> = listed.iter().map(|listed| listed.program.title()).collect();
    log_ok!(
        "Started program manager ({}; up to {} windows)",
        names.join(", "),
        apps::MAX_WINDOWS
    );

    // Where the windows go that the start opens, if it opens any: the file
    // explorer in the top-left corner of the screen and the command prompt
    // in the bottom-right one, both small enough to leave a step between
    // them, so that the title bar of the window behind shows.
    let (work_width, work_height) = desktop::work_area(fb.width, fb.height);
    let (frame_width, frame_height) = desktop::frame_size(0, 0);
    // The largest client area a window can have.
    let room = (
        work_width.saturating_sub(2 * WINDOW_MARGIN + frame_width + OVERLAP_STEP),
        work_height.saturating_sub(2 * WINDOW_MARGIN + frame_height + OVERLAP_STEP),
    );
    let (columns, rows) = duffos_gfx::grid::grid_size(room.0, room.1);
    let (columns, rows) = (columns.min(apps::PROMPT_COLUMNS), rows.min(apps::PROMPT_ROWS));
    let prompt_size = duffos_gfx::grid::client_size(columns, rows);
    let prompt_frame = desktop::frame_size(prompt_size.0, prompt_size.1);
    let prompt_at = (
        work_width.saturating_sub(WINDOW_MARGIN + prompt_frame.0) as i32,
        work_height.saturating_sub(WINDOW_MARGIN + prompt_frame.1) as i32,
    );
    let explorer_at = (WINDOW_MARGIN as i32, WINDOW_MARGIN as i32);

    // The File Explorer has the size it asks for, as far as there is room.
    let explorer_place = Place {
        size: None,
        at: Some(explorer_at),
        room: Some(room),
    };
    let prompt_place = Place {
        size: Some(prompt_size),
        at: Some(prompt_at),
        room: None,
    };
    // A program that cannot be started has said so in the log.
    let at_start = AtStart::choose();
    match at_start {
        AtStart::Nothing => {
            log_info!("No program is opened at the start; the Menu and the icons of the desktop open them");
        }
        AtStart::CarriedPrompt => {
            log_info!(
                "There is no volume to start a program from; the Command Prompt that the kernel carries is opened"
            );
        }
        AtStart::TwoWindows => {
            log_info!(
                "This is a test build that opens a File Explorer and a Command Prompt at the start (feature start-windows)"
            );
            let _ = apps::launch_own_at(programs::EXPLORER, Some(String::from(FIRST_FOLDER)), explorer_place);
        }
    }
    // The window that is added last is in front and has the keyboard: the
    // command prompt, so that typing works from the start.
    if at_start != AtStart::Nothing && apps::launch_own_at(programs::PROMPT, None, prompt_place).is_ok() {
        log_info!("The command prompt shows {columns}x{rows} characters");
    }

    // The log must be off the screen before the desktop draws on it. From
    // here on the log goes to the serial port and to `dmesg` only.
    console::release_screen();
    match task::spawn("desktop", move || desktop.run()) {
        Ok(task) => {
            let deadline = Deadline::after_ms(DESKTOP_START_TIMEOUT_MS);
            while !desktop::is_showing() && !deadline.expired() {
                task::sleep_ms(time::MS_PER_TICK);
            }
            if desktop::is_showing() {
                let windows = desktop::window_count();
                let in_words = windows_in_words(windows);
                if windows == 0 {
                    log_ok!("Started window manager ({in_words}; {work_width}x{work_height} pixels for windows)");
                } else {
                    log_ok!("Started window manager ({in_words} on {work_width}x{work_height} pixels)");
                }
                let buttons = desktop::task_button_count();
                let current = settings::get();
                let buttons_in_words = if windows == 0 {
                    String::from("no button for a window yet")
                } else {
                    format!(
                        "{buttons} {} for {in_words}",
                        if buttons == 1 { "button" } else { "buttons" }
                    )
                };
                log_ok!(
                    "Started taskbar (list of programs, {buttons_in_words}, {}, sign of the network, clock)",
                    if current.group_windows {
                        "one button for all windows of a program"
                    } else {
                        "one button for each window"
                    }
                );
                // The icons on the background are the work of a program of
                // the system, the Desktop. It is a file on the volume like
                // the others; what goes wrong with it is in the log.
                if fs::is_mounted() {
                    apps::start_backdrop();
                } else {
                    log_info!("There is no volume to start the Desktop from; the desktop has no icons");
                }
                if !current.desktop_icons {
                    log_info!("The icons of the desktop are switched off in Settings");
                }
                log_ok!("Started desktop ({}x{}, {in_words})", fb.width, fb.height);
            } else {
                log_fail!("Desktop — nothing was drawn within {DESKTOP_START_TIMEOUT_MS} ms");
            }
            Some(task)
        }
        Err(error) => {
            console::take_screen();
            log_fail!("Desktop — {error}");
            None
        }
    }
}
