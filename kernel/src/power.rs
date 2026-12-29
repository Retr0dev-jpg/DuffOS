//! Shutting the system down: turning the computer off or restarting it.
//!
//! A program asks for it with [`request`], and so does the power button of the
//! computer ([`crate::acpi::task`]). The kernel's own task, which has
//! nothing else to do once the boot sequence is over, waits for that in
//! [`wait_for_request`] and then runs [`shut_down`]. That undoes the boot
//! sequence step by step, logging every step like the boot sequence does,
//! and finally tells the hardware to power off or to reset.
//!
//! Powering off is done through ACPI (sleep state S5) and restarting through
//! the reset register that ACPI describes. Both have fallbacks for machines
//! where that does not work; each attempt is logged before it is made,
//! because a successful one leaves nobody to log it afterwards.

use alloc::string::String;
use core::fmt::Write;
use core::sync::atomic::{AtomicU8, Ordering};

use duffos_fs::FsError;
use duffos_fs::block::BlockError;
use duffos_kcore::acpi::{Fadt, GenericAddress, SleepType};

use crate::acpi::{self, ec, events, interpreter, registers};
use crate::apps::Purpose;
use crate::arch::{apic, cpu, interrupts, ioapic, percpu, port, smp};
use crate::drivers::{disk, i2c, ps2, screen, serial, usb};
use crate::clipboard::{self, Content};
use crate::gui::{console, desktop};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::logfile::LogFile;
use crate::mm::{keeper, swap, tlb};
use crate::task::{self, TaskId};
use crate::time::{self, Deadline};
use crate::{
    apps, bootfile, crash, disklock, economy, firmware, fs, input, irq, klog, next_start, proof, registry, sync, user, volumes,
};

/// How long the desktop may take to end.
const DESKTOP_STOP_TIMEOUT_MS: u64 = 3_000;
/// How long the shutdown waits for a file system or disk request that is
/// still under way.
const BUSY_TIMEOUT_MS: u64 = 5_000;
/// How long the firmware may take to switch the machine to ACPI mode.
const ACPI_ENABLE_TIMEOUT_MS: u64 = 3_000;
/// How long the machine is given to turn itself off or to reset before the
/// attempt counts as failed.
const EFFECT_TIMEOUT_US: u64 = 2_000_000;

/// PM1 control register: the firmware has handed power management to the
/// operating system.
const PM1_SCI_ENABLE: u16 = 1 << 0;
/// PM1 control register: the three-bit field that selects the sleep state.
const PM1_SLEEP_TYPE_SHIFT: u16 = 10;
const PM1_SLEEP_TYPE_MASK: u16 = 0b111 << PM1_SLEEP_TYPE_SHIFT;
/// PM1 control register: enter the selected sleep state now.
const PM1_SLEEP_ENABLE: u16 = 1 << 13;

/// Test builds only: ways to reach the code that otherwise only runs on
/// machines where the usual way of powering off or restarting fails.
#[cfg(feature = "crash-test")]
pub mod test_hooks {
    use core::sync::atomic::{AtomicU8, Ordering};

    use super::PM1_SCI_ENABLE;
    use crate::acpi::{self, registers};
    use crate::klog::log_warn;

    /// How many ways of powering off or restarting are still to be passed
    /// over.
    static METHODS_TO_SKIP: AtomicU8 = AtomicU8::new(0);

    /// Makes the next shutdown pass over the first `count` ways of
    /// powering off or restarting, as if they did not exist.
    pub fn skip_methods(count: u8) {
        METHODS_TO_SKIP.store(count, Ordering::Relaxed);
    }

    /// Whether `method` is to be passed over; logs it if so.
    pub fn passed_over(method: &str) -> bool {
        let left = METHODS_TO_SKIP.load(Ordering::Relaxed);
        if left == 0 {
            return false;
        }
        METHODS_TO_SKIP.store(left - 1, Ordering::Relaxed);
        log_warn!("{method} — passed over for a test");
        true
    }

    /// Restarts the computer without a shutdown.
    pub fn cut() -> ! {
        super::reboot()
    }

