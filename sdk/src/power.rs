//! The power: how full the battery is, whether the computer is plugged in, how
//! warm it is, and how bright its screen.
//!
//! ```ignore
//! use duffos_sdk::power::{self, Level};
//!
//! let status = power::status();
//! if status.has_battery {
//!     println!("Battery: {}", shown(&Level(status)));   // "87 %, 3 h 20 min left"
//! }
//! ```
//!
//! The system reads all of that by itself, the battery twice a minute and at
//! once when it is plugged in or out. Asking for it costs nothing. What a
//! computer does not have, or does not say, is not there in the answer. The words
//! for it are [`Level`], [`Contents`], [`Degrees`]: in the language of the user,
//! by way of `shown`.

use alloc::vec::Vec;

use duffos_abi::{BatteryInfo, Error, PowerInfo, call, power_control};
pub use duffos_power::{Battery, Charge, Contents, Degrees, LOW_PERCENT, Level, MadeBy, Span, Speed, Status};

use crate::sys;

/// How things stand with the power.
pub fn status() -> Status {
    let mut info = PowerInfo::UNKNOWN;
    // SAFETY: the kernel writes at most as many bytes as it is told there is
    // room for, to a record of this function.
    let _ = unsafe { sys::ask(call::POWER_INFO, [(&raw mut info) as u64, size_of::<PowerInfo>() as u64, 0, 0, 0, 0]) };
    Status::from(&info)
}

/// The batteries that are in the computer.
pub fn batteries() -> Vec<Battery> {
    let one = |number: u64| {
        let mut info = BatteryInfo::EMPTY;
        let length = size_of::<BatteryInfo>() as u64;
        // SAFETY: as above.
        unsafe { sys::ask(call::BATTERY_INFO, [number, (&raw mut info) as u64, length, 0, 0, 0]) }.ok()?;
        Some(Battery::from(&info))
    };
    (0..).map_while(one).filter(|battery| battery.is_present).collect()
}

/// Has the battery and the temperature read now, and waits until they are. For
/// the programs of the system. The system does so by itself often enough for
/// whoever only shows them.
pub fn read_now() -> Result<(), Error> {
    control(power_control::READ_NOW, 0)
}

/// Makes the screen so bright, in per cent of the brightest: as near to it as it
/// can be. It stays so, also after the next start. For the programs of the
/// system. [`Error::NotOffered`] if this computer cannot.
pub fn set_brightness(percent: u8) -> Result<(), Error> {
    control(power_control::BRIGHTNESS, percent.into())
}

/// Makes the screen one step brighter, or darker, as the keys for it do.
pub fn step_brightness(brighter: bool) -> Result<(), Error> {
    control(if brighter { power_control::BRIGHTER } else { power_control::DARKER }, 0)
}

fn control(what: u64, value: u64) -> Result<(), Error> {
    sys::ask_plain(call::POWER_CONTROL, [what, value, 0, 0, 0, 0]).map(|_| ())
}
