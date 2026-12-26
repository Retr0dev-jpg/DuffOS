//! Summer time, held against the time zone database: every change of the clocks in
//! every place, for fourteen years.

use duffos_net::places::{PLACES, Place};
use duffos_net::time::{Date, Zone};

const CHANGES: &str = include_str!("changes.txt");
const HOUR: i64 = 3600;

/// What the time zone database has for a line of places.
struct Known {
    names: &'static str,
    /// What the clocks show at the start.
    first: Zone,
    /// The moments of the changes, and what the clocks show from then on.
    changes: Vec<(i64, Zone)>,
}

fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> i64 {
    let date = Date { year, month, day, hour, minute, second: 0 };
    date.to_seconds().unwrap_or_else(|| panic!("there is no {date}"))
}

fn moment(date: &str, time: &str) -> i64 {
    let numbers = |text: &str, sign: char| -> Vec<u16> { text.split(sign).map(|number| number.parse().unwrap()).collect() };
    let (date, time) = (numbers(date, '-'), numbers(time, ':'));
    at(date[0], date[1] as u8, date[2] as u8, time[0] as u8, time[1] as u8)
}

fn known() -> Vec<Known> {
    let mut all: Vec<Known> = Vec::new();
    for line in CHANGES.lines().filter(|line| !line.starts_with('#')) {
        if !line.starts_with(' ') {
            all.push(Known { names: line, first: Zone::UTC, changes: Vec::new() });
            continue;
        }
        let last = all.last_mut().expect("the names come first");
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [first] => last.first = Zone::parse(first).unwrap(),
            changes => {
                for change in changes.chunks(3) {
                    last.changes.push((moment(change[0], change[1]), Zone::parse(change[2]).unwrap()));
                }
            }
        }
    }
    all
}

fn place(name: &str) -> &'static Place {
    Place::find(name).unwrap_or_else(|| panic!("{name} is not offered"))
}

#[test]
fn every_place_changes_its_clocks_when_the_database_says_so() {
    let known = known();
    assert_eq!(known.len(), PLACES.len());
    let mut looked_at = 0;
    for Known { names, first, changes } in &known {
        let place = PLACES.iter().find(|place| place.names == *names).unwrap_or_else(|| panic!("{names}: not offered"));
        assert_eq!(place.has_summer(), !changes.is_empty(), "{names}");
        let start = at(2026, 12, 1, 0, 0);
        let mut before = *first;
        let mut from = start;
        for &(moment, after) in changes {
            // Second by second around it.
            for second in -5..=5 {
                let expected = if second < 0 { before } else { after };
                assert_eq!(place.zone_at(moment + second), expected, "{names}, {second} s after {moment}");
            }
            assert_eq!(place.next_change(from), Some((moment, after)), "{names}");
            assert_eq!(place.next_change(moment - 1), Some((moment, after)), "{names}");
            (before, from) = (after, moment);
            looked_at += 1;
        }
        // And every hour of all the years between.
        let mut changes = changes.iter().peekable();
        let mut shown = *first;
        for utc in (start..at(2040, 12, 31, 0, 0)).step_by(HOUR as usize) {
            while let Some((_, zone)) = changes.next_if(|(moment, _)| *moment <= utc) {
                shown = *zone;
            }
            assert_eq!(place.zone_at(utc), shown, "{names} at {utc}");
        }
    }
    // Two in each of the fourteen years, in the 22 lines that have summer time.
    assert_eq!(looked_at, 22 * 28);
}

#[test]
fn what_a_clock_shows_stands_for_one_moment() {
    for place in &PLACES {
        // Every quarter of an hour of two years, there and back, but for the hour that
        // comes twice: the clock does not say which of the two it is.
        for utc in (at(2027, 1, 1, 0, 0)..at(2029, 1, 1, 0, 0)).step_by(900) {
            let local = utc + place.zone_at(utc).seconds();
            let back = place.utc_of(local);
            assert_eq!(back + place.zone_at(back).seconds(), local, "{}", place.names);
            if back != utc {
                assert!(utc - back <= HOUR && utc > back, "{}: the first of the two", place.names);
                assert_ne!(place.zone_at(back), place.zone_at(utc), "{}", place.names);
            }
        }
    }
}

#[test]
fn the_night_of_a_change_in_rome() {
    let rome = place("Rome");
    // On 28 March 2027 two o'clock is three o'clock.
    assert_eq!(rome.utc_of(at(2027, 3, 28, 1, 59)), at(2027, 3, 28, 0, 59));
    assert_eq!(rome.utc_of(at(2027, 3, 28, 3, 0)), at(2027, 3, 28, 1, 0));
    // Half past two is not there. Whoever says it means half past three.
    let skipped = rome.utc_of(at(2027, 3, 28, 2, 30));
    assert_eq!(skipped + rome.zone_at(skipped).seconds(), at(2027, 3, 28, 3, 30));
    // On 31 October 2027 half past two comes twice, and the first is meant.
    assert_eq!(rome.utc_of(at(2027, 10, 31, 2, 30)), at(2027, 10, 31, 0, 30));
    assert_eq!(rome.zone_at(at(2027, 10, 31, 0, 30)), Zone(120));
    assert_eq!(rome.zone_at(at(2027, 10, 31, 1, 30)), Zone(60));
    assert_eq!(rome.utc_of(at(2027, 10, 31, 3, 0)), at(2027, 10, 31, 2, 0));
}

#[test]
fn both_halves_of_the_earth() {
    let (january, july) = (at(2030, 1, 15, 12, 0), at(2030, 7, 15, 12, 0));
    for (name, in_january, in_july) in [
        ("Rome", 60, 120),
        ("New York", -300, -240),
        ("Nuuk", -120, -60),
        ("Santiago", -180, -240),
        ("Sydney", 660, 600),
        ("Auckland", 780, 720),
        // By half an hour, and by a quarter beside the full one.
        ("Lord Howe Island", 660, 630),
        ("Chatham Islands", 825, 765),
        // No summer time.
        ("Tunis", 60, 60),
        ("Phoenix", -420, -420),
        ("Brisbane", 600, 600),
        ("Kathmandu", 345, 345),
    ] {
        assert_eq!((place(name).zone_at(january).0, place(name).zone_at(july).0), (in_january, in_july), "{name}");
    }
}

#[test]
fn the_last_year_there_is_has_no_next_change() {
    let rome = place("Rome");
    assert_eq!(rome.next_change(at(9999, 12, 31, 0, 0)), None);
    assert_eq!(rome.next_change(i64::MAX), None);
    assert_eq!(rome.zone_at(i64::MAX), Zone(60));
    assert_eq!(place("Tunis").next_change(0), None);
}
