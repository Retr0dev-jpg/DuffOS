//! The places a clock can be set to, and what it shows there.
//!
//! A place stands for a zone and, where the clocks are changed twice a year, for
//! the rules of that ([`crate::summer`]). Several places in one line have both in
//! common. The first of them is the name the choice is kept by.

use duffos_lang::t;

use crate::summer::{self, Summer};
use crate::time::{Date, Zone};

/// Places whose clocks always show the same.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    /// What the clocks show ahead of universal time while there is no summer time.
    pub standard: Zone,
    /// The names of the places, with a comma between them: to be shown with `tr`.
    pub names: &'static str,
    summer: Option<Summer>,
}

const fn all_year(minutes: i32, names: &'static str) -> Place {
    Place { standard: Zone(minutes), names, summer: None }
}

const fn with_summer(minutes: i32, names: &'static str, summer: Summer) -> Place {
    Place { standard: Zone(minutes), names, summer: Some(summer) }
}

/// Every place that is offered, from the one furthest behind universal time to the
/// one furthest ahead. The first name of each line stays what it is: it is in the
/// registry of whoever has chosen it. A line may be taken apart, though, when a
/// country goes another way than the others: every name in it is found.
pub static PLACES: [Place; 54] = [
    all_year(-11 * 60, t!("Pago Pago")),
    all_year(-10 * 60, t!("Honolulu")),
    all_year(-9 * 60 - 30, t!("Marquesas Islands")),
    with_summer(-9 * 60, t!("Anchorage"), summer::NORTH_AMERICA),
    with_summer(-8 * 60, t!("Los Angeles, Tijuana"), summer::NORTH_AMERICA),
    with_summer(-7 * 60, t!("Denver, Salt Lake City"), summer::NORTH_AMERICA),
    all_year(-7 * 60, t!("Phoenix, Vancouver")),
    with_summer(-6 * 60, t!("Chicago, Dallas"), summer::NORTH_AMERICA),
    all_year(-6 * 60, t!("Mexico City, Edmonton")),
    with_summer(-5 * 60, t!("New York, Toronto"), summer::NORTH_AMERICA),
    all_year(-5 * 60, t!("Lima, Bogotá, Winnipeg")),
    with_summer(-4 * 60, t!("Halifax, Bermuda"), summer::NORTH_AMERICA),
    with_summer(-4 * 60, t!("Santiago"), summer::CHILE),
    all_year(-4 * 60, t!("Caracas, La Paz")),
    with_summer(-3 * 60 - 30, t!("St. John's"), summer::NORTH_AMERICA),
    all_year(-3 * 60, t!("Buenos Aires, São Paulo")),
    with_summer(-2 * 60, t!("Nuuk"), summer::EUROPE),
    all_year(-2 * 60, t!("Fernando de Noronha")),
    with_summer(-60, t!("Azores"), summer::EUROPE),
    all_year(-60, t!("Cape Verde")),
    with_summer(0, t!("London, Dublin, Lisbon"), summer::EUROPE),
    all_year(0, t!("Reykjavik, Accra, Casablanca")),
    with_summer(60, t!("Rome, Paris, Berlin, Madrid"), summer::EUROPE),
    all_year(60, t!("Lagos, Algiers, Tunis")),
    with_summer(2 * 60, t!("Athens, Helsinki, Kyiv"), summer::EUROPE),
    with_summer(2 * 60, t!("Cairo"), summer::EGYPT),
    with_summer(2 * 60, t!("Beirut"), summer::LEBANON),
    with_summer(2 * 60, t!("Jerusalem"), summer::ISRAEL),
    all_year(2 * 60, t!("Johannesburg, Tripoli")),
    all_year(3 * 60, t!("Istanbul, Moscow, Nairobi")),
    all_year(3 * 60 + 30, t!("Tehran")),
    all_year(4 * 60, t!("Dubai, Baku, Tbilisi")),
    all_year(4 * 60 + 30, t!("Kabul")),
    all_year(5 * 60, t!("Karachi, Tashkent, Almaty")),
    all_year(5 * 60 + 30, t!("Mumbai, New Delhi, Colombo")),
    all_year(5 * 60 + 45, t!("Kathmandu")),
    all_year(6 * 60, t!("Dhaka, Bishkek")),
    all_year(6 * 60 + 30, t!("Yangon")),
    all_year(7 * 60, t!("Bangkok, Hanoi, Jakarta")),
    all_year(8 * 60, t!("Beijing, Singapore, Perth")),
    all_year(8 * 60 + 45, t!("Eucla")),
    all_year(9 * 60, t!("Tokyo, Seoul")),
    with_summer(9 * 60 + 30, t!("Adelaide"), summer::AUSTRALIA),
    all_year(9 * 60 + 30, t!("Darwin")),
    with_summer(10 * 60, t!("Sydney, Melbourne, Hobart"), summer::AUSTRALIA),
    all_year(10 * 60, t!("Brisbane, Vladivostok")),
    with_summer(10 * 60 + 30, t!("Lord Howe Island"), summer::LORD_HOWE),
    all_year(11 * 60, t!("Honiara, Nouméa")),
    with_summer(11 * 60, t!("Norfolk Island"), summer::AUSTRALIA),
    with_summer(12 * 60, t!("Auckland"), summer::NEW_ZEALAND),
    all_year(12 * 60, t!("Suva")),
    with_summer(12 * 60 + 45, t!("Chatham Islands"), summer::CHATHAM),
    all_year(13 * 60, t!("Apia, Nuku'alofa")),
    all_year(14 * 60, t!("Kiritimati")),
];

