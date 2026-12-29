//! The part of the start in which the firmware still runs: what only it can
//! say or do, up to the moment it is left behind.

use core::fmt::Write;

use duffos_boot::options::Options;
use duffos_fs::disk::Place;
use duffos_kcore::display::{Reason, Size};

use super::{Handoff, boot_halt};
use crate::boot::{self, choices, origin, LiveImageError, ScreenInfo, StartCopy, StoredScreen};
use crate::drivers::{framebuffer, serial};
use crate::gui::console;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::util::{FixedString, Mib};
use crate::{VERSION, display, mm, proof, random};

/// Collects everything that only UEFI boot services can provide, then leaves
/// the firmware behind.
pub fn take_over_from_firmware() -> Handoff {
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
    let (mut said, unread) = origin::ask();
    proof::prepare(said.load_options());
    log_info!("Secure Boot is {}", said.secure_boot);
    if let Some(status) = unread {
        log_warn!("Options of this start — the firmware cannot read {} ({status:?})", origin::OPTIONS_NAME);
    }

    // The size of the screen can only be asked for now, so the firmware has
    // to read what the user chose: the kernel has no file system yet.
    let stored = boot::stored_settings();
    match stored.copy {
        StartCopy::Read(_) | StartCopy::Missing => {}
        StartCopy::Unusable(error) => {
            log_warn!("Settings for the start — {} is not used: {error}", boot::SETTINGS_NAME);
        }
        StartCopy::Unreadable(status) => {
            log_warn!("Settings for the start — the firmware cannot read {} ({status:?})", boot::SETTINGS_NAME);
        }
    }
    let chosen = match stored.screen {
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
    // Before the size of the screen, which is another one in safe mode.
    choices::ask(&mut said, stored.settings.language);
    boot::settle(said.wish);
    if said.wish.safe {
        log_info!("This start is one in safe mode: only what is needed to put something right");
    }
    if said.wish.recovery {
        log_info!("This start is one for recovery: Recovery is started in place of the icons on the desktop");
    }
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

    // The firmware can have a generator of random numbers of its own, for one
    // from the chip that holds the keys of the computer.
    if let Some(numbers) = boot::random_numbers() {
        random::add_from_firmware(&numbers);
    }

    // A live medium (the ISO) is one DuffOS has no driver for, but the
    // firmware can read it for as long as boot services run.
    let live_image = match boot::load_live_image() {
        Ok(Some(image)) => {
            log_ok!(
                "Loaded live image from the boot volume ({}, {}; {} pieces of {} KiB are in memory, the rest is empty)",
                boot::LIVE_IMAGE_NAME,
                Mib(image.bytes),
                image.loaded_chunks,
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
        said,
        live_image,
        memory_map,
        stored,
    }
}

/// Finds out what the kernel was started from and what it was told to do, from
/// what the firmware has said. That takes a heap, which is why it comes later
/// than the rest.
pub fn report_origin(handoff: &Handoff) {
    let Some(start) = origin::understand(&handoff.said) else {
        return;
    };
    log_info!("Started from {}", start.origin);
    if start.origin.place == Place::Unknown && !handoff.said.path().is_empty() {
        // Whoever reads this can tell what kind of a disk it is, and which
        // driver is missing.
        let mut path = FixedString::<256>::new();
        for byte in handoff.said.path() {
            let _ = write!(path, "{byte:02x}");
        }
        log_info!("The firmware describes it as \"{path}\"");
    }
    if start.options != Options::default() {
        log_info!(
            "Options of this start: {} (from {})",
            start.options.text(),
            start.said_by
        );
    }
    if let Some(refused) = &start.options.refused {
        log_warn!("DuffOS {refused} did not get to the desktop; the computer went back to {VERSION}");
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
    if let Some(chosen) = chosen
        && boot::safe_mode()
    {
        log_info!("The screen size chosen in Settings ({chosen}) is not used (safe mode)");
    }
    match reason {
        Some(Reason::Default) if boot::safe_mode() && !cfg!(feature = "small-screen") => {
            log_info!("Screen size {current}: the largest size offered up to {} (safe mode)", boot::SAFE_LIMIT)
        }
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
