//! What the records of the contract mean.

use alloc::string::String;

use duffos_abi::{BatteryInfo, PowerInfo, energy};

/// So many per cent and less are shown as something to be worried about.
pub const LOW_PERCENT: u8 = 10;

/// What a battery is doing, or all of them together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charge {
    #[default]
    Unknown,
    Discharging,
    Charging,
    Full,
    /// The computer is plugged in, and the battery is left as it is: many stop
    /// below 100 % to last longer.
    Holding,
}

impl Charge {
    /// The number that stands for it in the records.
    pub const fn number(self) -> u32 {
        match self {
            Charge::Unknown => energy::CHARGE_UNKNOWN,
            Charge::Discharging => energy::CHARGE_DISCHARGING,
            Charge::Charging => energy::CHARGE_CHARGING,
            Charge::Full => energy::CHARGE_FULL,
            Charge::Holding => energy::CHARGE_HOLDING,
        }
    }

    /// What a number stands for. One that a later system may have is not known
    /// here.
    pub const fn from_number(number: u32) -> Self {
        match number {
            energy::CHARGE_DISCHARGING => Charge::Discharging,
            energy::CHARGE_CHARGING => Charge::Charging,
            energy::CHARGE_FULL => Charge::Full,
            energy::CHARGE_HOLDING => Charge::Holding,
            _ => Charge::Unknown,
        }
    }
}

/// What matters more in the processors: that work is done soon, or that it costs little.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Saving,
    Balanced,
    Fast,
}

impl Speed {
    pub const ALL: [Speed; 3] = [Speed::Saving, Speed::Balanced, Speed::Fast];

    /// The number that stands for it in the records.
    pub const fn number(self) -> u32 {
        match self {
            Speed::Saving => energy::SPEED_SAVING,
            Speed::Balanced => energy::SPEED_BALANCED,
            Speed::Fast => energy::SPEED_FAST,
        }
    }

    /// What a number stands for. `None` for one that a later system may have.
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|speed| speed.number() == number)
    }
}

/// How things stand with the power of the computer. What it does not have, or
/// does not say, is not there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// How many places for a battery there are.
    pub places: u32,
    /// There is a battery in one of them.
    pub has_battery: bool,
    pub is_plugged_in: bool,
    /// Whether the lid is closed, if there is one.
    pub lid_closed: Option<bool>,
    /// The system hears of it when the power button is pressed.
    pub has_button: bool,
    /// All batteries as one.
    pub percent: Option<u8>,
    pub charge: Charge,
    /// Until they are empty, or full.
    pub minutes: Option<u32>,
    pub rate_mw: Option<u32>,
    /// The brightness of the screen can be changed; and what it is.
    pub has_brightness: bool,
    pub brightness: Option<u8>,
    /// The warmest place, and at which temperature the computer is switched off
    /// for it: in tenths of a degree.
    pub temperature: Option<i32>,
    pub critical: Option<i32>,
    /// What the processors go by now, if they can be told: with a battery that is nearly
    /// empty it may be something else than what the user has chosen.
    pub speed: Option<Speed>,
}

/// A number that may be missing.
fn known(number: u32) -> Option<u32> {
    (number != energy::NOT_KNOWN).then_some(number)
}

fn percent(number: u32) -> Option<u8> {
    u8::try_from(number).ok().filter(|&percent| percent <= 100)
}

fn temperature(tenths: i32) -> Option<i32> {
    (tenths != energy::NO_TEMPERATURE).then_some(tenths)
}

impl From<&PowerInfo> for Status {
    fn from(info: &PowerInfo) -> Self {
        let has = |flag: u32| info.flags & flag != 0;
        Status {
            places: info.batteries,
            has_battery: has(energy::HAS_BATTERY),
            is_plugged_in: has(energy::PLUGGED_IN),
            lid_closed: has(energy::HAS_LID).then_some(has(energy::LID_CLOSED)),
            has_button: has(energy::HAS_BUTTON),
            percent: percent(info.percent),
            charge: Charge::from_number(info.charge),
            minutes: known(info.minutes),
            rate_mw: known(info.rate_mw),
            has_brightness: has(energy::HAS_BRIGHTNESS),
            brightness: percent(info.brightness),
            temperature: temperature(info.temperature),
            critical: temperature(info.critical),
            speed: Speed::from_number(info.speed).filter(|_| has(energy::HAS_SPEED)),
        }
    }
}