    /// Puts the machine back into the state some firmware leaves it in:
    /// power management not handed over to the operating system. This
    /// works where the hardware lets the bit be written, as QEMU does.
    /// Returns whether it did.
    pub fn leave_acpi_mode() -> bool {
        let control = acpi::get()
            .and_then(|acpi| acpi.fadt.as_ref())
            .and_then(|fadt| fadt.pm1a_control.as_ref());
        let Some(control) = control else {
            return false;
        };
        let Some(value) = registers::read16(control) else {
            return false;
        };
        registers::write16(control, value & !PM1_SCI_ENABLE)
            && registers::read16(control).is_some_and(|value| value & PM1_SCI_ENABLE == 0)
    }
}

/// Whether a way of powering off or restarting is to be passed over. Never,
/// except in test builds.
#[cfg(feature = "crash-test")]
use test_hooks::passed_over;
#[cfg(not(feature = "crash-test"))]
fn passed_over(_method: &str) -> bool {
    false
}

/// What a shutdown ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Turn the computer off.
    PowerOff,
    /// Restart the computer.
    Reboot,
}

const REQUEST_NONE: u8 = 0;
const REQUEST_POWER_OFF: u8 = 1;
const REQUEST_REBOOT: u8 = 2;

/// The shutdown that was asked for, as one of the `REQUEST_` values.
static REQUEST: AtomicU8 = AtomicU8::new(REQUEST_NONE);
/// The one that cannot wait for anybody to be asked, in the same way.
static URGENT: AtomicU8 = AtomicU8::new(REQUEST_NONE);

impl Action {
    /// The value that stands for it in what was asked for.
    fn number(self) -> u8 {
        match self {
            Action::PowerOff => REQUEST_POWER_OFF,
            Action::Reboot => REQUEST_REBOOT,
        }
    }

    fn from_number(number: u8) -> Option<Self> {
        match number {
            REQUEST_POWER_OFF => Some(Action::PowerOff),
            REQUEST_REBOOT => Some(Action::Reboot),
            _ => None,
        }
    }
}

/// Asks for the system to be shut down. Only the first request counts;
/// returns whether this was the first one.
pub fn request(action: Action) -> bool {
    let first = REQUEST
        .compare_exchange(REQUEST_NONE, action.number(), Ordering::SeqCst, Ordering::SeqCst)
        .is_ok();
    task::wake_soon(TaskId::KERNEL);
    first
}

/// Asks for the system to be shut down without asking anybody about work that
/// is not saved: in a moment there is no power for it any more. A question that
/// is on the screen already is not waited for, and a computer that was to be
/// restarted is switched off if that is what cannot wait.
pub fn request_now(action: Action) {
    // In this order: whoever calls a shutdown off looks at the first again after
    // the second is gone.
    URGENT.store(action.number(), Ordering::SeqCst);
    request(action);
}

/// The shutdown that cannot wait, if there is one.
fn urgent() -> Option<Action> {
    Action::from_number(URGENT.load(Ordering::SeqCst))
}

/// Whether the computer is about to be switched off without a question, so that nobody else
/// waits for an answer either.
pub fn is_urgent() -> bool {
    urgent().is_some()
}

/// The shutdown that has been asked for, if any. The kernel's own task,
/// which [`request`] wakes, looks here.
pub fn requested() -> Option<Action> {
    Action::from_number(REQUEST.load(Ordering::Acquire))
}

/// Whether a shutdown has been asked for and not been called off.
pub fn is_requested() -> bool {
    requested().is_some()
}

fn log_request(action: Action) {
    log_info!(
        "{} requested; shutting down",
        match action {
            Action::PowerOff => "Power-off",
            Action::Reboot => "Restart",
        }
    );
}

/// Shuts the system down while it asks for the password of the disk, and turns the computer off
/// or restarts it. There is no volume yet, no program and no desktop: only what was started for
/// the question, and what was there before.
pub fn shut_down_at_the_lock(action: Action) -> ! {
    log_request(action);
    proof::stop_at_the_lock();
    stop_input();
    stop_storage(action);
    stop_usb();
    stop_processors();
    stop_interrupts();
    serial::flush();
    match action {
        Action::PowerOff => power_off(None),
        Action::Reboot => reboot(),
    }
}

