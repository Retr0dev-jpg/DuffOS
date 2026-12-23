//! The zones a clock can be set to, each with places people know.
//!
//! What stands here is the time of the place while there is no summer time. The
//! system has no rules for that yet: whoever lives where the clocks are changed
//! chooses the next hour for the summer.

use duffos_lang::t;

use crate::time::Zone;

/// Every zone that is offered, from the one furthest behind universal time to
/// the one furthest ahead, with the names of a few places: to be shown with
/// `tr`.
pub const ZONES: [(Zone, &str); 37] = [
    (Zone(-11 * 60), t!("Pago Pago")),
    (Zone(-10 * 60), t!("Honolulu")),
    (Zone(-9 * 60 - 30), t!("Marquesas Islands")),
    (Zone(-9 * 60), t!("Anchorage")),
    (Zone(-8 * 60), t!("Los Angeles, Vancouver")),
    (Zone(-7 * 60), t!("Denver, Phoenix")),
    (Zone(-6 * 60), t!("Chicago, Mexico City")),
    (Zone(-5 * 60), t!("New York, Toronto, Lima")),
    (Zone(-4 * 60), t!("Halifax, Caracas, Santiago")),
    (Zone(-3 * 60 - 30), t!("St. John's")),
    (Zone(-3 * 60), t!("São Paulo, Buenos Aires")),
    (Zone(-2 * 60), t!("Nuuk, Fernando de Noronha")),
    (Zone(-60), t!("Azores, Cape Verde")),
    (Zone(0), t!("London, Dublin, Lisbon")),
    (Zone(60), t!("Rome, Paris, Berlin, Madrid")),
    (Zone(2 * 60), t!("Athens, Helsinki, Cairo")),
    (Zone(3 * 60), t!("Istanbul, Moscow, Nairobi")),
    (Zone(3 * 60 + 30), t!("Tehran")),
    (Zone(4 * 60), t!("Dubai, Baku, Tbilisi")),
    (Zone(4 * 60 + 30), t!("Kabul")),
    (Zone(5 * 60), t!("Karachi, Tashkent, Almaty")),
    (Zone(5 * 60 + 30), t!("Mumbai, New Delhi, Colombo")),
    (Zone(5 * 60 + 45), t!("Kathmandu")),
    (Zone(6 * 60), t!("Dhaka, Bishkek")),
    (Zone(6 * 60 + 30), t!("Yangon")),
    (Zone(7 * 60), t!("Bangkok, Hanoi, Jakarta")),
    (Zone(8 * 60), t!("Beijing, Singapore, Perth")),
    (Zone(8 * 60 + 45), t!("Eucla")),
    (Zone(9 * 60), t!("Tokyo, Seoul")),
    (Zone(9 * 60 + 30), t!("Adelaide, Darwin")),
    (Zone(10 * 60), t!("Sydney, Melbourne, Brisbane")),
    (Zone(10 * 60 + 30), t!("Lord Howe Island")),
    (Zone(11 * 60), t!("Nouméa, Honiara")),
    (Zone(12 * 60), t!("Auckland, Suva")),
    (Zone(12 * 60 + 45), t!("Chatham Islands")),
    (Zone(13 * 60), t!("Apia, Nuku'alofa")),
    (Zone(14 * 60), t!("Kiritimati")),
];

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn every_zone_is_one_that_can_be_stored() {
        for (zone, places) in ZONES {
            assert_eq!(Zone::parse(&zone.to_string()), Some(zone));
            assert_eq!(zone.0 % 15, 0, "{zone}");
            // A row of a list has room for so much.
            assert!((1..=30).contains(&places.chars().count()), "{places}");
        }
    }

    #[test]
    fn they_stand_from_west_to_east_and_each_place_once() {
        assert!(ZONES.is_sorted_by(|(one, _), (other, _)| one < other));
        let mut places: alloc::vec::Vec<&str> = ZONES.iter().flat_map(|(_, places)| places.split(", ")).collect();
        let count = places.len();
        places.sort_unstable();
        places.dedup();
        assert_eq!(places.len(), count);
    }
}
