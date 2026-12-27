//! Test builds only: leaves every controller and every bridge asleep, as some firmware does.
//!
//! What sleeps, and what it forgets when it wakes, is played before the configuration space of the
//! device ([`duffos_kcore::pci_played`]), for most devices of the emulator have no states of power. One that
//! has them is sent to sleep itself besides.
//!
//! There are two kinds of bridges. A port of PCI Express keeps here what was set in it, and what is behind it goes
//! on sleeping when it wakes. A bridge to an older bus forgets everything, and so does what is behind it, which is awake then
//! and has no address any more.

use alloc::vec::Vec;

use duffos_kcore::network::CLASS_NETWORK;
use duffos_kcore::pci::{Bar, COMMAND_MEMORY, in_power_state, link_control_of_port, power_control, reg};
use duffos_kcore::pci_played::{Reaches, Sleeper};

use super::{Device, Location, read_function};
use crate::klog::log_info;
use crate::mm::mmio::MmioRegion;
use crate::sync::SpinLock;
use crate::time;

static SLEEPERS: SpinLock<Vec<(Location, Sleeper)>> = SpinLock::new("pci-played", Vec::new());

fn now_us() -> u64 {
    time::microseconds(time::stamp())
}

/// What is read in a register if the device has `value` there.
pub fn read(location: Location, offset: u8, value: u32) -> u32 {
    let sleepers = SLEEPERS.lock();
    if sleepers.is_empty() {
        return value;
    }
    let now = now_us();
    if sleepers.iter().any(|(_, sleeper)| sleeper.hides(location.bus, now)) {
        return u32::MAX;
    }
    let own = sleepers.iter().find(|(place, _)| *place == location);
    own.map_or(value, |(_, sleeper)| sleeper.read(offset & !3, value, now))
}

/// Whether `value` is still to be written to the register of the device.
pub fn write(location: Location, offset: u8, value: u32) -> bool {
    let (woken, behind) = {
        let mut sleepers = SLEEPERS.lock();
        if sleepers.is_empty() {
            return true;
        }
        let now = now_us();
        if sleepers.iter().any(|(_, sleeper)| sleeper.hides(location.bus, now)) {
            return false;
        }
        let Some((_, sleeper)) = sleepers.iter_mut().find(|(place, _)| *place == location) else {
            return true;
        };
        match sleeper.write(offset & !3, value, now) {
            Reaches::Nobody => return false,
            Reaches::Device => return true,
            Reaches::Awake => {}
        }
        let woken = sleeper.clone();
        let behind: Vec<_> = sleepers.extract_if(.., |(place, _)| woken.resets(place.bus)).collect();
        (woken, behind)
    };
    // As long as the bridge still knows which bus is behind it.
    behind.into_iter().for_each(|(place, _)| begin_as_new(place));
    set(location, woken.woken(|offset| location.read_itself(offset)).collect());
    woken.has_power_itself()
}

/// What is behind a bridge that begins anew does so with it.
fn begin_as_new(location: Location) {
    let read = |offset| location.read_itself(offset);
    set(location, Sleeper::forgotten(read).collect());
    if let Some(offset) = power_control(read) {
        // SAFETY: nobody uses the device yet.
        unsafe { location.write_itself(offset, in_power_state(read(offset), 0)) };
    }
}

/// Writes to registers of a device that wakes.
fn set(location: Location, registers: Vec<(u8, u32)>) {
    for (offset, value) in registers {
        // SAFETY: a device that forgets is switched off with the first of them, before the rest of the header, and one that
        // does not gets what was set in it. Its driver has not begun.
        unsafe { location.write_itself(offset, value) };
    }
}

/// Leaves asleep what the firmware has set up, before anybody has looked for it.
pub fn put_to_sleep() {
    let all: Vec<Device> = (0..=u8::MAX)
        .flat_map(|bus| (0..32).flat_map(move |device| (0..8).map(move |function| Location { bus, device, function })))
        .filter_map(|location| read_function(location).map(|(device, _)| device))
        .collect();
    let is_wanted = |device: &&Device| {
        device.is_ahci() || device.is_nvme() || device.is_xhci() || device.is_hd_audio() || device.class == CLASS_NETWORK
    };
    // The bridges come last: nothing behind them can be reached then.
    let bridges = all.iter().rev().filter(|device| device.secondary_bus.is_some());
    let mut sleepers = Vec::new();
    for device in all.iter().filter(is_wanted).chain(bridges) {
        if device.is_ahci() {
            begin_anew(device);
        }
        let location = device.location;
        let read = |offset| location.read_itself(offset);
        let keeps_itself = link_control_of_port(read).is_some();
        let Some(sleeper) = Sleeper::new(read, keeps_itself) else {
            log_info!("Test: {} at {location} stays awake", device.class_name());
            continue;
        };
        // SAFETY: nobody uses the device, and it is only made to do less.
        unsafe { location.write_itself(reg::COMMAND, 0) };
        if let Some(offset) = power_control(read) {
            // SAFETY: likewise.
            unsafe { location.write_itself(offset, in_power_state(read(offset), 3)) };
        }
        log_info!("Test: {} at {location} is left asleep", device.class_name());
        sleepers.push((location, sleeper));
    }
    *SLEEPERS.lock() = sleepers;
}

/// Resets a controller for SATA, which its driver does not do: it relies on what the firmware has begun, and
/// that is gone after a sleep.
fn begin_anew(device: &Device) {
    const CONTROL: usize = 0x04;
    const RESET: u32 = 1 << 0;
    let Some(Bar::Memory { address, .. }) = device.bar(5) else {
        return;
    };
    device.update_command(COMMAND_MEMORY, 0);
    // SAFETY: BAR 5 of such a controller locates its registers, and its driver has not begun.
    let Ok(registers) = (unsafe { MmioRegion::map(address, 0x100) }) else {
        return;
    };
    registers.write32(CONTROL, registers.read32(CONTROL) | RESET);
    let end = time::Deadline::after_ms(1_000);
    while registers.read32(CONTROL) & RESET != 0 && !end.expired() {
        time::delay_us(100);
    }
}