/// Shuts the system down and turns the computer off or restarts it.
/// `desktop_task` is the task of the desktop, if it runs, and `log_file` the
/// log on the disk, if there is one.
///
/// Programs that hold unsaved work ask the user about it first. If the
/// user decides to go on working, the shutdown is called off and this
/// function returns; otherwise it does not. One that cannot wait
/// ([`request_now`]) asks nobody, and takes the place of the one that could.
pub fn shut_down(action: Action, desktop_task: Option<TaskId>, log_file: &mut Option<LogFile>) {
    log_request(action);
    if !apps::close_unsaved(Purpose::Shutdown, &|| urgent().is_some()) {
        REQUEST.store(REQUEST_NONE, Ordering::SeqCst);
        if urgent().is_none() {
            return;
        }
    }
    let action = match urgent() {
        None => action,
        Some(urgent) => {
            log_warn!("Shutdown — it cannot wait: nobody is asked about unsaved work any more");
            if urgent != action {
                log_info!("The computer is switched off and not restarted");
            }
            // It may just have been called off.
            REQUEST.store(urgent.number(), Ordering::SeqCst);
            urgent
        }
    };
    stop_programs(desktop_task);
    // No program has anything there any more, and the disk is still in use.
    stop_swap();
    // When no program uses the partition that the computer starts from any more.
    proof::stop();
    bootfile::stop();
    next_start::stop();
    // After the programs, whose sockets it closes; before the disks.
    crate::net::stop();
    crate::audio::stop();
    // While there is a volume to leave a seed on.
    crate::random::stop();
    crate::bluetooth::stop();
    stop_input();
    // The last lines the file gets: after it the volume goes.
    if let Some(log_file) = log_file.take() {
        log_file.stop(BUSY_TIMEOUT_MS);
    }
    stop_storage(action);
    stop_usb();
    stop_events();
    // Once nobody uses a device any more, and as long as tasks can wait for something.
    let sleep_type = match action {
        Action::PowerOff => prepare_firmware(),
        Action::Reboot => None,
    };
    stop_controller();
    stop_keeper();
    stop_processors();
    economy::log_stop();
    stop_interrupts();
    serial::flush();
    match action {
        Action::PowerOff => power_off(sleep_type),
        Action::Reboot => reboot(),
    }
}

/// Ends the programs and the desktop and gives the screen back to the log.
fn stop_programs(desktop_task: Option<TaskId>) {
    desktop::guard::withdraw_questions();
    apps::stop_all();
    let started = apps::started();
    log_ok!(
        "Stopped program manager ({started} {} started since boot)",
        if started == 1 { "program was" } else { "programs were" }
    );
    if user::is_available() {
        let (ended, left) = user::stop_all();
        let started = user::started();
        let spaces = user::address_spaces();
        // Not if one is left: nobody knows then which locks it has.
        let shared = if left == 0 { user::shared::left() } else { 0 };
        if left == 0 && spaces > 0 {
            log_fail!(
                "Stopping user space — every program has ended, but {spaces} of their address spaces are still there"
            );
        } else if shared > 0 {
            log_fail!("Stopping user space — every program has ended, but the code of {shared} of them is still there");
        } else if left == 0 {
            log_ok!(
                "Stopped user space ({started} {} started since boot, {ended} still ran and {})",
                if started == 1 { "program was" } else { "programs were" },
                if ended == 1 { "was ended" } else { "were ended" }
            );
            let (starts, kilobytes) = user::shared::saved();
            log_ok!(
                "Stopped sharing the code of programs ({starts} of them found {kilobytes} KiB of theirs in memory)"
            );
            match user::pipes() {
                (0, made) => log_ok!(
                    "Stopped pipes of programs ({made} {} made since boot)",
                    if made == 1 { "was" } else { "were" }
                ),
                (open, made) => {
                    log_fail!("Stopping pipes of programs — nobody has them any more, but {open} of {made} are still there")
                }
            }
        } else {
            log_fail!("Stopping user space — {left} of {ended} programs did not end; their memory stays as it is");
        }
    }
    match clipboard::take() {
        Content::Empty => log_ok!("Stopped clipboard (it was empty)"),
        Content::Text(text) => log_ok!("Stopped clipboard (it held {} characters of text)", text.chars().count()),
        Content::Files { paths, .. } => {
            log_ok!("Stopped clipboard (it held the names of {} files or folders)", paths.matches('\0').count());
        }
    }
    if let Some(desktop_task) = desktop_task {
        desktop::request_stop();
        if task::join(desktop_task, DESKTOP_STOP_TIMEOUT_MS) {
            let opened = desktop::windows_opened();
            desktop::guard::log_stop();
            desktop::log_stop();
            log_ok!("Stopped taskbar");
            log_ok!(
                "Stopped window manager ({opened} {} opened since boot)",
                if opened == 1 { "window was" } else { "windows were" }
            );
            log_ok!("Stopped desktop");
            crate::lang::stop();
            #[cfg(feature = "test-mirror")]
            crate::gui::timing::report();
        } else {
            log_fail!(
                "Stopping desktop — it is still busy after {} seconds",
                DESKTOP_STOP_TIMEOUT_MS / 1000
            );
        }
    }
    // Whoever was asked what to do with their work may have changed the layout of
    // the keyboard to type the name of a file, and may have made it softer.
    crate::settings::keep_layout();
    crate::settings::keep_sound(true);
    acpi::devices::keep_brightness();
    registry::stop();
    crate::users::stop();
    // From here on the log is on the screen again, including the lines
    // above, which the console takes from the log buffer.
    if console::take_screen() {
        log_ok!("Returned the screen to the system console");
    }
    screen::stop();
}

