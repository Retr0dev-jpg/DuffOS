//! What the computer runs on: the plug, the batteries, how warm it is and how
//! bright its screen.

use crate::Plain;

/// How things stand with the power, as [`crate::call::POWER_INFO`] writes it.
/// More may follow behind these fields one day: a program is given as much of
/// it as it has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct PowerInfo {
    /// What the computer has and how that is: the flags of [`energy`].
    pub flags: u32,
    /// How many places for a battery there are; each is asked for with
    /// [`crate::call::BATTERY_INFO`].
    pub batteries: u32,
    /// How full all batteries together are, or [`energy::NOT_KNOWN`].
    pub percent: u32,
    /// What they are doing: one of the `CHARGE_` numbers of [`energy`].
    pub charge: u32,
    /// Minutes until they are empty, or full when they are being charged.
    /// [`energy::NOT_KNOWN`] as well while that cannot be said.
    pub minutes: u32,
    /// Thousandths of a watt that go in or come out.
    pub rate_mw: u32,
    /// How bright the screen is, in per cent of the brightest.
    pub brightness: u32,
    /// The warmest place there is, in tenths of a degree Celsius, or
    /// [`energy::NO_TEMPERATURE`]; and at which temperature that place has the
    /// computer switched off.
    pub temperature: i32,
    pub critical: i32,
    /// What matters more in the processors now: one of the `SPEED_` numbers of [`energy`].
    /// [`energy::NOT_KNOWN`] where the processors cannot be told ([`energy::HAS_SPEED`]).
    pub speed: u32,
    /// How often the computer has slept since it was started, and how many
    /// seconds in all.
    pub sleeps: u32,
    pub slept_seconds: u32,
}

impl PowerInfo {
    /// A computer that nothing is known about.
    pub const UNKNOWN: PowerInfo = PowerInfo {
        flags: 0,
        batteries: 0,
        percent: energy::NOT_KNOWN,
        charge: energy::CHARGE_UNKNOWN,
        minutes: energy::NOT_KNOWN,
        rate_mw: energy::NOT_KNOWN,
        brightness: energy::NOT_KNOWN,
        temperature: energy::NO_TEMPERATURE,
        critical: energy::NO_TEMPERATURE,
        speed: energy::NOT_KNOWN,
        sleeps: 0,
        slept_seconds: 0,
    };
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for PowerInfo {}

/// One battery, as [`crate::call::BATTERY_INFO`] writes it. More may follow
/// behind these fields one day. A number that is not known is
/// [`energy::NOT_KNOWN`], and so are all of them where a place for a battery is
/// empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct BatteryInfo {
    /// The `BATTERY_` flags of [`energy`].
    pub flags: u32,
    /// What it is doing: one of the `CHARGE_` numbers of [`energy`].
    pub charge: u32,
    pub percent: u32,
    /// Thousandths of a watt that go in or come out.
    pub rate_mw: u32,
    /// Thousandths of a watt-hour: what is in it, what it holds when it is
    /// full, and what it held when it was new.
    pub remaining_mwh: u32,
    pub full_mwh: u32,
    pub design_mwh: u32,
    pub voltage_mv: u32,
    /// How often it was charged.
    pub cycles: u32,
    pub name_len: u32,
    pub model_len: u32,
    pub maker_len: u32,
    /// What the computer calls it, what it calls itself, and who made it: in
    /// UTF-8, as long as the numbers above say. Empty where nobody says so.
    pub name: [u8; 8],
    pub model: [u8; 32],
    pub maker: [u8; 32],
}

// SAFETY: as above.
unsafe impl Plain for BatteryInfo {}

impl BatteryInfo {
    /// A place without a battery.
    pub const EMPTY: BatteryInfo = BatteryInfo {
        flags: 0,
        charge: energy::CHARGE_UNKNOWN,
        percent: energy::NOT_KNOWN,
        rate_mw: energy::NOT_KNOWN,
        remaining_mwh: energy::NOT_KNOWN,
        full_mwh: energy::NOT_KNOWN,
        design_mwh: energy::NOT_KNOWN,
        voltage_mv: energy::NOT_KNOWN,
        cycles: energy::NOT_KNOWN,
        name_len: 0,
        model_len: 0,
        maker_len: 0,
        name: [0; 8],
        model: [0; 32],
        maker: [0; 32],
    };
}

/// The numbers in what is said about the power.
pub mod energy {
    /// For [`super::PowerInfo::flags`]: there is a battery in the computer.
    pub const HAS_BATTERY: u32 = 1 << 0;
    /// It runs from its plug.
    pub const PLUGGED_IN: u32 = 1 << 1;
    pub const HAS_LID: u32 = 1 << 2;
    pub const LID_CLOSED: u32 = 1 << 3;
    /// The brightness of the screen can be changed.
    pub const HAS_BRIGHTNESS: u32 = 1 << 4;
    /// The computer can sleep; and it can sleep so that hardly anything but its
    /// memory is on.
    pub const CAN_SLEEP: u32 = 1 << 5;
    pub const CAN_SLEEP_DEEP: u32 = 1 << 6;
    /// The processors can be told what matters more: speed, or power that is saved.
    pub const HAS_SPEED: u32 = 1 << 7;
    /// The system is told when the power button is pressed.
    pub const HAS_BUTTON: u32 = 1 << 8;

    /// For [`super::BatteryInfo::flags`]: a battery is in its place.
    pub const BATTERY_PRESENT: u32 = 1 << 0;
    /// It says itself that it is nearly empty.
    pub const BATTERY_CRITICAL: u32 = 1 << 1;

    /// What a battery is doing.
    pub const CHARGE_UNKNOWN: u32 = 0;
    pub const CHARGE_DISCHARGING: u32 = 1;
    pub const CHARGE_CHARGING: u32 = 2;
    pub const CHARGE_FULL: u32 = 3;
    /// It is neither filled nor emptied, and not full: many stop below that to
    /// last longer.
    pub const CHARGE_HOLDING: u32 = 4;

    /// What matters more in the processors: that work costs little, neither of the two, or
    /// that it is done soon.
    pub const SPEED_SAVING: u32 = 0;
    pub const SPEED_BALANCED: u32 = 1;
    pub const SPEED_FAST: u32 = 2;

    /// Stands for a number that nobody knows, and for a temperature.
    pub const NOT_KNOWN: u32 = u32::MAX;
    pub const NO_TEMPERATURE: i32 = i32::MIN;
}

/// What [`crate::call::POWER_CONTROL`] can do.
pub mod power_control {
    /// Makes the screen so bright, in per cent of the brightest: what is
    /// nearest to that. The user has chosen it, and it is so again after the
    /// next start.
    pub const BRIGHTNESS: u64 = 1;
    /// Makes it one step brighter, or darker. The value is 0.
    pub const BRIGHTER: u64 = 2;
    pub const DARKER: u64 = 3;
    /// Asks the batteries and what tells the temperature now, and not when it
    /// is their time. The value is 0.
    pub const READ_NOW: u64 = 4;
}
