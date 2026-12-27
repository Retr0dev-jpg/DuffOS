//! How it is put into words.

use alloc::string::String;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, say, shown, t, tf};

use crate::status::{Battery, Charge, Speed, Status};

/// Has the `Display` of a type say in English what it says.
macro_rules! in_english {
    ($($type:ty),*) => {
        $(impl fmt::Display for $type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.say(&mut Speaker::english(f))
            }
        })*
    };
}

in_english!(Span, Level, Contents<'_>, MadeBy<'_>, Degrees);

/// Minutes: "3 h 20 min". The signs of the hour and the minute are the same in
/// every language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span(pub u32);

impl Say for Span {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        // Something that is not over yet has a minute left.
        let minutes = self.0.max(1);
        match (minutes / 60, minutes % 60) {
            (0, minutes) => Plain(format_args!("{minutes} min")).say(to),
            (hours, 0) => Plain(format_args!("{hours} h")).say(to),
            (hours, minutes) => Plain(format_args!("{hours} h {minutes} min")).say(to),
        }
    }
}

/// How full the batteries are and what they are doing: "87 %, 3 h 20 min left".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level(pub Status);

impl Say for Level {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let Status { percent, charge, minutes, is_plugged_in, .. } = self.0;
        let Some(percent) = percent.map(Plain) else {
            return Word(t!("no values")).say(to);
        };
        match (charge, minutes.map(Span)) {
            (Charge::Discharging, Some(time)) => say!(to, "{percent} %, {time} left", percent = percent, time = time),
            (Charge::Charging, Some(time)) => say!(to, "{percent} %, charging, {time} until full", percent = percent, time = time),
            (Charge::Charging, None) => say!(to, "{percent} %, charging", percent = percent),
            (Charge::Full | Charge::Holding, _) => say!(to, "{percent} %, plugged in", percent = percent),
            (Charge::Unknown, _) if is_plugged_in => say!(to, "{percent} %, plugged in", percent = percent),
            (Charge::Discharging | Charge::Unknown, _) => Plain(format_args!("{} %", percent.0)).say(to),
        }
    }
}

/// Thousandths of a watt-hour as watt-hours: "51.3".
struct WattHours(u32);

impl Say for WattHours {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let tenths = (u64::from(self.0) + 50) / 100;
        Plain(to.locale().decimal(tenths)).say(to)
    }
}

/// What a battery holds and held, and how often it was charged: "51.3 Wh of
/// 57.0 Wh when new, 123 charges".
#[derive(Clone, Copy, Debug)]
pub struct Contents<'a>(pub &'a Battery);

/// The first half of it.
struct Holds<'a>(&'a Battery);

impl Say for Holds<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match (self.0.full_mwh.map(WattHours), self.0.design_mwh.map(WattHours)) {
            (Some(full), Some(design)) => say!(to, "{full} Wh of {design} Wh when new", full = full, design = design),
            (Some(full), None) => say!(to, "{full} Wh", full = full),
            (None, Some(design)) => say!(to, "{design} Wh when new", design = design),
            (None, None) => Word(t!("no values")).say(to),
        }
    }
}

impl Say for Contents<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let battery = self.0;
        match battery.cycles {
            Some(1) => say!(to, "{battery}, 1 charge", battery = Holds(battery)),
            Some(count) => say!(to, "{battery}, {count} charges", battery = Holds(battery), count = Plain(count)),
            None => Holds(battery).say(to),
        }
    }
}

/// What a battery calls itself, and who made it, as far as it says so.
#[derive(Clone, Copy, Debug)]
pub struct MadeBy<'a>(pub &'a Battery);

impl Say for MadeBy<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let Battery { model, maker, .. } = self.0;
        match (model.as_str(), maker.as_str()) {
            ("", "") => Word(t!("of an unknown maker")).say(to),
            (model, "") => Plain(model).say(to),
            ("", maker) => say!(to, "by {maker}", maker = Plain(maker)),
            (model, maker) => say!(to, "{model} by {maker}", model = Plain(model), maker = Plain(maker)),
        }
    }
}

/// Tenths of a degree Celsius, as whole degrees: "41 degrees".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Degrees(pub i32);

impl Degrees {
    /// The nearest whole number of them.
    pub fn whole(self) -> i32 {
        (self.0 + 5).div_euclid(10)
    }
}