/// Stops the input subsystem and the keyboard and mouse drivers.
fn stop_input() {
    let dropped = input::stop();
    if dropped == 0 {
        log_ok!("Stopped input subsystem");
    } else {
        log_ok!("Stopped input subsystem ({dropped} events were lost to a full queue while it ran)");
    }
    let mut drivers = usb::stop_input();
    // A touchpad has the same driver on every bus.
    for (driver, count) in i2c::stop_input() {
        match drivers.iter_mut().find(|(known, _)| *known == driver) {
            Some((_, known)) => *known += count,
            None => drivers.push((driver, count)),
        }
    }
    for (driver, count) in drivers {
        match count {
            1 => log_ok!("Stopped {driver}"),
            _ => log_ok!("Stopped {driver} ({count} devices)"),
        }
    }
    i2c::stop();
    let Some(stopped) = ps2::stop() else {
        return;
    };
    if stopped.keyboard {
        log_ok!("Stopped PS/2 keyboard driver");
    }
    if stopped.mouse {
        log_ok!("Stopped PS/2 mouse driver");
    }
    if stopped.controller_quiet {
        log_ok!("Turned off the interrupts of the PS/2 controller");
    } else {
        log_warn!("PS/2 controller — it did not take its new configuration; its interrupt lines are masked instead");
    }
}

/// Closes the volumes, that of the system last, and stops the disks.
fn stop_storage(action: Action) {
    firmware::stop();
    volumes::stop();
    match fs::take_root(BUSY_TIMEOUT_MS) {
        Err(fs::StillInUse) => {
            log_fail!("Unmounting / — a program that did not stop is still using the file system");
        }
        Ok(None) => log_info!("No file system is mounted"),
        Ok(Some(mut root)) => {
            log_ok!("Stopped file system service");
            log_ok!(
                "Stopped background sync of / ({} {} since boot, {} of them marked it clean)",
                root.syncs,
                if root.syncs == 1 { "sync" } else { "syncs" },
                root.settles
            );
            // That a disk takes nothing can turn out after the volume was opened. Whoever wanted to
            // save something since then was told so.
            const PROTECTED: FsError = FsError::Disk(BlockError::WriteProtected);
            match root.volume.sync() {
                Ok(()) => log_ok!("Wrote cached file system data of / to its disk"),
                Err(PROTECTED) => {}
                Err(error) => log_fail!("Writing cached file system data of / — {error}"),
            }
            match root.volume.unmount() {
                Ok(()) if root.health().marked => {
                    log_warn!("Unmounted / — the volume stays marked for checking");
                }
                Ok(()) if root.health().read_only.is_some() => {
                    log_ok!("Unmounted / (nothing was changed on it)");
                }
                Ok(()) => log_ok!("Unmounted / (volume marked clean)"),
                Err(PROTECTED) => log_warn!("Unmounted /, whose disk is write-protected; what was changed last is not on it"),
                Err(error) => log_fail!("Unmounting / — {error}"),
            }
        }
    }

    crash::stop();
    disklock::log_stop();
    let power_off = action == Action::PowerOff;
    let mut disks = 0;
    let stopped = disk::stop_all(power_off, BUSY_TIMEOUT_MS, |number, name, failures, result| {
        disks += 1;
        match result {
            Ok(done) => log_ok!("Stopped disk {number} ({name}; {done})"),
            Err(error) => log_fail!("Stopping disk {number} ({name}) — {error}"),
        }
        if failures != 0 {
            log_warn!(
                "Disk {number} — {failures} of its requests failed while the system ran",
            );
        }
    });
    match (stopped, disks) {
        (false, _) => log_fail!("Stopping storage driver — a task that did not stop is still using a disk"),
        (true, 0) => log_info!("No disk is in use"),
        (true, _) => log_ok!("Stopped storage driver ({disks} {})", if disks == 1 { "disk" } else { "disks" }),
    }
}