impl Place {
    /// The name the place is kept by.
    pub fn name(&self) -> &'static str {
        self.names.split(", ").next().unwrap_or(self.names)
    }

    /// The place with this name. Capital letters are like small ones.
    pub fn find(name: &str) -> Option<&'static Place> {
        let name = name.trim();
        PLACES.iter().find(|place| place.names.split(", ").any(|one| one.eq_ignore_ascii_case(name)))
    }

    /// Whether the clocks are changed there.
    pub const fn has_summer(&self) -> bool {
        self.summer.is_some()
    }

    /// What the clocks show ahead of universal time at a moment, which is given in
    /// seconds since 1970.
    pub fn zone_at(&self, utc: i64) -> Zone {
        self.summer.map_or(self.standard, |summer| summer.zone_at(self.standard, utc))
    }

    /// What the clocks show ahead of universal time in summer. Where they are never changed that
    /// is what they always show.
    pub fn in_summer(&self) -> Zone {
        self.summer.map_or(self.standard, |summer| summer.ahead_of(self.standard))
    }

    /// The moment at which the clocks show `local`, a date and a time of day in
    /// seconds since 1970. In the hour that they show twice, when they are put back,
    /// it is the first time. The hour that they leave out is taken for the one that
    /// comes in its place.
    pub fn utc_of(&self, local: i64) -> i64 {
        // Further ahead comes first.
        let summer = self.summer.map(|summer| local - summer.ahead_of(self.standard).seconds());
        summer.filter(|&utc| self.zone_at(utc) != self.standard).unwrap_or(local - self.standard.seconds())
    }

    /// When the clocks change next after a moment, and what they show from then on.
    /// `None` where they never do.
    pub fn next_change(&self, utc: i64) -> Option<(i64, Zone)> {
        self.summer.and_then(|summer| summer.next_change(self.standard, utc))
    }

    /// The day on which people there change their clocks next, for them to read, and whether
    /// summer time begins then. A summer that ends at midnight ends on the day before.
    pub fn next_change_day(&self, utc: i64) -> Option<(Date, bool)> {
        let (change, zone) = self.next_change(utc)?;
        let begins = zone != self.standard;
        let shown = if begins { change + self.standard.seconds() } else { change - 1 + self.zone_at(change - 1).seconds() };
        Date::from_seconds(shown).map(|day| (day, begins))
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn a_place_says_what_it_has_in_summer_on_any_day() {
        let in_summer = |name| Place::find(name).map(Place::in_summer);
        assert_eq!(in_summer("Rome"), Some(Zone(120)));
        assert_eq!(in_summer("Azores"), Some(Zone::UTC));
        assert_eq!(in_summer("Phoenix"), Some(Zone(-7 * 60)));
    }

    #[test]
    fn every_line_can_be_stored_and_shown() {
        for place in &PLACES {
            assert_eq!(Zone::parse(&place.standard.to_string()), Some(place.standard));
            assert_eq!(place.standard.0 % 15, 0, "{}", place.names);
            // A row of a list has room for so much.
            assert!((1..=30).contains(&place.names.chars().count()), "{}", place.names);
            // The name it is kept by can be typed on every keyboard, and is no zone.
            assert!(place.name().is_ascii(), "{}", place.name());
            assert_eq!(Zone::parse(place.name()), None);
            assert_eq!(Place::find(place.name()), Some(place));
        }
    }

    #[test]
    fn they_stand_from_west_to_east_and_each_place_once() {
        assert!(PLACES.is_sorted_by_key(|place| place.standard));
        let mut names: alloc::vec::Vec<&str> = PLACES.iter().flat_map(|place| place.names.split(", ")).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn a_place_is_found_by_any_of_its_names() {
        let rome = Place::find("Rome").unwrap();
        assert_eq!(Place::find("madrid"), Some(rome));
        assert_eq!(Place::find(" BERLIN "), Some(rome));
        assert_eq!(Place::find("Nouméa").map(Place::name), Some("Honiara"));
        for wrong in ["", "Rom", "Rome, Paris", "+01:00", "automatic"] {
            assert_eq!(Place::find(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn the_day_of_the_next_change_is_the_one_people_know() {
        let at = |year, month, day| Date { year, month, day, ..Date::default() }.to_seconds().unwrap();
        for (name, after, day, begins) in [
            ("Rome", at(2026, 12, 26), (2027, 3, 28), true),
            ("Rome", at(2027, 4, 1), (2027, 10, 31), false),
            ("New York", at(2027, 4, 1), (2027, 11, 7), false),
            // It is still the day before in Greenwich.
            ("Sydney", at(2027, 4, 5), (2027, 10, 3), true),
            ("Sydney", at(2026, 12, 26), (2027, 4, 4), false),
            // At midnight, when one day ends and the next begins.
            ("Cairo", at(2027, 1, 1), (2027, 4, 30), true),
            ("Cairo", at(2027, 6, 1), (2027, 10, 28), false),
            ("Santiago", at(2027, 1, 1), (2027, 4, 3), false),
        ] {
            let (found, starts) = Place::find(name).unwrap().next_change_day(after).unwrap();
            assert_eq!((found.year, found.month, found.day), day, "{name}");
            assert_eq!(starts, begins, "{name}");
        }
        assert_eq!(Place::find("Tunis").unwrap().next_change_day(0), None);
    }
}
