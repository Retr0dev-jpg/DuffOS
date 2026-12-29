//! Batteries, temperatures, brightness, rest and sleep, with the numbers that
//! real firmware is known to give, right and wrong.

use super::asm::*;
use super::*;
use crate::code::op;
use crate::testing::FakeHost;
use crate::{
    Battery, BatteryWatch, Charge, Cooling, Enter, Fault, Happened, IdleState, LowBattery, Role, SleepType, Space, Total, Wake, Zone, ZoneLimits, celsius, meaning, together,
};

const UNKNOWN: u64 = 0xffff_ffff;

fn numbers(numbers: &[u64]) -> Vec<Bytes> {
    numbers.iter().map(|&number| int(number)).collect()
}

fn list(elements: &[Bytes]) -> Bytes {
    package(&elements.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

/// What `_BIF` answers: unit, capacity when new, capacity now, technology,
/// voltage, warning, low, and two steps of its scale.
fn bif(first: [u64; 9], called: [&str; 4]) -> Bytes {
    list(&[numbers(&first), called.iter().map(|word| text(word)).collect()].concat())
}

fn device_with(objects: &[(&str, Bytes)]) -> Bench {
    let objects: Vec<Bytes> = objects.iter().map(|(called, value)| def_name(called, value)).collect();
    Bench::new(&[&device("BAT0", &[&objects.concat()])])
}

fn battery(objects: &[(&str, Bytes)]) -> Result<Battery, Why> {
    let mut bench = device_with(objects);
    let device = bench.machine.find("BAT0").unwrap();
    bench.machine.battery(&mut bench.host, device).map_err(|error| error.why)
}

/// One of 57 Wh when new and 51.3 Wh now, at 87 %, which gives 8.5 W.
const GOOD: [u64; 9] = [0, 57_000, 51_300, 1, 11_520, 2_565, 200, 1, 1];
const NAMES: [&str; 4] = ["TESTBAT", "4711", "LION", "DUFFOS"];
const DISCHARGING: [u64; 4] = [1, 8_500, 44_631, 11_100];

#[test]
fn a_battery_says_how_full_it_is() {
    let found = battery(&[("_BIF", bif(GOOD, NAMES)), ("_BST", list(&numbers(&DISCHARGING)))]).unwrap();
    assert_eq!((found.name.as_str(), found.model.as_str(), found.maker.as_str()), ("BAT0", "TESTBAT", "DUFFOS"));
    assert!(found.present && !found.critical);
    assert_eq!((found.state, found.percent), (Charge::Discharging, Some(87)));
    assert_eq!((found.design_mwh, found.full_mwh, found.remaining_mwh), (Some(57_000), Some(51_300), Some(44_631)));
    assert_eq!((found.rate_mw, found.voltage_mv, found.cycles), (Some(8_500), Some(11_100), None));
    assert_eq!((found.warning_mwh, found.low_mwh), (Some(2_565), Some(200)));
}

#[test]
fn the_longer_description_comes_first() {
    // Revision, then as above with 123 charges and five more numbers.
    let first = [0, 0, 57_000, 50_000, 1, 11_520, 2_500, 200, 123, 80_000, 1000, 1000, 10, 10, 1, 1];
    let bix = list(&[numbers(&first), NAMES.iter().map(|word| text(word)).collect(), numbers(&[1])].concat());
    let state = ("_BST", list(&numbers(&DISCHARGING)));
    let found = battery(&[("_BIX", bix), ("_BIF", bif(GOOD, NAMES)), state.clone()]).unwrap();
    assert_eq!((found.cycles, found.full_mwh, found.model.as_str(), found.maker.as_str()), (Some(123), Some(50_000), "TESTBAT", "DUFFOS"));
    // One that says nothing of use, one that is something else, one that is
    // cut off: the short one is asked then.
    for useless in [list(&numbers(&[0, 0, UNKNOWN, UNKNOWN, 1, 11_520])), int(0), list(&[]), list(&numbers(&[0, 0]))] {
        let found = battery(&[("_BIX", useless), ("_BIF", bif(GOOD, NAMES)), state.clone()]).unwrap();
        assert_eq!((found.full_mwh, found.percent), (Some(51_300), Some(87)));
    }
    assert_eq!(battery(&[("_BIX", int(0)), state]), Err(Why::WrongKind { wanted: "a package", found: "a number" }));
}

#[test]
fn charge_is_turned_into_energy() {
    // 4,950 mAh when new at 11.52 V; the voltage of the moment does not count.
    let amperes = [1, 4_950, 4_454, 1, 11_520, 223, 17, 1, 1];
    let found = battery(&[("_BIF", bif(amperes, NAMES)), ("_BST", list(&numbers(&[1, 738, 3_874, 11_100])))]).unwrap();
    assert_eq!((found.design_mwh, found.full_mwh, found.remaining_mwh, found.rate_mw), (Some(57_024), Some(51_310), Some(44_628), Some(8_501)));
    assert_eq!(found.percent, Some(86));
    // Without the first the second has to do, and without any there is no
    // energy, but still a part of the whole.
    let amperes = [1, 4_950, 4_454, 1, UNKNOWN, 223, 17, 1, 1];
    let found = battery(&[("_BIF", bif(amperes, NAMES)), ("_BST", list(&numbers(&[1, 738, 3_874, 10_000])))]).unwrap();
    assert_eq!((found.full_mwh, found.rate_mw, found.percent), (Some(44_540), Some(7_380), Some(86)));
    let found = battery(&[("_BIF", bif(amperes, NAMES)), ("_BST", list(&numbers(&[1, 738, 3_874, 0])))]).unwrap();
    assert_eq!((found.full_mwh, found.rate_mw, found.voltage_mv, found.percent), (None, None, None, Some(86)));
    // A unit that nobody knows.
    let unit = [2, 4_950, 4_454, 1, 11_520, 223, 17, 1, 1];
    let found = battery(&[("_BIF", bif(unit, NAMES)), ("_BST", list(&numbers(&[1, 738, 3_874, 11_000])))]).unwrap();
    assert_eq!((found.full_mwh, found.rate_mw, found.percent), (None, None, Some(86)));
}

#[test]
fn a_rate_below_zero_is_one() {
    let rate = |unit: u64, rate: u64| {
        let facts = [unit, 5_000, 5_000, 1, 10_000, 0, 0, 1, 1];
        battery(&[("_BIF", bif(facts, NAMES)), ("_BST", list(&numbers(&[1, rate, 2_500, 10_000])))]).unwrap().rate_mw
    };
    // 1,500 mA are 15 W, measured with 16 bits or with 32.
    assert_eq!((rate(1, 1_500), rate(1, 0xfa24), rate(1, 0xffff_fa24)), (Some(15_000), Some(15_000), Some(15_000)));
    // Watts can have so many.
    assert_eq!((rate(0, 45_000), rate(0, 0xffff_fa24), rate(0, UNKNOWN)), (Some(45_000), Some(1_500), None));
    assert_eq!((rate(0, 0), rate(1, 0x8000_0000)), (Some(0), None));
}

#[test]
fn what_a_battery_does_not_know_is_not_known() {
    let state = |state: &[u64]| battery(&[("_BIF", bif(GOOD, NAMES)), ("_BST", list(&numbers(state)))]).unwrap();
    // More than full is full; less than full with nothing happening is held.
    assert_eq!((state(&[0, 0, 60_000, 12_000]).percent, state(&[0, 0, 60_000, 12_000]).state), (Some(100), Charge::Full));
    assert_eq!((state(&[0, 0, 41_040, 12_000]).percent, state(&[0, 0, 41_040, 12_000]).state), (Some(80), Charge::Holding));
    assert_eq!(state(&[2, 30_000, 41_040, 12_000]).state, Charge::Charging);
    assert_eq!(state(&[3, 30_000, 41_040, 12_000]).state, Charge::Discharging);
    let nearly_empty = state(&[5, 8_000, 0, 9_000]);
    assert_eq!((nearly_empty.state, nearly_empty.critical, nearly_empty.percent), (Charge::Discharging, true, Some(0)));
    // Many hold more than they say they do when they are new. How full they are goes
    // by what they hold.
    let mut generous = GOOD;
    generous[2] = 60_000;
    let found = battery(&[("_BIF", bif(generous, NAMES)), ("_BST", list(&numbers(&[1, 8_500, 45_000, 12_000])))]).unwrap();
    assert_eq!((found.design_mwh, found.full_mwh, found.percent), (Some(57_000), Some(60_000), Some(75)));
    // The numbers that stand for "I do not know", with 32 bits and with 64.
    for nothing in [UNKNOWN, u64::MAX] {
        let found = state(&[1, nothing, nothing, nothing]);
        assert_eq!((found.state, found.percent, found.rate_mw, found.remaining_mwh, found.voltage_mv), (Charge::Discharging, None, None, None, None));
        assert_eq!(found.full_mwh, Some(51_300));
        assert_eq!(state(&[nothing, 0, 41_040, 12_000]).state, Charge::Unknown);
    }
    // Too short, and with a text where a number belongs.
    let short = state(&[1, 8_500]);
    assert_eq!((short.state, short.rate_mw, short.percent, short.voltage_mv), (Charge::Discharging, Some(8_500), None, None));
    assert_eq!(state(&[]).state, Charge::Unknown);
    let texts = battery(&[("_BIF", bif(GOOD, NAMES)), ("_BST", list(&[int(1), text("8500"), text("44631"), int(12_000)]))]).unwrap();
    assert_eq!((texts.rate_mw, texts.percent, texts.voltage_mv), (None, None, Some(12_000)));
    // What it holds now is not known, or nothing: it is taken for new.
    for full in [UNKNOWN, 0] {
        let mut facts = GOOD;
        facts[2] = full;
        let found = battery(&[("_BIF", bif(facts, NAMES)), ("_BST", list(&numbers(&DISCHARGING)))]).unwrap();
        assert_eq!((found.full_mwh, found.percent), (Some(57_000), Some(78)));
        facts[1] = full;
        let found = battery(&[("_BIF", bif(facts, NAMES)), ("_BST", list(&numbers(&DISCHARGING)))]).unwrap();
        assert_eq!((found.full_mwh, found.percent, found.remaining_mwh), (None, None, Some(44_631)));
    }
    // Names that nobody can read.
    let strange = battery(&[
        ("_BIF", list(&[numbers(&GOOD), vec![buffer(b"  SR \x01Real\0rest"), text(""), int(5), text(&"X".repeat(100))]].concat())),
        ("_BST", list(&numbers(&DISCHARGING))),
    ]);
    let strange = strange.unwrap();
    assert_eq!((strange.model.as_str(), strange.maker.len()), ("SR Real", 32));
}

#[test]
fn a_battery_can_be_away_or_fail() {
    let good = |status: u64| [("_STA", int(status)), ("_BIF", bif(GOOD, NAMES)), ("_BST", list(&numbers(&DISCHARGING)))];
    let away = battery(&good(0xf)).unwrap();
    assert_eq!(away, Battery { name: "BAT0".into(), ..Battery::default() });
    assert_eq!((battery(&good(0x1f)).unwrap().percent, battery(&good(0)).unwrap().present), (Some(87), false));
    // It is there, and says nothing.
    let silent = battery(&[]).unwrap();
    assert_eq!((silent.present, silent.percent, silent.state), (true, None, Charge::Unknown));
    assert_eq!(battery(&[("_BST", int(1))]), Err(Why::WrongKind { wanted: "a package", found: "a number" }));
    // Taken out, and put in again: nothing is left of what was measured.
    let mut bench = device_with(&good(0x1f));
    let device = bench.machine.find("BAT0").unwrap();
    let mut found = bench.machine.battery(&mut bench.host, device).unwrap();
    let whole = found.clone();
    for (status, there) in [(0xf, false), (0x1f, true)] {
        bench.load(&[&store(&int(status), &name("\\BAT0._STA"))]);
        bench.machine.measure_battery(&mut bench.host, device, &mut found).unwrap();
        assert_eq!((found.present, found.percent, found.rate_mw), (there, there.then_some(87), there.then_some(8_500)));
    }
    assert_eq!(found, whole);
    // One that was not there from the beginning, and has come since.
    let mut late = Battery { name: "BAT0".into(), ..Battery::default() };
    bench.machine.measure_battery(&mut bench.host, device, &mut late).unwrap();
    assert_eq!(late, whole);
    // Gone: nothing of it is known any more, not even what it once held.
    bench.load(&[&store(&int(0), &name("\\BAT0._STA"))]);
    bench.machine.measure_battery(&mut bench.host, device, &mut late).unwrap();
    assert_eq!(late, Battery { name: "BAT0".into(), ..Battery::default() });
    bench.load(&[&store(&int(0x1f), &name("\\BAT0._STA"))]);
    // It fails in the middle: old numbers are not shown as new ones.
    bench.load(&[&store(&text("none"), &op(op::INDEX, &[&name("\\BAT0._BST"), &int(2), NOWHERE])), &op(op::COPY_OBJECT, &[ONE, &name("\\BAT0._BST")])]);
    assert!(bench.machine.measure_battery(&mut bench.host, device, &mut found).is_err());
    assert_eq!((found.present, found.percent, found.state), (true, None, Charge::Unknown));
}

#[test]
fn a_battery_that_fails_once_is_known_the_next_time() {
    // What it holds, and whether it is there, is in the embedded controller.
    let mut bench = Bench::new(&[
        &region("ERAM", 3, ZERO, &int(255)),
        &fields("ERAM", BYTE, &[&named("STAT", 8), &named("FULL", 16)]),
        &region("OTHR", 0, ZERO, &int(255)),
        &fields("OTHR", BYTE, &[&named("SURE", 8)]),
        &device("BAT0", &[
            &method("_STA", 0, &[&when(&name("SURE"), &[&give(&name("SURE"))]), &give(&name("STAT"))]),
            &method("_BIF", 0, &[&store(&name("FULL"), &local(0)), &give(&package(&[ZERO, &int(50_000), &local(0), ONE, &int(11_100)]))]),
            &def_name("_BST", &package(&[ONE, &int(8_000), &int(20_000), &int(11_000)])),
        ]),
    ]);
    let device = bench.machine.find("BAT0").unwrap();
    bench.host.set(Space::EmbeddedControl, 0, 1, 0xf);
    bench.host.set(Space::EmbeddedControl, 1, 2, 40_000);
    let mut battery = bench.machine.battery(&mut bench.host, device).unwrap();
    assert!(!battery.present);
    // It is put in, and the controller does not answer when it is asked how
    // much goes in.
    let known = |battery: &Battery| (battery.present, battery.percent, battery.full_mwh);
    bench.host.set(Space::Memory, 0, 1, 0x1f);
    bench.host.faults.push((Space::EmbeddedControl, Fault::TimedOut));
    assert!(bench.machine.measure_battery(&mut bench.host, device, &mut battery).is_err());
    assert_eq!(known(&battery), (true, None, None));
    bench.host.faults.clear();
    bench.machine.measure_battery(&mut bench.host, device, &mut battery).unwrap();
    assert_eq!(known(&battery), (true, Some(50), Some(40_000)));
    // Nobody can say whether it is there: that is an error, and it has not
    // been taken out.
    bench.host.set(Space::Memory, 0, 1, 0);
    bench.host.faults.push((Space::EmbeddedControl, Fault::TimedOut));
    assert!(bench.machine.measure_battery(&mut bench.host, device, &mut battery).is_err());
    assert_eq!(known(&battery), (true, None, Some(40_000)));
}

/// One that is at so many of a hundred watt-hours.
fn at(state: Charge, remaining: u32, rate: Option<u32>) -> Battery {
    Battery {
        present: true,
        state,
        percent: Some((remaining / 1000) as u8),
        remaining_mwh: Some(remaining),
        full_mwh: Some(100_000),
        rate_mw: rate,
        ..Battery::default()
    }
}

#[test]
fn several_batteries_are_one() {
    use Charge::{Charging, Discharging, Full, Holding, Unknown};
    let total = |batteries: &[Battery]| {
        let Total { percent, state, minutes } = together(batteries);
        (percent, state, minutes)
    };
    assert_eq!(total(&[]), (None, Unknown, None));
    assert_eq!(total(&[Battery::default()]), (None, Unknown, None));
    assert_eq!(total(&[at(Discharging, 40_000, Some(10_000))]), (Some(40), Discharging, Some(240)));
    assert_eq!(total(&[at(Charging, 40_000, Some(60_000))]), (Some(40), Charging, Some(60)));
    // One is emptied after the other, and the time is for both.
    assert_eq!(total(&[at(Holding, 100_000, Some(0)), at(Discharging, 20_000, Some(20_000))]), (Some(60), Discharging, Some(360)));
    assert_eq!(total(&[at(Full, 100_000, None), at(Charging, 60_000, Some(20_000))]), (Some(80), Charging, Some(120)));
    assert_eq!((total(&[at(Full, 100_000, None), at(Full, 100_000, None)]).1, total(&[at(Full, 100_000, None), at(Holding, 80_000, None)]).1), (Full, Holding));
    // Nobody knows how fast, or nothing goes on, or it would take a week.
    for rate in [None, Some(0), Some(100)] {
        assert_eq!(total(&[at(Discharging, 40_000, rate)]).2, None);
    }
    // Above an hour in steps of five minutes.
    let minutes = |rate| total(&[at(Discharging, 10_000, Some(rate))]).2;
    assert_eq!((minutes(10_100), minutes(9_000), minutes(8_900)), (Some(59), Some(65), Some(65)));
    // One alone is as full as it says itself, whatever the energy was rounded
    // to.
    let odd = Battery { percent: Some(87), remaining_mwh: Some(48_332), full_mwh: Some(55_556), ..at(Discharging, 0, None) };
    assert_eq!(total(&[odd, Battery::default()]).0, Some(87));
    // One whose energy is not known counts as much as another.
    let strange = Battery { remaining_mwh: None, full_mwh: None, ..at(Discharging, 20_000, None) };
    assert_eq!(total(&[strange, at(Discharging, 60_000, Some(60_000))]), (Some(40), Discharging, Some(60)));
}

#[test]
fn without_the_plug_a_battery_is_being_emptied() {
    use Charge::{Charging, Discharging, Full, Holding, Unknown};
    let all = [Unknown, Discharging, Charging, Full, Holding];
    let with = |plug| all.map(|state| Total { state, percent: Some(3), minutes: None }.with_plug(plug).state);
    assert_eq!(with(None), all);
    // One that is filled is filled by something, whatever the plug says.
    assert_eq!(with(Some(false)), [Discharging, Discharging, Charging, Discharging, Discharging]);
    // A plug that is too weak lets a battery run empty.
    assert_eq!(with(Some(true)), [Holding, Discharging, Charging, Full, Holding]);
    // No battery is none.
    for plug in [None, Some(false), Some(true)] {
        assert_eq!(together(&[]).with_plug(plug), Total::default());
    }
    // So the user hears of one that says that it does nothing.
    let mut watch = BatteryWatch::default();
    let held = Total { state: Holding, percent: Some(3), minutes: None };
    assert_eq!([held, held].map(|total| watch.step(&total.with_plug(Some(true)))), [None, None]);
    assert_eq!([held, held].map(|total| watch.step(&total.with_plug(Some(false)))), [None, Some(LowBattery::ShutDown)]);
}

#[test]
fn the_user_hears_once_that_a_battery_is_nearly_empty() {
    use LowBattery::{AlmostEmpty, Low, ShutDown, ShutDownNow};
    let total = |state, percent| Total { state, percent, minutes: None };
    let mut watch = BatteryWatch::default();
    let mut told = Vec::new();
    for percent in (0..=12).rev().flat_map(|percent| [percent; 3]) {
        told.extend(watch.step(&total(Charge::Discharging, Some(percent))).map(|notice| (percent, notice)));
    }
    assert_eq!(told, [(10, Low), (5, AlmostEmpty), (3, ShutDown), (1, ShutDownNow)]);
    // Plugged in and out again: once more, and from where it is.
    assert_eq!(watch.step(&total(Charge::Charging, Some(1))), None);
    let step = |watch: &mut BatteryWatch, percent| watch.step(&total(Charge::Discharging, percent));
    assert_eq!((step(&mut watch, Some(4)), step(&mut watch, Some(4)), step(&mut watch, Some(9))), (None, Some(AlmostEmpty), None));
    // One wrong number, and one that is missing, shut nothing down.
    let mut watch = BatteryWatch::default();
    for percent in [Some(60), Some(0), Some(60), None, Some(0), Some(59)] {
        assert_eq!(step(&mut watch, percent), None);
    }
    // The first of the two counts for what both have in common.
    assert_eq!((step(&mut watch, Some(8)), step(&mut watch, Some(1)), step(&mut watch, Some(1))), (None, Some(Low), Some(ShutDownNow)));
}

#[test]
fn a_zone_is_cooled_until_it_is_well_below() {
    let degrees = |degrees: u32| 2732 + 10 * degrees;
    let limit = |at| Some(degrees(at));
    let mut active = [None; 10];
    (active[0], active[1]) = (limit(70), limit(50));
    let mut zone = Zone::new(ZoneLimits { critical: limit(100), hot: limit(95), passive: limit(80), active });
    let nothing = Cooling::default();
    let mut step = |at: u32| zone.step(Some(degrees(at)));
    assert_eq!(step(40), nothing);
    assert_eq!(step(50), Cooling { fans: 0b10, ..nothing });
    assert_eq!(step(48), Cooling { fans: 0b10, ..nothing });
    assert_eq!(step(47), nothing);
    assert_eq!(step(80), Cooling { slower: true, fans: 0b11, ..nothing });
    assert_eq!(step(78), Cooling { slower: true, fans: 0b11, ..nothing });
    assert_eq!(step(77), Cooling { fans: 0b11, ..nothing });
    assert_eq!(step(67), Cooling { fans: 0b10, ..nothing });
    // One hot moment does not switch the computer off, two do.
    let all = Cooling { critical: false, hot: true, slower: true, fans: 0b11 };
    assert_eq!((step(120), step(60).critical, step(100), step(101)), (all, false, all, Cooling { critical: true, ..all }));
    // Nobody knows how hot it is: what was being done goes on.
    assert_eq!(zone.step(None), Cooling { critical: true, ..all });
    // A zone without limits is only looked at.
    assert_eq!(Zone::default().step(limit(140)), nothing);
    assert_eq!((celsius(degrees(41)), celsius(2700), celsius(0)), (410, -32, -2732));
    // What is no temperature does no harm either.
    assert!(celsius(1 << 31) > 1500 && celsius(u32::MAX) > 1500);
}

#[test]
fn a_zone_says_what_can_be_believed() {
    let zone = |inside: &[(&str, Bytes)]| {
        let inside: Vec<Bytes> = inside.iter().map(|(called, value)| def_name(called, value)).collect();
        let bench = Bench::new(&[&scope("\\_TZ", &[&part(op::THERMAL_ZONE, &[&name("THM0"), &inside.concat()])])]);
        let zone = bench.machine.find("\\_TZ.THM0").unwrap();
        (bench, zone)
    };
    let (mut bench, id) = zone(&[("_TMP", int(3142)), ("_CRT", int(3732)), ("_PSV", int(3632)), ("_AC0", int(3532)), ("_AC9", int(3332)), ("_TZP", int(300))]);
    let limits = bench.machine.zone_limits(&mut bench.host, id);
    let mut active = [None; 10];
    (active[0], active[9]) = (Some(3532), Some(3332));
    assert_eq!(limits, ZoneLimits { critical: Some(3732), hot: None, passive: Some(3632), active });
    assert_eq!(bench.machine.temperature(&mut bench.host, id), Ok(Some(3142)));
    assert_eq!(bench.machine.zone_period_ms(&mut bench.host, id), 30_000);
    // Colder than 40 degrees below zero, hotter than 150 above it, no number.
    for (wrong, right) in [(2331, 2332), (4233, 4232)] {
        assert_eq!(zone(&[("_TMP", int(wrong))]).0.temperature(), Ok(None));
        assert_eq!(zone(&[("_TMP", int(right))]).0.temperature(), Ok(Some(right as u32)));
    }
    for wrong in [int(0), int(UNKNOWN), ONES.to_vec(), text("3142"), list(&[int(3142)])] {
        assert_eq!(zone(&[("_TMP", wrong)]).0.temperature(), Ok(None));
    }
    assert_eq!(zone(&[]).0.temperature(), Ok(None));
    // Limits that nobody has filled in are none.
    let (mut bench, id) = zone(&[("_CRT", ZERO.to_vec()), ("_HOT", int(2732)), ("_PSV", int(UNKNOWN)), ("_AC0", text("hot")), ("_AC1", int(5000)), ("_TZP", int(1))]);
    assert_eq!(bench.machine.zone_limits(&mut bench.host, id), ZoneLimits::default());
    // Not more often than every two seconds, not less often than every five
    // minutes, and every ten seconds if nobody says.
    assert_eq!(bench.machine.zone_period_ms(&mut bench.host, id), 2_000);
    for (says, period) in [(0, 10_000), (UNKNOWN, 10_000), (UNKNOWN - 1, 300_000)] {
        let (mut bench, id) = zone(&[("_TZP", int(says))]);
        assert_eq!(bench.machine.zone_period_ms(&mut bench.host, id), period);
    }
}

impl Bench {
    fn temperature(&mut self) -> Result<Option<u32>, Error> {
        let zone = self.machine.find("\\_TZ.THM0").unwrap();
        self.machine.temperature(&mut self.host, zone)
    }
}

/// Asks one question about a device that has one object.
fn about<T>(called: &str, value: Bytes, ask: impl FnOnce(&mut Machine, &mut FakeHost, crate::NodeId) -> Result<T, Error>) -> Result<T, Why> {
    let mut bench = device_with(&[(called, value)]);
    let device = bench.machine.find("BAT0").unwrap();
    ask(&mut bench.machine, &mut bench.host, device).map_err(|error| error.why)
}

#[test]
fn a_screen_has_levels() {
    let read = |list: Bytes| {
        let mut bench = Bench::new(&[&device("LCD0", &[&def_name("_BCL", &list), &method("_BCM", 1, &[])])]);
        let screen = bench.machine.find("LCD0").unwrap();
        bench.machine.brightness(&mut bench.host, screen).map_err(|error| error.why)
    };
    let levels = |given: &[u64]| read(list(&numbers(given))).unwrap().map(|found| found.levels().to_vec());
    // The two that the firmware takes by itself, then all of them.
    let found = read(list(&numbers(&[100, 40, 0, 10, 20, 40, 60, 80, 100]))).unwrap().unwrap();
    assert_eq!(found.levels(), [0, 10, 20, 40, 60, 80, 100]);
    assert_eq!((found.nearest(0), found.nearest(33), found.nearest(30), found.nearest(255)), (0, 40, 20, 100));
    assert_eq!((found.next(40, true), found.next(40, false), found.next(45, true), found.next(45, false)), (60, 20, 60, 40));
    assert_eq!((found.next(100, true), found.next(0, false), found.next(500, true)), (100, 0, 100));
    // Some tables forget those two, or count their levels.
    assert_eq!(levels(&[10, 5, 15]), Some(vec![5, 10, 15]));
    let counted = read(list(&numbers(&[15, 7, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]))).unwrap().unwrap();
    assert_eq!((counted.percent(15), counted.percent(7), counted.nearest(50), counted.nearest(100)), (100, 47, 7, 15));
    // What is no number is none, and one level is no choice.
    assert_eq!(read(list(&[int(100), text("50"), int(UNKNOWN), int(20)])).unwrap().unwrap().levels(), [20, 100]);
    for nothing in [&[][..], &[50], &[50, 50, 50]] {
        assert_eq!(levels(nothing), None);
    }
    assert_eq!(read(int(100)), Err(Why::WrongKind { wanted: "a package", found: "a number" }));
    // They are of no use without a way to choose one.
    assert_eq!(about("_BCL", list(&numbers(&[100, 40, 40, 100])), |machine, host, screen| machine.brightness(host, screen)), Ok(None));
}

/// A register as `_CST` has it.
fn register(space: u8, bits: u8, first: u8, address: u64) -> Bytes {
    let mut bytes = vec![0x82, 12, 0, space, bits, first, 1];
    bytes.extend(address.to_le_bytes());
    buffer(&[bytes, vec![0x79, 0]].concat())
}

#[test]
fn a_processor_can_rest_in_several_ways() {
    let state = |register: Bytes, depth: u64, latency: u64| list(&[register, int(depth), int(latency), int(100)]);
    let read = |given: &[Bytes]| about("_CST", list(given), |machine, host, processor| machine.idle_states(host, processor)).unwrap();
    let is = |enter, depth, latency_us| IdleState { enter, depth, latency_us };
    let halt = is(Enter::Halt, 1, 1);
    // A laptop of Intel: three hints for `mwait`.
    let found = read(&[int(3), state(register(0x7f, 1, 2, 0), 1, 1), state(register(0x7f, 1, 2, 0x20), 2, 133), state(register(0x7f, 1, 2, 0x60), 3, 1034)]);
    assert_eq!(found, [is(Enter::Mwait(0), 1, 1), is(Enter::Mwait(0x20), 2, 133), is(Enter::Mwait(0x60), 3, 1034)]);
    // One of AMD: `hlt`, and a port. The first number is wrong.
    let found = read(&[int(9), state(register(1, 8, 0, 0x414), 2, 18), state(register(0x7f, 2, 0, 0), 1, 1)]);
    assert_eq!(found, [halt, is(Enter::Port(0x414), 2, 18)]);
    // Without the first state there is `hlt`, which every processor has.
    assert_eq!(read(&[int(1), state(register(1, 8, 0, 0x414), 3, 18)]), [halt, is(Enter::Port(0x414), 3, 18)]);
    // What makes no sense is left out.
    let strange = [
        int(8),
        state(register(1, 8, 0, 0), 2, 18),
        state(register(1, 8, 0, 0x1_0000), 2, 18),
        state(register(0, 8, 0, 0x414), 2, 18),
        state(register(0x7f, 1, 1, 0x20), 2, 18),
        state(register(0x7f, 1, 2, 1 << 32), 2, 18),
        state(register(0x7f, 1, 2, 0x20), 0, 18),
        state(register(0x7f, 1, 2, 0x20), 4, 18),
        state(register(0x7f, 1, 2, 0x20), 2, UNKNOWN),
        state(register(0x7f, 1, 2, 0x20), 2, 0),
        state(buffer(&[0x79, 0]), 2, 18),
        state(int(5), 2, 18),
        list(&[register(0x7f, 1, 2, 0x20)]),
        list(&[]),
        text("C2"),
    ];
    assert_eq!(read(&strange), [halt]);
    assert_eq!(read(&[]), [halt]);
}

#[test]
fn a_device_says_how_it_wakes_the_computer() {
    let read = |called: &str| {
        let mut bench = Bench::new(&[
            &part(op::POWER_RESOURCE, &[&name("PWR0"), &[0], &[0, 0]]),
            &device("GPE1", &[]),
            &device("LID0", &[&def_name("_PRW", &package(&[&int(0x1d), &int(4), &name("PWR0")]))]),
            &device("LAN0", &[&def_name("_PRW", &package(&[&package(&[&name("GPE1"), &int(5)]), &int(3)]))]),
            &device("BAD0", &[&def_name("_PRW", &package(&[&int(0x1d)]))]),
            &device("BAD1", &[&def_name("_PRW", &package(&[&text("1d"), &int(4)]))]),
            &device("BAD2", &[&def_name("_PRW", &package(&[&int(0x1d), &int(6)]))]),
            &device("BAD3", &[&def_name("_PRW", &package(&[&int(0x1_0000), &int(3)]))]),
            &device("BAD4", &[&def_name("_PRW", &package(&[&package(&[&int(5), &int(5)]), &int(3)]))]),
            &device("BAD5", &[&def_name("_PRW", &package(&[&package(&[]), &int(3)]))]),
            &device("NONE", &[]),
        ]);
        let device = bench.machine.find(called).unwrap();
        let wake = bench.machine.wake(&mut bench.host, device).unwrap();
        wake.map(|Wake { event, block, deepest, resources }| {
            let path = |id| bench.machine.path(id).to_string();
            (event, block.map(path), deepest, resources.into_iter().map(path).collect::<Vec<_>>())
        })
    };
    assert_eq!(read("LID0"), Some((0x1d, None, 4, vec!["\\PWR0".to_string()])));
    assert_eq!(read("LAN0"), Some((5, Some("\\GPE1".to_string()), 3, vec![])));
    for nothing in ["BAD0", "BAD1", "BAD2", "BAD3", "BAD4", "BAD5", "NONE"] {
        assert_eq!(read(nothing), None, "{nothing}");
    }
}

#[test]
fn the_registers_get_their_types_of_sleep() {
    let mut bench = Bench::new(&[
        &def_name("_S0", &package(&[ZERO, ZERO, ZERO, ZERO])),
        &def_name("_S1", &package(&[&int(5)])),
        &def_name("_S3", &package(&[&int(5), &int(4), ZERO, ZERO])),
        &def_name("_S4", &package(&[&int(8), ZERO])),
        &def_name("_S5", &package(&[&int(0x0607)])),
    ]);
    let mut read = |state| bench.machine.sleep_type(&mut bench.host, state).unwrap().map(|SleepType { a, b }| (a, b));
    assert_eq!((read(0), read(1), read(3), read(5)), (Some((0, 0)), Some((5, 0)), Some((5, 4)), Some((7, 6))));
    // Three bits are not enough for it, it is not there, there is no such.
    assert_eq!((read(4), read(2), read(6), read(255)), (None, None, None, None));
    let read = |list: Bytes| {
        let mut bench = Bench::new(&[&def_name("_S5", &list)]);
        bench.machine.sleep_type(&mut bench.host, 5).map_err(|error| error.why)
    };
    assert_eq!((read(list(&[])), read(list(&[text("7"), int(7)])), read(list(&[int(7), text("7")]))), (Ok(None), Ok(None), Ok(None)));
    assert_eq!(read(int(7)), Err(Why::WrongKind { wanted: "a package", found: "a number" }));
}

#[test]
fn what_the_firmware_reports_depends_on_the_device() {
    use Happened::*;
    let mut bench = Bench::new(&[
        &device("PWRB", &[&def_name("_HID", &int(0x0c0c_d041))]),
        &device("SLPB", &[&def_name("_HID", &text("PNP0C0E"))]),
        &device("LID0", &[&def_name("_HID", &text("PNP0C0D"))]),
        &device("BAT0", &[&def_name("_HID", &text("PNP0C0A"))]),
        &device("ADP1", &[&def_name("_HID", &text("ACPI0003"))]),
        &device("EC0_", &[&def_name("_HID", &text("PNP0C09"))]),
        &device("CPU1", &[&def_name("_HID", &text("ACPI0007"))]),
        &part(op::PROCESSOR, &[&name("CPU0"), &[0], &[0, 0, 0, 0], &[0]]),
        &part(op::THERMAL_ZONE, &[&name("THM0")]),
        &device("LCD0", &[&def_name("_BCL", &package(&[]))]),
        &device("CARD", &[]),
    ]);
    let mut role = |name| bench.machine.role(&mut bench.host, bench.machine.find(name).unwrap());
    let all = [
        ("PWRB", Role::PowerButton, 0x80, Pressed),
        ("SLPB", Role::SleepButton, 0x80, Pressed),
        ("PWRB", Role::PowerButton, 2, Nothing),
        ("LID0", Role::Lid, 0x80, LidMoved),
        ("BAT0", Role::Battery, 0x80, BatteryChanged),
        ("BAT0", Role::Battery, 0x81, BatteryReplaced),
        ("BAT0", Role::Battery, 1, BatteryReplaced),
        ("ADP1", Role::Adapter, 0x80, AdapterChanged),
        ("ADP1", Role::Adapter, 0, AdapterChanged),
        ("EC0_", Role::Controller, 0x80, Nothing),
        ("CPU0", Role::Processor, 1, DeviceCheck),
        ("CPU1", Role::Processor, 3, DeviceCheck),
        ("THM0", Role::Thermal, 0x80, ThermalChanged),
        ("THM0", Role::Thermal, 0x81, ThermalLimitsChanged),
        ("LCD0", Role::Backlight, 0x85, BrightnessCycle),
        ("LCD0", Role::Backlight, 0x86, BrighterKey),
        ("LCD0", Role::Backlight, 0x87, DarkerKey),
        ("CPU0", Role::Processor, 0x81, RestsChanged),
        ("CPU0", Role::Processor, 0x80, Nothing),
        ("CARD", Role::Other, 0, DeviceCheck),
        ("CARD", Role::Other, 0x80, Nothing),
    ];
    for (called, is, value, means) in all {
        assert_eq!((role(called), meaning(is, value)), (is, means), "{called} {value:#x}");
    }
}