/// Ends the USB task and stops the USB controllers. The disks on them were
/// stopped before.
fn stop_usb() {
    let stopped = usb::stop();
    match stopped.task {
        Some(true) => log_ok!("Stopped USB task"),
        Some(false) => log_fail!(
            "Stopping USB task — it is still busy after {} seconds",
            usb::TASK_STOP_TIMEOUT_MS / 1000
        ),
        None => {}
    }
    match stopped.hubs {
        0 => {}
        1 => log_ok!("Stopped USB hub driver"),
        count => log_ok!("Stopped USB hub driver ({count} devices)"),
    }
    for (location, result) in stopped.controllers {
        match result {
            Ok(()) => log_ok!("Stopped USB controller at {location}"),
            Err(error) => log_fail!("Stopping USB controller at {location} — {error}"),
        }
    }
}

/// Stops listening to the firmware, and looking after the battery. Late, so
/// that whoever presses the button once more while the system stops finds
/// that in the log.
fn stop_events() {
    let Some(events::Stopped { count, task_ended }) = events::stop() else {
        return;
    };
    match count {
        _ if !task_ended => log_warn!("Stopping ACPI events — a method of the firmware is still running; it is left alone"),
        Some(count) => log_ok!("Stopped ACPI events ({count} since boot)"),
        None => {}
    }
    acpi::devices::log_stop();
}

/// The embedded controller is asked nothing more. Behind the last word to the firmware,
/// whose methods for that ask it, too.
fn stop_controller() {
    if let Some((answers, events)) = ec::counts() {
        log_ok!("Stopped embedded controller driver (answers since boot: {answers}, with events: {events})");
    }
}

/// Tells the firmware that the computer is about to be switched off, for which it may
/// have something to do first, and asks its tables how that is done. `None` if they do
/// not say: then what was read out of them at the start has to do.
fn prepare_firmware() -> Option<SleepType> {
    let prepared = match interpreter::prepare_power_off()? {
        Ok(prepared) => prepared,
        Err(interpreter::Busy) => {
            log_warn!("Preparing the firmware for power-off — a task is still using its tables; it is not told");
            return None;
        }
    };
    match prepared.told {
        None => {}
        Some(Ok(())) => log_ok!("Prepared the firmware for power-off (its method _PTS)"),
        Some(Err(error)) => log_warn!("Preparing the firmware for power-off — {error}"),
    }
    match prepared.sleep_type {
        Ok(sleep_type) => sleep_type,
        Err(error) => {
            log_warn!("Sleep type of state S5 — {error}; the one that was found at the start is used");
            None
        }
    }
}

/// Stops moving memory of programs to the disk, of which there is none left.
fn stop_swap() {
    match swap::stop(BUSY_TIMEOUT_MS) {
        swap::Stopped::None => {}
        swap::Stopped::Over(swap::State { pages, .. }) if pages != 0 && user::address_spaces() == 0 => {
            log_fail!("Stopping swap — every program has ended, but {pages} of their pages are still on the disk");
        }
        swap::Stopped::Over(swap::State { moved_out, moved_in, .. }) => {
            log_ok!("Stopped swap ({} KiB were moved out and {} KiB back)", moved_out / 1024, moved_in / 1024);
        }
        swap::Stopped::Busy => log_fail!("Stopping swap — it is still busy after {} seconds", BUSY_TIMEOUT_MS / 1000),
    }
}

/// Stops the memory keeper, which has nobody to look after any more.
fn stop_keeper() {
    match (keeper::stop(BUSY_TIMEOUT_MS), keeper::programs_ended()) {
        (None, _) => {}
        (Some(false), _) => {
            log_fail!("Stopping memory keeper — it is still busy after {} seconds", BUSY_TIMEOUT_MS / 1000);
        }
        (Some(true), 0) => log_ok!("Stopped memory keeper (it had no program to end)"),
        (Some(true), 1) => log_ok!("Stopped memory keeper (it had 1 program to end)"),
        (Some(true), count) => log_ok!("Stopped memory keeper (it had {count} programs to end)"),
    }
}

