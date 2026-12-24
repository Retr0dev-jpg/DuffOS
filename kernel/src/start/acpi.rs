//! The start of what the firmware says about the board with programs: the tables
//! DSDT and SSDT are read, and the devices they describe are got ready.
//!
//! Nothing here can end the start. What fails is in the log, and whoever would have
//! asked the tables does what the kernel did before it could.

use alloc::string::String;
use core::fmt::Write;

use crate::acpi::{self, interpreter};
use crate::klog::{log_info, log_ok, log_warn};
use crate::time;

/// Reads the tables and starts the devices. After the PCI devices were found, which the
/// tables read and write, and before anybody asks for the interrupt of one.
pub fn start_acpi() {
    if let Some(reason) = acpi::why_left_out() {
        log_info!("The programs in the tables of the firmware are not run: {reason}");
        return;
    }
    let Some((acpi, dsdt)) = acpi::get().and_then(|acpi| Some((acpi, acpi.dsdt.as_ref()?))) else {
        log_warn!("ACPI namespace — there is no DSDT; what only the firmware knows about the board stays unknown");
        return;
    };

    let began = time::stamp();
    let elapsed_ms = || time::microseconds(time::stamp().saturating_sub(began)) / 1000;
    let Some(namespace) = interpreter::load(acpi, dsdt) else {
        log_warn!("ACPI namespace — the kernel does not know all of its memory or has none left; the tables are not run");
        return;
    };
    let mut whole = 0;
    for (name, loaded) in &namespace.tables {
        match loaded {
            Ok(loaded) => {
                whole += 1;
                if let Some(first) = loaded.faults.first() {
                    let others = loaded.faults.len() as u32 - 1 + loaded.more_faults;
                    let mut and = String::new();
                    if others > 0 {
                        let _ = write!(and, " and {others} more {}", if others == 1 { "fault" } else { "faults" });
                    }
                    log_warn!("ACPI table {name} — {first}{and}; {} of its objects are kept", loaded.objects);
                }
            }
            Err(error) => log_warn!("ACPI table {name} — {error}; it is left out"),
        }
    }
    let further = namespace.tables.len() - 1;
    let mut tables = String::from("DSDT");
    if further > 0 {
        let _ = write!(tables, " and {further} {}", if further == 1 { "SSDT" } else { "SSDTs" });
    }
    if whole == 0 {
        return;
    }
    log_ok!(
        "Loaded the ACPI namespace ({tables}: {} objects, {} devices; {} KiB, {} ms)",
        namespace.objects,
        namespace.devices,
        namespace.bytes.div_ceil(1024),
        elapsed_ms()
    );

    let began = time::stamp();
    let elapsed_ms = || time::microseconds(time::stamp().saturating_sub(began)) / 1000;
    let Some(ready) = interpreter::start_devices() else {
        log_warn!("Devices of the firmware — there was no answer; they stay as the firmware left them");
        return;
    };
    if let Some(error) = &ready.not_told {
        log_warn!("Devices of the firmware — it does not take that interrupts go to the I/O APIC: {error}");
    }
    let started = &ready.started;
    for error in &started.faults {
        log_warn!("Devices of the firmware — {error}");
    }
    if started.more_faults > 0 {
        log_warn!("Devices of the firmware — {} more of them failed in some way", started.more_faults);
    }
    log_ok!(
        "Started the devices of the firmware ({} {}, {} {}; interrupts go to the I/O APIC; {} ms)",
        started.initialized,
        if started.initialized == 1 { "_INI method" } else { "_INI methods" },
        started.told,
        if started.told == 1 { "_REG method" } else { "_REG methods" },
        elapsed_ms()
    );
}
