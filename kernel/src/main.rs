//! DuffOS kernel.
//!
//! The kernel is a single UEFI application. The firmware loads it as
//! `\EFI\BOOT\BOOTX64.EFI`; `efi_main` runs the whole boot sequence, logging
//! every step, and ends by starting the desktop. The phases of the sequence
//! are listed here; what each of them does is in `start/`.

#![no_std]
#![no_main]
#![deny(unsafe_op_in_unsafe_fn)]

extern crate alloc;

mod acpi;
mod apps;
mod arch;
mod audio;
mod bluetooth;
mod boot;
mod bootfile;
mod clipboard;
mod crash;
mod disklock;
mod display;
mod drivers;
mod economy;
mod esp;
mod firmware;
mod first_start;
mod fs;
mod gui;
mod input;
mod installer;
mod irq;
mod klog;
mod lang;
mod logfile;
mod mm;
mod net;
mod next_start;
mod panic;
mod password;
mod power;
mod proof;
mod random;
mod registry;
mod rights;
mod room;
mod settings;
mod start;
mod sync;
mod task;
mod time;
mod touchpad;
mod user;
mod users;
mod util;
mod versions;
mod volumes;

use crate::drivers::{serial, usb};
use crate::klog::log_warn;
use crate::logfile::LogFile;
use crate::task::TaskId;

/// Kernel version, taken from the crate manifest.
#[cfg(not(feature = "next-version"))]
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Test builds only: a version that comes after it, for an update.
#[cfg(feature = "next-version")]
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), ".1");

#[uefi::entry]
fn efi_main() -> uefi::Status {
    kernel_main()
}

/// The boot sequence: its phases, in their order. Each step of a phase logs
/// its real outcome once it has finished.
fn kernel_main() -> ! {
    #[cfg(feature = "fails-at-start")]
    start::failure::fail_before_the_first_line();
    let handoff = start::firmware::take_over_from_firmware();
    #[cfg(feature = "fails-at-start")]
    start::failure::fail_early();
    start::processor::set_up_cpu();
    start::memory::set_up_memory(&handoff);
    start::firmware::report_origin(&handoff);
    start::processor::set_up_platform(&handoff);
    // The timer interrupts from here on, and brings a new version that hangs to its end.
    proof::begin();
    start::processor::start_scheduler();
    // Before the first program, and before anything that needs a number
    // nobody can guess.
    random::start();
    start::user::start_user_space();
    // After everything that is tested alone, and before anything that takes
    // long.
    start::processor::start_further_processors(&handoff);
    start::processor::enumerate_pci();
    // Before the first question that may come, that for the password of the disk.
    start::screen::start_screen(&handoff);
    start::acpi::start_acpi();
    usb::start();
    #[cfg(feature = "fails-at-start")]
    start::failure::fail_before_the_volume();
    start::storage::start_storage_driver(handoff.live_image);
    let mut log_file = start::storage::mount_root_file_system(&handoff.stored.settings);
    if handoff.live_image.is_none() {
        // What is written to a live medium is gone at the next start.
        random::load_seed();
    }
    // After the log on the disk and the place for the report of a panic, so that what
    // is wrong with a new version can be read when it has been left again.
    proof::start();
    versions::start();
    // With its programs in their place, which the version before has to take out again.
    #[cfg(feature = "fails-at-start")]
    start::failure::fail_before_the_desktop();
    firmware::start();
    let is_known = registry::load(handoff.stored.settings.layout);
    bootfile::start(&handoff, is_known);
    next_start::start(&handoff);
    if !users::has_accounts() {
        installer::recover();
    }
    start::swap::start_swap();
    // After the registry, which holds the settings of the network; before
    // the desktop, which shows how the network stands.
    net::start();
    audio::start();
    let mut power_devices = start::acpi::find_devices();
    // First who uses the computer: his are the colours, and the language. That is known before
    // anything is made that has words in it, and before the USB task, which tells the user of a
    // stick that is plugged in from then on.
    let question = users::session::begin();
    lang::start();
    // An adapter may have been found when the disk asked for its password.
    bluetooth::start();
    start::desktop::start_input(core::mem::take(&mut power_devices.inputs));
    let desktop_task = start::desktop::start_desktop(question);
    start::memory::start_keeper();
    if desktop_task.is_none() {
        // A clean shutdown is asked for on the desktop. Without one only the
        // button of the computer is left for that, and the log says so instead of
        // leaving the reader to wonder why nothing more happens.
        log_warn!("Desktop — not available; the computer has to be switched off or reset by hand");
    }
    start::acpi::start_events(power_devices);
    economy::start();
    serial::flush();
    look_after_the_system(desktop_task, &mut log_file)
}

/// What this task does once the boot sequence is over: it cleans up after
/// the programs that end, looks after the root volume, writes the log to it,
/// and waits for somebody to ask for the system to be shut down.
fn look_after_the_system(desktop_task: Option<TaskId>, log_file: &mut Option<LogFile>) -> ! {
    loop {
        #[cfg(feature = "fails-at-start")]
        start::failure::fail_behind_the_desktop();
        apps::reap();
        user::reap();
        gui::desktop::guard::reap();
        users::session::serve();
        // The registry may name other programs for the Menu than before.
        let programs = apps::refresh();
        gui::fonts::read_wanted();
        lang::refresh();
        gui::desktop::keep_answer();
        economy::look();
        settings::keep_layout();
        let sound = settings::keep_sound(false);
        // A program that the user wants ended and that does not end by
        // itself is ended by force after a while.
        let ending = apps::end_overdue();
        // Before a shutdown that was asked for: it has to be known that the desktop came.
        let proof = proof::tick();
        let start_settings = bootfile::tick();
        let clocks = net::zone::tick();
        let numbers = random::tick();
        if let Some(action) = power::requested() {
            // Only comes back if the user called the shutdown off.
            power::shut_down(action, desktop_task, log_file);
        }
        // What was changed goes to the medium soon, whoever changed it.
        let volume = fs::tick();
        let log = log_file.as_mut().and_then(LogFile::tick);
        let firmware = firmware::tick();
        let ending = ending.then_some(apps::END_POLL_MS);
        let next = [programs, ending, sound, volume, log, firmware, proof, start_settings, clocks, numbers].into_iter().flatten().min();
        match next {
            Some(milliseconds) => task::wait_timeout(milliseconds),
            None => task::wait(),
        }
    }
}