/// Halts the other processors. What still runs on them goes on on the first one,
/// which this task is tied to.
fn stop_processors() {
    if percpu::running_count() == 1 {
        return;
    }
    let (halted, late) = smp::park_others();
    for number in late {
        log_fail!("Stopping processor {number} — it does not take the interrupt that tells it to halt");
    }
    if halted != 0 {
        log_ok!("Stopped {halted} further {}", if halted == 1 { "processor" } else { "processors" });
    }
}

/// Stops the timer and masks every interrupt. Nothing but this task runs
/// afterwards.
fn stop_interrupts() {
    // With interrupts masked the timer can no longer take the CPU away
    // from this task, and this task does not give it up any more.
    klog::mask_interrupts_between_lines();
    log_ok!("Stopped scheduler ({} task switches since boot)", task::switch_count());
    if let Some((locks, pairs)) = sync::watched() {
        log_info!("All locks were taken in one order ({locks} of them, {pairs} pairs one inside the other)");
    }
    let (batches, pages) = tlb::statistics();
    log_info!("{pages} pages were taken away in {batches} batches, and forgotten by every processor that knew them");
    time::stop();
    log_ok!("Stopped system timer after {} ms of uptime", time::uptime_ms());
    let released = irq::release_all();
    if !released.is_empty() {
        let mut list = String::new();
        for device in &released {
            let _ = write!(list, "{}{device}", if list.is_empty() { "" } else { ", " });
        }
        log_ok!(
            "Released the interrupts of {} {} ({list})",
            released.len(),
            if released.len() == 1 { "device" } else { "devices" }
        );
    }
    let lines = ioapic::mask_all();
    log_ok!("Masked all interrupt lines ({lines} I/O APIC inputs)");

    // Things that should not have happened while the system ran.
    let (unhandled, spurious) = (interrupts::unhandled_count(), interrupts::spurious_count());
    if unhandled != 0 || spurious != 0 {
        log_warn!("Interrupts — {unhandled} arrived that no driver was waiting for, {spurious} were spurious");
    }
    let (errors, last_status) = apic::error_statistics();
    if errors != 0 {
        log_warn!("Local APIC — it reported {errors} errors (status of the last one: {last_status:#x})");
    }
}

/// The machine is still running although it was told not to: says so and
/// stops the CPU.
fn give_up(what: &str) -> ! {
    log_warn!("{what} — not possible on this machine; it has to be done by hand. System halted");
    serial::flush();
    cpu::halt_forever()
}

/// Gives the machine time to carry out what it was just told.
fn wait_for_effect() {
    serial::flush();
    time::delay_us(EFFECT_TIMEOUT_US);
}

/// Makes sure the firmware has handed power management over to the
/// operating system, which is the condition for the sleep registers to work, and
/// for the events of ACPI to interrupt.
pub(crate) fn enable_acpi_mode(fadt: &Fadt) -> Result<(), &'static str> {
    let control = fadt.pm1a_control.as_ref().ok_or("the firmware describes no PM1 control register")?;
    let enabled =
        || registers::read16(control).map(|value| value & PM1_SCI_ENABLE != 0);
    match enabled() {
        None => return Err("the PM1 control register cannot be read"),
        Some(true) => return Ok(()),
        Some(false) => {}
    }
    if fadt.smi_command_port == 0 || fadt.acpi_enable == 0 || fadt.smi_command_port > u16::MAX as u32 {
        return Err("ACPI mode is off and the firmware offers no way to turn it on");
    }
    // SAFETY: the firmware's own table names this port and this value as
    // the request to hand over power management.
    unsafe { port::outb(fadt.smi_command_port as u16, fadt.acpi_enable) };
    let deadline = Deadline::after_ms(ACPI_ENABLE_TIMEOUT_MS);
    while enabled() != Some(true) {
        if deadline.expired() {
            return Err("the firmware did not switch to ACPI mode");
        }
        cpu::pause();
    }
    log_ok!("Switched the firmware to ACPI mode");
    Ok(())
}

