//! The start of the processor and of the board it sits on: its tables and
//! exceptions, the ACPI tables, the interrupt controllers, the timer and the
//! clock, the scheduler, and what is on the PCI bus.

use alloc::string::String;
use core::fmt::Write;
use core::sync::atomic::Ordering;

use duffos_kcore::acpi::{AddressSpace, GenericAddress};
use duffos_kcore::speculation::{Measures, Remedy};
use duffos_registry::system::PROCESSORS;

use super::{Handoff, boot_halt};
use crate::arch::{apic, cpu, cpuinfo, gdt, interrupts, ioapic, percpu, pic, smp, speculation};
use crate::boot::{self, RsdpLocation};
use crate::drivers::{pci, rtc};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::tlb;
use crate::util::FixedString;
use crate::{acpi, irq, klog, sync, task, time};

/// Identifies the CPU and gives it the kernel's own descriptor tables and
/// exception handlers.
pub fn set_up_cpu() {
    let info = cpuinfo::detect();
    log_ok!(
        "Identified CPU ({}, family {} model {} stepping {})",
        info.vendor,
        info.family,
        info.model,
        info.stepping
    );
    log_info!("CPU model: {}", info.brand);
    let mut features = FixedString::<320>::new();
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
    match percpu::index() {
        0 => log_ok!(
            "Set up the record of processor 0 (the task register says which processor it is; room for {})",
            percpu::MAX_CPUS
        ),
        other => {
            log_fail!("Record of the processor — the first processor takes itself for number {other}");
            boot_halt("knowing which processor it runs on");
        }
    }
    sync::start_watch();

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
pub fn set_up_platform(handoff: &Handoff) {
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
    let seen = time::wait_for_interrupts(wanted, timeout_ms);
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
pub fn start_scheduler() {
    if let Err(error) = task::init() {
        log_fail!("Scheduler — {error}");
        boot_halt("a scheduler");
    }
    log_ok!(
        "Started scheduler ({} levels, {} ms time slice, up to {} tasks)",
        task::Level::ALL.len(),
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
    match sync::self_test() {
        Ok(()) => log_ok!("Verified locks (each knows its holder; a task waits for a mutex that another one holds)"),
        Err(error) => {
            log_fail!("Locks — {error}");
            boot_halt("working locks");
        }
    }
    match task::self_test_levels() {
        Ok(()) => log_ok!(
            "Verified levels (a task that is woken goes before those of lower ones, and lends its own to whom it waits for; the lowest has its turn)"
        ),
        Err(error) => {
            log_fail!("Levels of tasks — {error}");
            boot_halt("a scheduler that keeps to the levels");
        }
    }
    match klog::self_test() {
        Ok(()) => log_ok!("Verified the log (a task that writes a line waits for nobody; whoever shows lines shows that one too)"),
        Err(error) => {
            log_fail!("Log — {error}");
            boot_halt("a log that shows every line");
        }
    }
    tlb::init();
    match tlb::self_test() {
        Ok(()) => log_ok!("Verified interrupts between processors (this one asked itself to forget 2 pages that had changed)"),
        Err(error) => {
            log_fail!("Interrupts between processors — {error}");
            boot_halt("processors that forget pages which were taken away");
        }
    }
    match irq::self_test() {
        Ok(()) => log_ok!(
            "Verified interrupts of devices (one for two of them reached both, and a task that waited for it went on; {} vectors)",
            irq::VECTORS.len()
        ),
        Err(error) => {
            log_fail!("Interrupts of devices — {error}");
            boot_halt("interrupts of devices");
        }
    }
    if let Some((locks, pairs)) = sync::watched() {
        log_info!("This build watches the order in which locks are taken ({locks} known so far, {pairs} pairs of them in order)");
    }
}

/// Starts the processors besides the one that has done everything so far, and has
/// all of them show that they work together.
pub fn start_further_processors(handoff: &Handoff) {
    let Some(madt) = acpi::get().and_then(|acpi| acpi.madt.as_ref()) else {
        // The log has said that the table is not there.
        return;
    };
    let present = madt.enabled_cpus;
    if present <= 1 {
        return;
    }
    if boot::safe_mode() {
        log_info!("Further processors: not started (safe mode); {present} present");
        return;
    }
    let most = match handoff.stored.settings.processors {
        0 => usize::MAX,
        allowed => allowed as usize,
    };
    if most < present {
        log_info!("{present} processors present; the registry ({PROCESSORS}) allows {most}");
    } else if present > percpu::MAX_CPUS {
        log_info!("{present} processors present; DuffOS runs on {} at most", percpu::MAX_CPUS);
    }
    for id in smp::find(madt.cpus(), most) {
        log_warn!("Processor with APIC ID {id} — the interrupt controllers are in a mode that does not reach it; DuffOS runs without it");
    }

    let began = time::stamp();
    let outcomes = match smp::start_all() {
        Ok(outcomes) => outcomes,
        Err(error) => {
            log_warn!("Further processors — {error}; DuffOS runs on one");
            return;
        }
    };
    let elapsed_ms = time::microseconds(time::stamp().saturating_sub(began)) / 1000;
    for outcome in &outcomes {
        if let Err(trouble) = outcome.result {
            log_warn!("Processor with APIC ID {} — {trouble}; DuffOS runs without it", outcome.apic_id);
        }
    }
    let started = percpu::running_count() - 1;
    if started == 0 {
        return;
    }
    let mut ids = String::new();
    for (_, cpu) in percpu::running() {
        let _ = write!(ids, "{}{}", if ids.is_empty() { "" } else { ", " }, cpu.apic_id.load(Ordering::Relaxed));
    }
    log_ok!(
        "Started {started} further {} ({} in use, APIC IDs {ids}; {elapsed_ms} ms)",
        if started == 1 { "processor" } else { "processors" },
        started + 1
    );
    for outcome in &outcomes {
        if let Ok(ahead) = outcome.result
            && ahead != 0
        {
            log_warn!(
                "Time-stamp counters — processor {} is {} us {}; times measured on it are corrected",
                outcome.cpu,
                time::microseconds(ahead.unsigned_abs()),
                if ahead > 0 { "ahead" } else { "behind" }
            );
        }
    }
    match speculation::others_have_started() {
        Remedy::NotNeeded => {}
        Remedy::Offered => {
            log_ok!("Kept the threads of each core apart (STIBP: neither guesses by what the other one has done)");
        }
        Remedy::Missing => log_info!("Left open to speculation: {}", Measures::THREADS),
    }
    match smp::self_test() {
        Ok(additions) => log_ok!(
            "Verified the processors (a task on each, {additions} locked additions each, a changed page seen by all)"
        ),
        Err(error) => {
            log_fail!("Processors — {error}");
            boot_halt("processors that work together");
        }
    }
}

/// Finds the devices on the PCI bus.
pub fn enumerate_pci() {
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