impl Status {
    /// The batteries are nearly empty, whether the computer is plugged in or not.
    pub fn is_low(&self) -> bool {
        self.percent.is_some_and(|percent| percent <= LOW_PERCENT)
    }
}

/// One battery, or a place for one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    /// What the computer calls it, what it calls itself, and who made it.
    pub name: String,
    pub model: String,
    pub maker: String,
    pub is_present: bool,
    /// It says itself that it is nearly empty.
    pub is_critical: bool,
    pub charge: Charge,
    pub percent: Option<u8>,
    pub rate_mw: Option<u32>,
    pub remaining_mwh: Option<u32>,
    pub full_mwh: Option<u32>,
    pub design_mwh: Option<u32>,
    pub voltage_mv: Option<u32>,
    pub cycles: Option<u32>,
}

/// A text of a record. One that is damaged ends where the damage is.
fn text(bytes: &[u8], length: u32) -> String {
    let bytes = &bytes[..bytes.len().min(length as usize)];
    let whole = bytes.utf8_chunks().next().map_or("", |chunk| chunk.valid());
    String::from(whole)
}

impl From<&BatteryInfo> for Battery {
    fn from(info: &BatteryInfo) -> Self {
        Battery {
            name: text(&info.name, info.name_len),
            model: text(&info.model, info.model_len),
            maker: text(&info.maker, info.maker_len),
            is_present: info.flags & energy::BATTERY_PRESENT != 0,
            is_critical: info.flags & energy::BATTERY_CRITICAL != 0,
            charge: Charge::from_number(info.charge),
            percent: percent(info.percent),
            rate_mw: known(info.rate_mw),
            remaining_mwh: known(info.remaining_mwh),
            full_mwh: known(info.full_mwh),
            design_mwh: known(info.design_mwh),
            voltage_mv: known(info.voltage_mv),
            cycles: known(info.cycles),
        }
    }
}

/// A number that may be missing, as a record has it.
fn number(number: Option<u32>) -> u32 {
    number.unwrap_or(energy::NOT_KNOWN)
}

/// Puts a text into a record, as much of it as there is room for, and says how
/// long that is.
fn put(text: &str, bytes: &mut [u8]) -> u32 {
    let end = text.floor_char_boundary(bytes.len());
    bytes[..end].copy_from_slice(&text.as_bytes()[..end]);
    end as u32
}

impl From<&Battery> for BatteryInfo {
    fn from(battery: &Battery) -> Self {
        let mut info = BatteryInfo::EMPTY;
        info.name_len = put(&battery.name, &mut info.name);
        info.model_len = put(&battery.model, &mut info.model);
        info.maker_len = put(&battery.maker, &mut info.maker);
        for (has, flag) in [(battery.is_present, energy::BATTERY_PRESENT), (battery.is_critical, energy::BATTERY_CRITICAL)] {
            if has {
                info.flags |= flag;
            }
        }
        info.charge = battery.charge.number();
        info.percent = number(battery.percent.map(u32::from));
        info.rate_mw = number(battery.rate_mw);
        info.remaining_mwh = number(battery.remaining_mwh);
        info.full_mwh = number(battery.full_mwh);
        info.design_mwh = number(battery.design_mwh);
        info.voltage_mv = number(battery.voltage_mv);
        info.cycles = number(battery.cycles);
        info
    }
}

