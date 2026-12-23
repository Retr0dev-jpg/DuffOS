//! Which backups stay, and what goes with the others.

use super::*;
use crate::keep;

fn at(text: &str) -> Timestamp {
    let mut numbers = text.split(['-', ' ', ':']).map(|part| part.parse::<u16>().unwrap());
    let year = numbers.next().unwrap();
    let mut small = || numbers.next().unwrap_or(0) as u8;
    Timestamp { year, month: small(), day: small(), hour: small(), minute: small(), second: 0 }
}

/// The ones that stay, of these.
fn kept(made: &[&str], now: &str) -> Vec<String> {
    let times: Vec<Timestamp> = made.iter().map(|text| at(text)).collect();
    made.iter().zip(keep(&times, at(now))).filter(|(_, keep)| *keep).map(|(text, _)| text.to_string()).collect()
}

#[test]
fn all_of_a_week_one_of_each_week_and_one_of_each_month_stay() {
    // The 23rd of December 2026 is a Wednesday.
    let now = "2026-12-23 12:00";
    assert_eq!(kept(&["2026-12-16 12:00", "2026-12-16 18:00", "2026-12-20", "2026-12-23 11:00"], now).len(), 4);
    // Sundays end a week.
    let weeks = ["2026-12-07", "2026-12-13 23:00", "2026-12-14", "2026-12-15", "2026-12-16 11:59", "2026-12-23"];
    assert_eq!(kept(&weeks, now), ["2026-12-13 23:00", "2026-12-16 11:59", "2026-12-23"]);
    let months = ["2025-10-01", "2025-10-31", "2026-09-30", "2026-10-01", "2026-10-20", "2026-10-27", "2026-10-28 13:00", "2026-12-23"];
    // The 28th is eight weeks ago to the hour, and stands for its week; before it the
    // month counts, for which there is a later one.
    assert_eq!(kept(&months, now), ["2025-10-31", "2026-09-30", "2026-10-28 13:00", "2026-12-23"]);
}

#[test]
fn the_last_one_and_what_the_clock_cannot_explain_stay() {
    assert_eq!(kept(&["2020-01-01", "2020-01-02"], "2026-12-23"), ["2020-01-02"]);
    // The clock was in the future once, or is in the past now.
    assert_eq!(kept(&["2030-01-01", "2030-01-02", "2026-12-01"], "2026-12-23").len(), 3);
    assert_eq!(kept(&["2026-12-01", "2026-12-02"], "1980-01-01").len(), 2);
    assert_eq!(keep(&[], at("2026-12-23")), Vec::<bool>::new());
    // A time that is none.
    let never = Timestamp { year: 0, month: 0, day: 0, hour: 0, minute: 0, second: 0 };
    assert_eq!(keep(&[at("2026-01-01"), at("2026-01-02")], never), [true, true]);
}

#[test]
fn doing_it_every_day_leaves_the_same_as_doing_it_once() {
    let start = NOW - 500 * DAY;
    let mut daily: Vec<Timestamp> = Vec::new();
    let mut all: Vec<Timestamp> = Vec::new();
    let once = |made: &[Timestamp], now: i64| -> Vec<Timestamp> {
        made.iter().zip(keep(made, moment(now))).filter(|(_, keep)| *keep).map(|(time, _)| *time).collect()
    };
    for day in 0..500 {
        let now = start + day * DAY;
        daily.push(moment(now));
        all.push(moment(now));
        daily = once(&daily, now);
        assert!(daily.len() <= 8 + 8 + 1 + day as usize / 28 + 1, "{} on day {day}", daily.len());
    }
    // Weeks and months do not end together, so some of the ones that a month would keep
    // are gone by the time it is asked for. But no month is without one.
    let months = |made: &[Timestamp]| made.iter().map(|time| (time.year, time.month)).collect::<BTreeSet<_>>();
    assert_eq!(months(&daily), months(&all));
    let last = start + 499 * DAY;
    assert!(once(&all, last).iter().rev().take(15).eq(daily.iter().rev().take(15)));
}

#[test]
fn old_backups_go_with_the_pieces_that_only_they_have() {
    let mut volume = Memory::default();
    let mut sources: Vec<(Name, Memory)> = Vec::new();
    let mut rng = Rng::new(60);
    for day in 0..40 {
        let mut source = files();
        // Something that is there on this day only, and something of ten days.
        source.put("/Home/today", &rng.bytes(500), NOW + day * DAY - 60);
        source.put("/Home/these days", &Rng::new(day as u64 / 10).bytes(700), NOW + day * DAY - 60);
        let name = back_up(&mut source, &mut volume, NOW + day * DAY).unwrap().name;
        sources.push((name, source));
    }
    let now = moment(NOW + 40 * DAY);
    let room = |volume: &mut Memory| pieces(volume).all().map(|(_, bytes)| bytes).sum::<u64>();
    let before = room(&mut volume);
    let removed = open(&mut volume).thin(now).unwrap();
    assert_eq!(removed.pieces, removed.names.len() as u64);
    assert_eq!(removed.bytes, 500 * removed.pieces);
    assert_eq!(before - room(&mut volume), removed.bytes);
    let left = open(&mut volume).snapshots().unwrap();
    assert_eq!((left.len(), left.len() + removed.names.len()), (12, 40));
    assert_is_tidy(&mut volume, &left);
    for (name, source) in sources.iter().filter(|(name, _)| left.contains(name)) {
        assert_gives_back(&mut volume, *name, source);
    }
    // There is nothing more to do, and nothing is touched.
    let changes = volume.changes();
    assert_eq!(open(&mut volume).thin(now).unwrap(), crate::Removed::default());
    assert_eq!(volume.changes(), changes);
}

#[test]
fn a_damaged_backup_does_not_stand_for_its_week() {
    let mut volume = Memory::default();
    // Three of one week, long ago; the last one is damaged.
    let days: Vec<Name> = (0..3).map(|day| back_up(&mut files(), &mut volume, NOW + (day - 25) * DAY).unwrap().name).collect();
    let newest = back_up(&mut files(), &mut volume, NOW).unwrap().name;
    let path = format!("{HERE}/snapshots/{}.txt", days[2]);
    let list = volume.get(&path).unwrap().to_vec();
    volume.state.set_data(&path, &list[..list.len() - 20]);
    let removed = open(&mut volume).thin(moment(NOW + 60)).unwrap();
    // The good one that is last stays, and the damaged one as well, because it is the
    // last of all.
    assert_eq!(removed.names, [days[0]]);
    assert_eq!(open(&mut volume).snapshots().unwrap(), [days[1], days[2], newest]);
}

#[test]
fn removing_makes_room_on_a_volume_that_is_full_to_the_last_byte() {
    let mut volume = Memory::default();
    let mut source = files();
    let old = back_up(&mut source, &mut volume, NOW).unwrap().name;
    source.state.delete("/Home/Pictures");
    let new = back_up(&mut source, &mut volume, NOW + DAY).unwrap().name;
    volume.fails = memory::Fails::Once(volume.changes(), duffos_fs::FsError::NoSpace);
    let removed = open(&mut volume).remove(&[old]).unwrap();
    assert_eq!((removed.names, removed.pieces), (vec![old], 6));
    assert_is_tidy(&mut volume, &[new]);
    // One that is not there is no reason for anything.
    let changes = volume.changes();
    assert_eq!(open(&mut volume).remove(&[old]).unwrap(), crate::Removed::default());
    assert_eq!(volume.changes(), changes);
}