/// Puts the machine into ACPI sleep state S5 with what the tables of the firmware say is
/// to be written for that, `sleep_type`. Returns the reason if that cannot be tried;
/// returns `Ok` if it was tried and the machine is still on.
fn acpi_power_off(sleep_type: Option<SleepType>) -> Result<(), &'static str> {
    let acpi = acpi::get().ok_or("there are no ACPI tables")?;
    let fadt = acpi.fadt.as_ref().ok_or("there is no FADT")?;
    if fadt.hardware_reduced {
        return Err("hardware-reduced ACPI has no PM1 registers");
    }
    let SleepType { a, b } = sleep_type.or(acpi.soft_off).ok_or("the sleep type of state S5 is unknown")?;
    enable_acpi_mode(fadt)?;
    let control_a = fadt.pm1a_control.as_ref().ok_or("the firmware describes no PM1 control register")?;

    log_info!("Powering off: entering ACPI sleep state S5");
    serial::flush();
    let controls = [(Some(control_a), a), (fadt.pm1b_control.as_ref(), b)];
    // The sleep type is written first and the bit that triggers the
    // transition in a second step, as the specification asks for.
    for trigger in [0, PM1_SLEEP_ENABLE] {
        for (control, sleep_type) in controls {
            let Some(control) = control else {
                continue;
            };
            let current = registers::read16(control).unwrap_or(PM1_SCI_ENABLE);
            let value = (current & !(PM1_SLEEP_TYPE_MASK | PM1_SLEEP_ENABLE))
                | (((sleep_type as u16) << PM1_SLEEP_TYPE_SHIFT) & PM1_SLEEP_TYPE_MASK)
                | trigger;
            if !registers::write16(control, value) {
                return Err("the PM1 control register cannot be written");
            }
        }
    }
    wait_for_effect();
    Ok(())
}

/// Turns the computer off. `sleep_type` is what [`prepare_firmware`] has found out.
fn power_off(sleep_type: Option<SleepType>) -> ! {
    if !passed_over("ACPI power-off") {
        match acpi_power_off(sleep_type) {
            Ok(()) => log_fail!("ACPI power-off — the machine is still running"),
            Err(reason) => log_warn!("ACPI power-off — {reason}"),
        }
    }

    if !passed_over("UEFI power-off") {
        log_info!("Powering off: asking the UEFI firmware");
        serial::flush();
        if firmware::reset(firmware::Reset::PowerOff) {
            wait_for_effect();
            log_fail!("UEFI power-off — the machine is still running");
        } else {
            log_warn!("UEFI power-off — the firmware offers no runtime services");
        }
    }
    give_up("Power-off")
}

/// The register that restarts the machine, and what is to be written into it.
fn reset_register() -> Option<(&'static GenericAddress, u8)> {
    let fadt = acpi::get()?.fadt.as_ref()?;
    Some((fadt.reset_register.as_ref()?, fadt.reset_value))
}

/// Restarts the computer after a panic, in the same ways as [`reboot`], one after the
/// other. Nothing is logged, and nobody is waited for: the caller is alone.
pub fn restart_after_panic() -> ! {
    if let Some((register, value)) = reset_register()
        && registers::write8(register, value)
    {
        time::delay_us(EFFECT_TIMEOUT_US);
    }
    ps2::pulse_reset();
    if firmware::reset(firmware::Reset::Restart) {
        time::delay_us(EFFECT_TIMEOUT_US);
    }
    cpu::triple_fault()
}

/// Restarts the computer.
fn reboot() -> ! {
    match reset_register() {
        _ if passed_over("ACPI reset") => {}
        Some((register, value)) => {
            log_info!("Restarting: writing {value:#04x} to the ACPI reset register");
            serial::flush();
            if registers::write8(register, value) {
                wait_for_effect();
                log_fail!("ACPI reset — the machine is still running");
            } else {
                log_fail!("ACPI reset — the reset register cannot be written");
            }
        }
        None => log_warn!("ACPI reset — the firmware describes no reset register"),
    }

    if !passed_over("Keyboard controller reset") {
        log_info!("Restarting: asking the keyboard controller to pulse the reset line");
        serial::flush();
        if ps2::pulse_reset() {
            log_fail!("Keyboard controller reset — the machine is still running");
        } else {
            log_warn!("Keyboard controller reset — there is no keyboard controller");
        }
    }

    if !passed_over("UEFI reset") {
        log_info!("Restarting: asking the UEFI firmware");
        serial::flush();
        if firmware::reset(firmware::Reset::Restart) {
            wait_for_effect();
            log_fail!("UEFI reset — the machine is still running");
        } else {
            log_warn!("UEFI reset — the firmware offers no runtime services");
        }
    }

    log_info!("Restarting: forcing a CPU reset with a triple fault");
    serial::flush();
    cpu::triple_fault()
}