impl From<&Status> for PowerInfo {
    fn from(status: &Status) -> Self {
        let flags = [
            (status.has_battery, energy::HAS_BATTERY),
            (status.is_plugged_in, energy::PLUGGED_IN),
            (status.lid_closed.is_some(), energy::HAS_LID),
            (status.lid_closed == Some(true), energy::LID_CLOSED),
            (status.has_brightness, energy::HAS_BRIGHTNESS),
            (status.has_button, energy::HAS_BUTTON),
            (status.speed.is_some(), energy::HAS_SPEED),
        ];
        PowerInfo {
            flags: flags.into_iter().filter(|(has, _)| *has).fold(0, |flags, (_, flag)| flags | flag),
            batteries: status.places,
            percent: number(status.percent.map(u32::from)),
            charge: status.charge.number(),
            minutes: number(status.minutes),
            rate_mw: number(status.rate_mw),
            brightness: number(status.brightness.map(u32::from)),
            temperature: status.temperature.unwrap_or(energy::NO_TEMPERATURE),
            critical: status.critical.unwrap_or(energy::NO_TEMPERATURE),
            speed: number(status.speed.map(Speed::number)),
            ..PowerInfo::UNKNOWN
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;

    use super::*;

    fn battery() -> Battery {
        Battery {
            name: "BAT0".to_owned(),
            model: "TESTBAT".to_owned(),
            maker: "DUFFOS".to_owned(),
            is_present: true,
            is_critical: false,
            charge: Charge::Discharging,
            percent: Some(87),
            rate_mw: Some(15_390),
            remaining_mwh: Some(44_631),
            full_mwh: Some(51_300),
            design_mwh: Some(57_000),
            voltage_mv: Some(11_100),
            cycles: Some(123),
        }
    }

    #[test]
    fn a_battery_is_the_same_on_both_sides() {
        for battery in [battery(), Battery::default(), Battery { is_critical: true, cycles: None, percent: Some(0), ..battery() }] {
            assert_eq!(Battery::from(&BatteryInfo::from(&battery)), battery);
        }
        assert_eq!(BatteryInfo::from(&Battery::default()), BatteryInfo::EMPTY);
    }

    #[test]
    fn a_status_is_the_same_on_both_sides() {
        let whole = Status {
            places: 2,
            has_battery: true,
            is_plugged_in: false,
            lid_closed: Some(true),
            has_button: true,
            percent: Some(100),
            charge: Charge::Holding,
            minutes: Some(200),
            rate_mw: Some(0),
            has_brightness: true,
            brightness: Some(0),
            temperature: Some(-5),
            critical: Some(1_000),
            speed: Some(Speed::Fast),
        };
        let other = Status { lid_closed: Some(false), is_plugged_in: true, brightness: None, speed: Some(Speed::Saving), ..whole };
        for status in [whole, Status::default(), other] {
            assert_eq!(Status::from(&PowerInfo::from(&status)), status);
        }
        assert_eq!(PowerInfo::from(&Status::default()), PowerInfo::UNKNOWN);
        // What this system does not have it does not claim.
        assert_eq!(PowerInfo::from(&whole).flags & (energy::CAN_SLEEP | energy::CAN_SLEEP_DEEP), 0);
    }

    #[test]
    fn what_cannot_be_is_not_known() {
        let info = PowerInfo { flags: energy::HAS_SPEED, percent: 101, brightness: 5_000, charge: 77, speed: 3, ..PowerInfo::UNKNOWN };
        let status = Status::from(&info);
        assert_eq!((status.percent, status.brightness, status.charge, status.speed), (None, None, Charge::Unknown, None));
        // A speed that nobody can choose is none.
        assert_eq!(Status::from(&PowerInfo { speed: energy::SPEED_FAST, ..PowerInfo::UNKNOWN }).speed, None);
    }

    #[test]
    fn a_text_is_cut_between_two_letters() {
        let long = Battery { name: "BATTERIA0".to_owned(), model: "è".repeat(17), maker: "x".repeat(33), ..battery() };
        let info = BatteryInfo::from(&long);
        let read = Battery::from(&info);
        assert_eq!((read.name.as_str(), read.model, read.maker), ("BATTERIA", "è".repeat(16), "x".repeat(32)));
        // Whatever the numbers and the bytes say, nobody falls over it.
        let damaged = BatteryInfo { name: *b"BA\xff\xffT000", name_len: 4_000_000_000, ..info };
        assert_eq!(Battery::from(&damaged).name, "BA");
    }

    #[test]
    fn a_battery_is_low_from_ten_per_cent_on() {
        let at = |percent| Status { percent, ..Status::default() }.is_low();
        assert_eq!([Some(11), Some(10), Some(0), None].map(at), [false, true, true, false]);
    }
}