impl Say for Degrees {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self.whole() {
            1 => say!(to, "1 degree"),
            degrees => say!(to, "{degrees} degrees", degrees = Plain(degrees)),
        }
    }
}

impl Speed {
    /// It in one word, marked for translation.
    pub const fn word(self) -> &'static str {
        match self {
            Speed::Saving => t!("Saving"),
            Speed::Balanced => t!("Balanced"),
            Speed::Fast => t!("Fast"),
        }
    }
}

impl Status {
    /// One line for the sign in the taskbar, in the language in use.
    pub fn hint(&self) -> String {
        tf!("Battery: {level}", level = shown(&Level(*self)))
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::string::ToString;

    use super::*;

    fn level(percent: impl Into<Option<u8>>, charge: Charge, minutes: Option<u32>) -> Status {
        Status { has_battery: true, percent: percent.into(), charge, minutes, ..Status::default() }
    }

    #[test]
    fn how_full_a_battery_is() {
        let said = |status| Level(status).to_string();
        assert_eq!(said(level(87, Charge::Discharging, Some(200))), "87 %, 3 h 20 min left");
        assert_eq!(said(level(87, Charge::Discharging, None)), "87 %");
        assert_eq!(said(level(40, Charge::Charging, Some(70))), "40 %, charging, 1 h 10 min until full");
        assert_eq!(said(level(40, Charge::Charging, None)), "40 %, charging");
        assert_eq!(said(level(100, Charge::Full, None)), "100 %, plugged in");
        assert_eq!(said(level(80, Charge::Holding, None)), "80 %, plugged in");
        assert_eq!(said(level(80, Charge::Unknown, None)), "80 %");
        assert_eq!(said(Status { is_plugged_in: true, ..level(80, Charge::Unknown, None) }), "80 %, plugged in");
        assert_eq!(said(level(None, Charge::Discharging, Some(5))), "no values");
        assert_eq!(level(100, Charge::Full, None).hint(), "Battery: 100 %, plugged in");
        assert_eq!(Status::default().hint(), "Battery: no values");
    }

    #[test]
    fn a_span_has_hours_and_minutes() {
        let spans = [0, 1, 59, 60, 65, 600].map(|minutes| Span(minutes).to_string());
        assert_eq!(spans, ["1 min", "1 min", "59 min", "1 h", "1 h 5 min", "10 h"]);
    }

    #[test]
    fn what_a_battery_holds() {
        let battery = Battery {
            model: "TESTBAT".to_owned(),
            maker: "DUFFOS".to_owned(),
            is_present: true,
            full_mwh: Some(51_300),
            design_mwh: Some(57_000),
            cycles: Some(123),
            ..Battery::default()
        };
        let said = |battery: &Battery| Contents(battery).to_string();
        assert_eq!(said(&battery), "51.3 Wh of 57.0 Wh when new, 123 charges");
        assert_eq!(said(&Battery { cycles: Some(1), design_mwh: None, ..battery.clone() }), "51.3 Wh, 1 charge");
        assert_eq!(said(&Battery { cycles: None, full_mwh: Some(49_960), ..battery.clone() }), "50.0 Wh of 57.0 Wh when new");
        assert_eq!(said(&Battery { cycles: None, full_mwh: None, ..battery.clone() }), "57.0 Wh when new");
        assert_eq!(said(&Battery { cycles: None, full_mwh: None, design_mwh: None, ..battery.clone() }), "no values");
        assert_eq!(said(&Battery::default()), "no values");

        let made = |model: &str, maker: &str| {
            MadeBy(&Battery { model: model.to_owned(), maker: maker.to_owned(), ..battery.clone() }).to_string()
        };
        assert_eq!([made("A", "B"), made("A", ""), made("", "B"), made("", "")], ["A by B", "A", "by B", "of an unknown maker"]);
    }

    #[test]
    fn a_temperature_is_rounded() {
        let said = [410, 414, 415, 10, 4, 0, -4, -5, -6, -100].map(|tenths| Degrees(tenths).to_string());
        assert_eq!(
            said,
            [
                "41 degrees", "41 degrees", "42 degrees", "1 degree", "0 degrees", "0 degrees", "0 degrees", "0 degrees",
                "-1 degrees", "-10 degrees",
            ]
        );
    }
}
