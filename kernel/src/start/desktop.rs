//! The start of the desktop and of what it is worked with: the keyboard and
//! the mouse, the windows, the taskbar and the program that draws the icons.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_guard::panel::Question;
use duffos_kcore::keyboard::layout;
use duffos_registry::programs;

use crate::acpi::firmware::DeviceRef;
use crate::apps::{self, Place};
use crate::boot;
use crate::drivers::ps2::{self, DeviceError, Ps2Error};
use crate::drivers::{framebuffer, i2c, usb};
use crate::gui::desktop::{self, Desktop};
use crate::gui::{console, icons};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::task::{self, Level, TaskId};
use crate::time::{self, Deadline};
use crate::{acpi, bluetooth, crash, first_start, fs, input, next_start, settings, users, versions};

/// Whether the input runs: a question that is asked before the volume is there needs it earlier
/// than the desktop.
static INPUT_RUNS: AtomicBool = AtomicBool::new(false);

/// Starts the keyboard and mouse drivers and the input subsystem that
/// collects what they report, unless they run already. `on_i2c` are the devices on I2C buses
/// that the tables of the firmware know. They take their time, and nothing here waits for them.
pub fn start_input(on_i2c: Vec<DeviceRef>) {
    if INPUT_RUNS.swap(true, Ordering::Relaxed) {
        return;
    }
    let fadt = acpi::get().and_then(|acpi| acpi.fadt.as_ref());
    if fadt.and_then(|fadt| fadt.has_8042) == Some(false) {
        log_info!("ACPI reports no PS/2 controller; looking for one anyway");
    }
    // The USB devices come first: a PS/2 keyboard or mouse that is not
    // there is no failure when a USB one does the work.
    let (usb_keyboards, usb_mice) = usb::start_input();
    let is_more_to_come = i2c::start(on_i2c) > 0;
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
                Err(DeviceError::NoDevice | DeviceError::NoPort) if is_more_to_come => {
                    log_info!("No PS/2 mouse is connected; the touchpad may be on an I2C bus");
                    None
                }
                Err(error) => {
                    log_fail!("PS/2 mouse — {error}");
                    None
                }
            };
            let started = ps2::start(keyboard, mouse);
            match started.keyboard {
                Some(Ok(mode)) => {
                    keyboard_runs = true;
                    log_ok!(
                        "Started PS/2 keyboard driver (scan code set 2, {} layout, IRQ 1 on interrupt {mode})",
                        layout::in_use().name
                    );
                }
                Some(Err(error)) => log_fail!("PS/2 keyboard — {error}"),
                None => {}
            }
            match (started.mouse, mouse) {
                (Some(Ok(mode)), Some(info)) => {
                    mouse_runs = true;
                    log_ok!(
                        "Started PS/2 mouse driver ({}, IRQ 12 on interrupt {mode})",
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
        Err(Ps2Error::NotPresent) if is_more_to_come => {
            log_info!("No PS/2 controller found; keyboard and touchpad may be on an I2C bus");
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
        // On a computer that is a tablet both can be so.
        let by_bluetooth = bluetooth::may_bring_a_keyboard();
        if by_bluetooth {
            log_info!("There is no keyboard yet; one that was paired by Bluetooth may come");
        }
        if is_more_to_come {
            log_info!("Input: there is no keyboard yet; it may be on an I2C bus");
        } else if !by_bluetooth {
            log_warn!("Input — there is no keyboard; the command prompt cannot be typed into");
        }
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
    /// The guide of the first start, on a computer DuffOS has just been
    /// installed on ([`first_start`]).
    Guide,
    /// The Command Prompt that the kernel carries. Without a volume there
    /// is no file to start a program from, and no other way to look around.
    CarriedPrompt,
    /// A File Explorer and a Command Prompt, as up to DuffOS 0.4: only in a
    /// test build with the feature `start-windows`, for the scenarios that
    /// were written while the system started that way.
    TwoWindows,
}

impl AtStart {
    /// What this kernel opens; the guide is open then already. `is_somebody_in` says whether
    /// there is anybody whose windows they would be.
    fn choose(is_somebody_in: bool) -> AtStart {
        if !is_somebody_in {
            AtStart::Nothing
        } else if boot::recovery() && fs::is_mounted() {
            // Recovery is alone on the screen, in place of the icons.
            AtStart::Nothing
        } else if cfg!(feature = "start-windows") {
            AtStart::TwoWindows
        } else if first_start::open_guide() {
            AtStart::Guide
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
/// carries is) or this is a test build that opens two, or `question` is to be
/// answered first: who wants to use the computer. Returns the task of the
/// desktop, if it runs.
pub fn start_desktop(question: Option<Question>) -> Option<TaskId> {
    let Some(fb) = framebuffer::info() else {
        log_fail!("Desktop — there is no framebuffer to draw on");
        return None;
    };
    #[cfg(feature = "ask-alone")]
    desktop::guard::trial::ask_alone(fb);
    super::root::tell_the_user();
    crash::tell_of_the_report();
    versions::tell();
    next_start::tell();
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
        over: None,
    };
    let prompt_place = Place {
        size: Some(prompt_size),
        at: Some(prompt_at),
        ..Place::default()
    };
    // A program that cannot be started has said so in the log.
    let at_start = AtStart::choose(question.is_none());
    match at_start {
        AtStart::Nothing if question.is_some() => {
            log_info!("Nobody is signed in yet; no program is started before");
        }
        AtStart::Nothing if boot::recovery() => {}
        AtStart::Nothing => {
            log_info!("No program is opened at the start; the Menu and the icons of the desktop open them");
        }
        // It has said so itself.
        AtStart::Guide => {}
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
    let has_prompt = matches!(at_start, AtStart::CarriedPrompt | AtStart::TwoWindows);
    if has_prompt && apps::launch_own_at(programs::PROMPT, None, prompt_place).is_ok() {
        log_info!("The command prompt shows {columns}x{rows} characters");
    }

    // Nobody is to see a desktop before somebody is in, not even an empty one.
    let standing = question.and_then(desktop::guard::before_the_first_picture);
    // The log must be off the screen before the desktop draws on it. From
    // here on the log goes to the serial port and to `dmesg` only.
    console::release_screen();
    match task::spawn_at("desktop", Level::System, move || desktop.run()) {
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
                desktop::log_start();
                desktop::guard::log_start();
                // The icons on the background are the work of a program of
                // the system, the Desktop. It is a file on the volume like
                // the others; what goes wrong with it is in the log.
                if !fs::is_mounted() {
                    log_info!("There is no volume to start the Desktop from; the desktop has no icons");
                } else if at_start != AtStart::Guide && users::programs_may_run() {
                    apps::start_first();
                }
                if boot::safe_mode() {
                    log_info!("The look that was chosen in Settings is not used (safe mode)");
                }
                if (current.theme, current.accent) != Default::default() {
                    log_info!(
                        "Things are drawn in the {} theme, with {} as the accent colour",
                        current.theme.name(),
                        current.accent.name()
                    );
                }
                if !current.desktop_icons {
                    log_info!("The icons of the desktop are switched off in Settings");
                }
                log_ok!("Started desktop ({}x{}, {in_words})", fb.width, fb.height);
                if let Some(standing) = standing {
                    // If there is no memory for it, the kernel's task tries again.
                    standing.look_after("sign-in", users::session::judge);
                }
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
