//! The start of what the firmware says about the board with programs: the tables
//! DSDT and SSDT are read, and the devices they describe are got ready
//! ([`start_acpi`]). Once the settings are there, the battery and what else a laptop has is
//! looked for ([`find_devices`]). And at the end, when there is somebody to do something
//! about it, the system listens to what the firmware has to tell ([`start_events`]).
//!
//! Nothing here can end the start. What fails is in the log, and whoever would have
//! asked the tables does what the kernel did before it could.

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use duffos_aml::Started;
use duffos_kcore::acpi_events::{PM1_POWER_BUTTON, PM1_SLEEP_BUTTON, pm1_buttons, pm1_number};

use crate::acpi::devices::{self, Devices};
use crate::acpi::ec::Found;
use crate::acpi::events::{self, Registers};
use crate::acpi::{self, interpreter, task};
use crate::irq::Mode;
use crate::klog::{log_info, log_ok, log_warn};
use crate::{power, time};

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

    // Before the first method runs. Until then the firmware may still look after the board
    // by itself, and ask the embedded controller things while the methods do.
    if let Some(fadt) = acpi.fadt.as_ref().filter(|fadt| !fadt.hardware_reduced)
        && let Err(reason) = power::enable_acpi_mode(fadt)
    {
        log_warn!("Devices of the firmware — {reason}; it may get in their way");
    }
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
    log_faults(started);
    log_ok!(
        "Started the devices of the firmware ({} {}, {} {}; interrupts go to the I/O APIC; {} ms)",
        started.initialized,
        if started.initialized == 1 { "_INI method" } else { "_INI methods" },
        started.told,
        if started.told == 1 { "_REG method" } else { "_REG methods" },
        elapsed_ms()
    );
    if let Some(Found { path, place, told }) = &ready.controller {
        match place {
            Ok(place) => log_ok!("Started embedded controller driver ({path}, {place})"),
            Err(why) => log_warn!("Embedded controller {path} — {why}; what depends on it (battery, lid) is not used"),
        }
        log_faults(told);
    }
}

/// What went wrong while devices were got ready.
fn log_faults(started: &Started) {
    for error in &started.faults {
        log_warn!("Devices of the firmware — {error}");
    }
    if started.more_faults > 0 {
        log_warn!("Devices of the firmware — {} more of them failed in some way", started.more_faults);
    }
}

/// Finds the battery, the plug, the lid, what tells the temperature, and the brightness of
/// the screen, and what the user works the computer with on I2C buses. After the registry, which
/// says how bright it is to be, and before the desktop, which has a sign for the battery.
pub fn find_devices() -> Devices {
    devices::find()
}

/// Listens to the events of the firmware: the power button, and whatever its tables have
/// a method for. After the desktop: what comes of a press is for its programs to
/// answer, and memory that is short is better spent on it. A press before that is
/// forgotten, as is the one that has switched the computer on.
///
/// The task behind it looks after the `devices` as well. Where there is nothing to listen
/// to, it does that alone.
pub fn start_events(mut devices: Devices) {
    devices.look_again();
    let Some(devices) = listen(devices) else { return };
    if devices.need_looking_after()
        && let Err(error) = events::listen_to_none(move |interrupts| task::run(interrupts, task::Methods::default(), devices))
    {
        log_warn!("The battery and the temperatures — {error}; what is shown of them is what they were at the start");
    }
}

/// Starts the task for the events. Gives the devices back if there is none to listen to, or
/// if it cannot be done.
fn listen(mut devices: Devices) -> Option<Devices> {
    let Some(fadt) = acpi::get().and_then(|acpi| acpi.fadt.as_ref()) else {
        log_info!("ACPI events: the firmware says of none; the power button is not listened to");
        return Some(devices);
    };
    let Some(registers) = Registers::find(fadt) else {
        log_info!("ACPI events: this computer has no registers for them; the power button is not listened to");
        return Some(devices);
    };
    if let Err(reason) = power::enable_acpi_mode(fadt) {
        log_warn!("ACPI events — {reason}; the power button is not listened to");
        return Some(devices);
    }
    let mut methods = task::methods();
    let buttons = pm1_buttons(fadt);
    let of_its_own = [PM1_POWER_BUTTON, PM1_SLEEP_BUTTON].into_iter().filter(|button| buttons & button != 0).map(pm1_number);
    let with_method = methods.listened.keys().chain(&methods.controller).copied();
    let listened = events::prepare(registers, of_its_own.chain(with_method));
    if listened.is_empty() {
        events::stop();
        log_info!("ACPI events: this computer has neither a button that is one of them nor a method for any");
        return Some(devices);
    }
    methods.listened.retain(|number, _| listened.contains(number));
    methods.controller = methods.controller.filter(|number| listened.contains(number));

    let has = |button| listened.contains(&pm1_number(button));
    let shown_buttons = match (has(PM1_POWER_BUTTON), has(PM1_SLEEP_BUTTON)) {
        (true, true) => "the power button and the sleep button",
        (true, false) => "the power button",
        (false, true) => "the sleep button",
        (false, false) => "no button that is one of them",
    };
    let count = methods.listened.len();
    let mut shown_methods = match count {
        1 => String::from("1 event of the firmware has a method"),
        _ => format!("{count} events of the firmware have a method"),
    };
    if methods.waking > 0 {
        let _ = write!(shown_methods, ", {} more only wake the computer", methods.waking);
    }
    // The embedded controller has methods of its own, and the button may be behind one.
    let (button, has_methods) = (has(PM1_POWER_BUTTON), count > 0 || methods.controller.is_some());
    let work = move |interrupts| {
        devices.listened(button, has_methods);
        task::run(interrupts, methods, devices);
    };
    let number = fadt.sci_interrupt;
    match events::listen(number, &listened, work) {
        Err(error) => log_warn!("ACPI events — {error}; the power button is not listened to"),
        Ok(Ok(Mode::Line(line))) => {
            log_ok!("Started ACPI events (interrupt {number} on interrupt line {line}; {shown_buttons}; {shown_methods})");
        }
        Ok(mode) => {
            if let Err(error) = mode {
                log_warn!("ACPI events — interrupt {number}: {error}");
            }
            log_ok!("Started ACPI events (no interrupt, they are looked at twice a second; {shown_buttons}; {shown_methods})");
        }
    }
    None
}
