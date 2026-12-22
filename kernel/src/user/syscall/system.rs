//! Calls 80 to 95: the system as a whole. What it is, what runs, its log, its
//! screen, and turning it off.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::{Error, SystemInfo, call};
use duffos_kcore::display::{self as sizes, Size};

use super::Outcome;
use crate::arch::cpuinfo;
use crate::drivers::framebuffer;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::power::{self, Action};
use crate::user::access::{copy_out, text_in, text_out};
use crate::user::{Process, tasks};
use crate::{display, klog};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::SYSTEM_INFO => system_info(process, a[0]),
        call::LOG_READ => log_read(process, a[0], a[1]),
        call::POWER_REQUEST => power_request(process, a[0]),
        call::POWER_STATE => Ok(power::is_requested() as u64),
        call::SCREEN_SIZES => screen_sizes(process, a[0], a[1]),
        call::SCREEN_CHOICE => Ok(screen_choice(a[0], a[1])),
        call::TASK_LIST => tasks::list(process, a[0], a[1]),
        call::PROGRAM_END => tasks::end(process, a[0]),
        call::WINDOW_RAISE => tasks::raise(process, a[0]),
        call::PROGRAM_ICON => tasks::icon(process, a[0], a[1], a[2]),
        call::LOG_WRITE => log_write(process, a[0], a[1], a[2]),
        call::WINDOW_ASKED => window_asked(process, a[0], a[1]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

fn system_info(process: &Process, address: u64) -> Result<u64, Error> {
    let mut info = SystemInfo::empty();
    let (free, tracked) = phys::frame_counts();
    info.memory_bytes = tracked as u64 * PAGE_SIZE;
    info.memory_free_bytes = free as u64 * PAGE_SIZE;
    if let Some(screen) = framebuffer::info() {
        info.screen_width = screen.width as u32;
        info.screen_height = screen.height as u32;
    }
    if let Some(native) = display::get().and_then(|display| display.native) {
        info.native_width = native.width;
        info.native_height = native.height;
    }
    info.version_len = SystemInfo::put_text(&mut info.version, crate::VERSION);
    info.processor_len = SystemInfo::put_text(&mut info.processor, cpuinfo::detect().brand.as_str());
    copy_out(process, address, duffos_abi::bytes_of(&info))?;
    Ok(0)
}

/// The sizes the screen can be given at the next start.
fn screen_sizes(process: &Process, buffer: u64, entries: u64) -> Result<u64, Error> {
    let offered = display::get().map_or(&[][..], |display| display.sizes.as_slice());
    let fit = offered.len().min(usize::try_from(entries).unwrap_or(usize::MAX));
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(fit * 8).map_err(|_| Error::NoMemory)?;
    for size in &offered[..fit] {
        bytes.extend_from_slice(&size.width.to_le_bytes());
        bytes.extend_from_slice(&size.height.to_le_bytes());
    }
    if !bytes.is_empty() {
        copy_out(process, buffer, &bytes)?;
    }
    Ok(offered.len() as u64)
}

/// The size the screen would have after the next start if `width` by
/// `height` were set, by the rule the boot follows.
fn screen_choice(width: u64, height: u64) -> u64 {
    let Some(found) = display::get() else {
        return 0;
    };
    let packed = |size: Size| (size.width as u64) << 32 | size.height as u64;
    // A test build for the smallest screen takes that one, whatever is set.
    if cfg!(feature = "small-screen") {
        return packed(found.current);
    }
    let chosen = match (u32::try_from(width), u32::try_from(height)) {
        (Ok(width), Ok(height)) if width != 0 && height != 0 => Some(Size::new(width, height)),
        _ => None,
    };
    sizes::choose(found.sizes.as_slice(), chosen, found.native, sizes::DEFAULT_LIMIT).map_or(0, |choice| packed(choice.size))
}

/// The log of the kernel as one text, a message on each line.
fn log_read(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    // Room for the whole log is reserved first: while the log is being
    // read it is locked, and that is no time to ask for memory.
    let mut text = String::new();
    text.try_reserve_exact(klog::RING_BYTES + klog::line_count() + 96)
        .map_err(|_| Error::NoMemory)?;
    let dropped = klog::dropped_lines();
    if dropped > 0 {
        text.push_str(&format!("[ INFO ] The log is full: its {dropped} oldest lines are gone\n"));
    }
    let room = text.capacity();
    klog::for_each_line(0, |line| {
        // Lines that were written since the room was measured are left
        // for the next time.
        if text.len() + line.len() < room {
            text.push_str(line);
            text.push('\n');
        }
    });
    text_out(process, &text, buffer, buffer_len)
}

/// A line for the log of the kernel, from a program of the system.
fn log_write(process: &Process, level: u64, text: u64, text_len: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let level = match level {
        duffos_abi::log::INFO => klog::Level::Info,
        duffos_abi::log::OK => klog::Level::Ok,
        duffos_abi::log::WARN => klog::Level::Warn,
        _ => return Err(Error::BadArgument),
    };
    let text = text_in(process, text, text_len)?;
    klog::log(level, format_args!("{text}"));
    Ok(0)
}

fn power_request(process: &Process, action: u64) -> Result<u64, Error> {
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let action = match action {
        duffos_abi::power::RESTART => Action::Reboot,
        duffos_abi::power::POWER_OFF => Action::PowerOff,
        _ => return Err(Error::BadArgument),
    };
    power::request(action);
    Ok(0)
}

fn window_asked(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let window = process.window().ok_or(Error::NoWindow)?;
    let Some(asked) = window.asked() else {
        return Ok(0);
    };
    if asked.len() as u64 <= buffer_len {
        copy_out(process, buffer, asked.as_bytes())?;
        window.asked_taken();
    }
    Ok(asked.len() as u64)
}
