//! The order in which things are done, methods, and the tree a table makes.

use super::asm::*;
use super::*;
use crate::code::op;

fn add_to(slot: u8, number: u64) -> Bytes {
    op(op::ADD, &[&local(slot), &int(number), &local(slot)])
}

fn less(a: &[u8], b: u64) -> Bytes {
    op(op::LLESS, &[a, &int(b)])
}

#[test]
fn one_way_of_several_is_taken() {
    let choose = |value: u64| {
        answer(&[
            &store(&int(value), &local(0)),
            &when(&less(&local(0), 10), &[&store(&int(1), &local(1))]),
            &otherwise(&[&when(&less(&local(0), 20), &[&store(&int(2), &local(1))]), &otherwise(&[&store(&int(3), &local(1))])]),
            &give(&local(1)),
        ])
    };
    assert_eq!((choose(5), choose(15), choose(25)), (Ok(number(1)), Ok(number(2)), Ok(number(3))));
}

#[test]
fn a_loop_in_a_loop_ends_where_it_is_told_to() {
    let inner = [&add_to(1, 1)[..], &when(&less(&local(2), 2), &[&when(ONE, &[BREAK])]), &add_to(1, 100)];
    let outer = [&add_to(2, 1)[..], &repeat(&less(&local(1), 200), &inner), &when(ONE, &[CONTINUE]), &add_to(1, 1000)];
    let program = [&store(ZERO, &local(1))[..], &store(ZERO, &local(2)), &repeat(&less(&local(2), 4), &outer), &give(&local(1))];
    // The first round breaks off at once, the second one does the rest.
    assert_eq!(answer(&program), Ok(number(1 + 2 * 101)));
    assert_eq!(answer(&[BREAK]), Err(Why::Misplaced("Break")));
    assert_eq!(answer(&[&when(ONE, &[CONTINUE])]), Err(Why::Misplaced("Continue")));
    // A method cannot end the loop of another.
    let mut bench = Bench::new(&[&method("STOP", 0, &[BREAK]), &method("MAIN", 0, &[&repeat(ONE, &[&call("STOP", &[])])])]);
    assert_eq!(bench.why("MAIN"), Why::Misplaced("Break"));
}

#[test]
fn return_ends_everything_that_was_begun_in_the_method() {
    assert_eq!(answer(&[&repeat(ONE, &[&when(ONE, &[&give(&int(7))])]), &give(ONE)]), Ok(number(7)));
    // Also in the middle of the arguments of somebody else.
    let mut bench = Bench::new(&[
        &method("GIVE", 1, &[&repeat(ONE, &[&give(&op(op::ADD, &[&arg(0), ONE, NOWHERE]))])]),
        &method("MAIN", 0, &[&give(&op(op::SUBTRACT, &[&call("GIVE", &[&int(9)]), &call("GIVE", &[&int(3)]), NOWHERE]))]),
    ]);
    assert_eq!(bench.get("MAIN"), number(6));
}

#[test]
fn a_method_can_call_itself() {
    let down = op(op::SUBTRACT, &[&arg(0), ONE, NOWHERE]);
    let mut bench = Bench::new(&[&method("FACT", 1, &[&when(&less(&arg(0), 2), &[&give(ONE)]), &give(&op(op::MULTIPLY, &[&arg(0), &call("FACT", &[&down]), NOWHERE]))])]);
    assert_eq!(bench.run("FACT", &[number(10)]), Ok(number(3_628_800)));
    assert_eq!(bench.run("FACT", &[words("a")]), Ok(number(3_628_800)));
}

#[test]
fn a_method_takes_seven_arguments_in_their_order() {
    let digits = (0..7).fold(ZERO.to_vec(), |sum, at| op(op::ADD, &[&op(op::MULTIPLY, &[&sum, &int(10), NOWHERE]), &arg(at), NOWHERE]));
    let mut bench = Bench::new(&[&method("MANY", 7, &[&give(&digits)])]);
    let arguments: Vec<Value> = (1..=7).map(number).collect();
    assert_eq!(bench.run("MANY", &arguments), Ok(number(1_234_567)));
    // What is read first is read before what comes after changes it.
    let order = [&store(&int(5), &local(0))[..], &def_name("NUMB", &int(7)), &give(&op(op::SUBTRACT, &[&name("NUMB"), &op(op::INCREMENT, &[&name("NUMB")]), NOWHERE]))];
    assert_eq!(answer(&order), Ok(number(u64::MAX)));
    let behind = op(op::DEREF_OF, &[&op(op::INDEX, &[&name("LIST"), ZERO, NOWHERE])]);
    let order = [&def_name("LIST", &package(&[&int(7)]))[..], &give(&op(op::SUBTRACT, &[&behind, &op(op::INCREMENT, &[&op(op::INDEX, &[&name("LIST"), ZERO, NOWHERE])]), NOWHERE]))];
    assert_eq!(answer(&order), Ok(number(u64::MAX)));
}

#[test]
fn a_method_leaves_nothing_behind() {
    let mut bench = Bench::new(&[
        &method("MAKE", 1, &[
            &def_name("BUFF", &buffer(&[1, 2, 3, 4])),
            &op(op::CREATE_WORD_FIELD, &[&name("BUFF"), ONE, &name("WORD")]),
            &def_name("\\_SB_.LEFT", ONE),
            &when(&arg(0), &[&op(op::FATAL, &[&[1], &[2, 0, 0, 0], ZERO])]),
            &give(&name("WORD")),
        ]),
        &method("SEES", 0, &[&op(op::COND_REF_OF, &[&name("\\_SB_.LEFT"), NOWHERE])]),
    ]);
    let before = (bench.machine.objects(), bench.machine.held_bytes());
    // It can make them again each time, whether or not it came to its end.
    for _ in 0..3 {
        assert_eq!(bench.run("MAKE", &[number(0)]), Ok(number(0x302)));
        assert_eq!(bench.run("MAKE", &[number(1)]).unwrap_err().why, Why::Fatal { kind: 1, code: 2, argument: 0 });
        assert_eq!(bench.get("SEES"), number(0));
    }
    assert_eq!((bench.machine.objects(), bench.machine.held_bytes()), before);
}

#[test]
fn names_are_looked_for_from_where_they_stand_upwards() {
    let mut bench = Bench::new(&[
        &def_name("WHAT", &int(1)),
        &device("OUTR", &[
            &def_name("WHAT", &int(2)),
            &device("INNR", &[&method("SHOW", 0, &[&give(&name("WHAT"))]), &method("ABOV", 0, &[&give(&name("^^^WHAT"))])]),
        ]),
        &scope("\\OUTR.INNR", &[&method("LATE", 0, &[&give(&name("^^WHAT"))]), &method("FULL", 0, &[&give(&name("\\OUTR.WHAT"))])]),
    ]);
    assert_eq!(bench.get("\\OUTR.INNR.SHOW"), number(2));
    // Each `^` goes one up, the first one out of the method itself.
    assert_eq!(bench.get("\\OUTR.INNR.ABOV"), number(1));
    assert_eq!(bench.get("\\OUTR.INNR.LATE"), number(2));
    assert_eq!(bench.get("\\OUTR.INNR.FULL"), number(2));
}

#[test]
fn a_table_can_decide_what_it_describes() {
    // This is how firmware is written that knows several computers.
    let windows = |year: &str| call("\\_OSI", &[&text(year)]);
    let mut bench = Bench::new(&[
        &def_name("MODE", ZERO),
        &when(&windows("Windows 2015"), &[&store(&int(2), &name("MODE")), &device("DEVA", &[])]),
        &otherwise(&[&device("DEVB", &[])]),
        &when(&windows("Linux"), &[&device("DEVC", &[])]),
        &scope("\\_SB", &[&when(ONE, &[&def_name("INSI", &int(9))])]),
        &def_name("SUMM", &op(op::ADD, &[&name("MODE"), &int(3), NOWHERE])),
    ]);
    assert_eq!(bench.get("MODE"), number(2));
    assert_eq!(bench.get("SUMM"), number(5));
    assert_eq!(bench.get("\\_SB.INSI"), number(9));
    let there = ["DEVA", "DEVB", "DEVC"].map(|device| bench.machine.find(device).is_some());
    assert_eq!(there, [true, false, false]);
}

#[test]
fn what_the_tables_are_told_about_the_system() {
    let mut bench = Bench::new(&[]);
    for (system, known) in [("Windows 2000", true), ("Windows 2001 SP2", true), ("Windows 2022", true), ("Processor Device", true), ("Linux", false), ("Darwin", false), ("", false)] {
        let answer = if known { u64::MAX } else { 0 };
        assert_eq!(bench.run("\\_OSI", &[words(system)]), Ok(number(answer)), "{system}");
    }
    assert_eq!(bench.run("\\_OSI", &[number(5)]), Ok(number(0)));
    assert_eq!((bench.get("\\_OS"), bench.get("\\_REV")), (words("Microsoft Windows NT"), number(2)));
}

#[test]
fn a_name_in_a_package_may_come_further_down_in_the_table() {
    let mut bench = Bench::new(&[
        &def_name("LIST", &package(&[&name("LATE"), &name("DEVI"), &name("ELSE"), &package(&[&name("LATE")])])),
        &method("SHOW", 0, &[&give(&package(&[&name("LATE"), &name("DEVI"), &name("ELSE")]))]),
        &method("USES", 0, &[&give(&op(op::ADD, &[&op(op::DEREF_OF, &[&op(op::INDEX, &[&name("LIST"), ZERO, NOWHERE])]), ONE, NOWHERE]))]),
        &method("MISS", 0, &[&give(&op(op::DEREF_OF, &[&op(op::INDEX, &[&name("LIST"), &int(2), NOWHERE])]))]),
        &def_name("LATE", &int(5)),
        &device("DEVI", &[]),
    ]);
    let device = Value::Name(bench.machine.find("DEVI").unwrap());
    let Value::Package(list) = bench.get("LIST") else { panic!() };
    assert_eq!(list[..2], [number(5), device.clone()]);
    assert_eq!(list[3], Value::Package(vec![number(5)]));
    // One that leads nowhere stays a name, which another table may still make.
    assert!(matches!(&list[2], Value::Unresolved(name) if name.path.to_string() == "ELSE"));
    let Value::Package(shown) = bench.get("SHOW") else { panic!() };
    assert_eq!(shown[..2], [number(5), device]);
    assert_eq!(bench.get("USES"), number(6));
    assert!(matches!(bench.why("MISS"), Why::NotFound(_)));
    bench.load(&[&def_name("ELSE", &int(4))]);
    assert_eq!(bench.get("MISS"), number(4));
    assert_eq!(bench.get("LIST").elements().unwrap()[2], number(4));
}

#[test]
fn a_name_in_a_package_shows_what_has_become_of_the_thing() {
    let at = |of: &[u8], index: u64| op(op::DEREF_OF, &[&op(op::INDEX, &[of, &int(index), NOWHERE])]);
    let things = [&def_name("NUMB", &int(7))[..], &def_name("BUFF", &buffer(&[1, 2, 3])), &def_name("LIST", &package(&[&name("NUMB"), &name("BUFF"), &package(&[&name("NUMB")])]))];
    let change = all(&[&store(&int(9), &name("NUMB")), &store(&int(0x55), &op(op::INDEX, &[&name("BUFF"), ZERO, NOWHERE]))]);
    let is = |number_: u64, first: u8| Value::Package(vec![number(number_), bytes(&[first, 2, 3]), Value::Package(vec![number(number_)])]);
    // Whether a table or a method has made it.
    let mut bench = Bench::new(&[
        &all(&things),
        &method("READ", 0, &[&change, &give(&op(op::ADD, &[&at(&name("LIST"), 0), &at(&at(&name("LIST"), 2), 0), NOWHERE]))]),
    ]);
    assert_eq!(bench.get("LIST"), is(7, 1));
    assert_eq!(bench.get("READ"), number(18));
    assert_eq!(bench.get("LIST"), is(9, 0x55));
    assert_eq!(answer(&[&all(&things), &change, &give(&name("LIST"))]), Ok(is(9, 0x55)));
    // A change in what the name leads to is one of the thing.
    let through = store(&int(0x55), &op(op::INDEX, &[&at(&name("LIST"), 1), ZERO, NOWHERE]));
    assert_eq!(answer(&[&all(&things), &through, &give(&name("BUFF"))]), Ok(bytes(&[0x55, 2, 3])));
    // Another element in the place of the name is not.
    let instead = store(&int(5), &op(op::INDEX, &[&name("LIST"), ZERO, NOWHERE]));
    assert_eq!(answer(&[&all(&things), &instead, &give(&name("NUMB"))]), Ok(number(7)));
    // What was read first does not change with what is read after it.
    let order = op(op::SUBTRACT, &[&at(&name("LIST"), 0), &op(op::INCREMENT, &[&name("NUMB")]), NOWHERE]);
    assert_eq!(answer(&[&all(&things), &give(&order)]), Ok(number(u64::MAX)));
    // A copy has the values of its time.
    assert_eq!(answer(&[&all(&things), &store(&name("LIST"), &local(0)), &change, &give(&local(0))]), Ok(is(7, 1)));
}

#[test]
fn a_package_that_a_method_answers_with_keeps_the_values_of_its_names() {
    // They lead to things that go with the method.
    let made = [&def_name("MADE", &int(5))[..], &def_name("LIST", &package(&[&name("MADE"), &int(6)]))];
    let mut bench = Bench::new(&[
        &method("LSTS", 0, &[&all(&made), &give(&name("LIST"))]),
        &method("LSTL", 0, &[&all(&made), &name("LIST")]),
        &method("REFS", 0, &[&all(&made), &give(&op(op::REF_OF, &[&name("LIST")]))]),
        &method("PART", 0, &[&all(&made), &give(&op(op::INDEX, &[&package(&[&name("LIST")]), ZERO, NOWHERE]))]),
        &method("MAIN", 0, &[
            &store(&call("LSTS", &[]), &local(0)),
            &store(&call("LSTL", &[]), &local(1)),
            &store(&op(op::DEREF_OF, &[&call("REFS", &[])]), &local(2)),
            &store(&op(op::DEREF_OF, &[&call("PART", &[])]), &local(3)),
            &give(&package(&[&local(0), &local(1), &local(2), &local(3)])),
        ]),
    ]);
    let list = Value::Package(vec![number(5), number(6)]);
    assert_eq!(bench.get("LSTS"), list);
    assert_eq!(bench.get("MAIN"), Value::Package(vec![list; 4]));
}

#[test]
fn one_table_goes_on_with_what_another_began() {
    let mut bench = Bench::new(&[&device("DEVI", &[&method("GIVE", 1, &[&give(&arg(0))])])]);
    let more = bench.load(&[&scope("\\DEVI", &[&method("TWIC", 1, &[&give(&op(op::ADD, &[&call("GIVE", &[&arg(0)]), &call("GIVE", &[&arg(0)]), NOWHERE]))])])]);
    assert_eq!((more.objects, more.faults.len()), (1, 0));
    assert_eq!(bench.run("\\DEVI.TWIC", &[number(21)]), Ok(number(42)));
}

#[test]
fn an_alias_is_another_name_for_the_same_thing() {
    let mut bench = Bench::new(&[
        &device("DEVI", &[&def_name("_UID", &int(3)), &method("GIVE", 1, &[&give(&arg(0))])]),
        &op(op::ALIAS, &[&name("DEVI"), &name("ALSO")]),
        &op(op::ALIAS, &[&name("\\DEVI.GIVE"), &name("GIVS")]),
        &method("MAIN", 0, &[&give(&call("GIVS", &[&name("\\ALSO._UID")]))]),
    ]);
    assert_eq!(bench.get("MAIN"), number(3));
    assert_eq!(bench.machine.find("ALSO"), bench.machine.find("DEVI"));
    // There are not two of it.
    assert_eq!(bench.machine.devices().count(), 1);
    let both = bench.machine.children(crate::ROOT).filter(|&child| bench.machine.kind(child) == Some(Kind::Device));
    assert_eq!(both.collect::<Vec<_>>(), [bench.machine.find("DEVI").unwrap(); 2]);
}

#[test]
fn an_error_says_where_it_happened() {
    let mut bench = Bench::new(&[
        &device("DEVI", &[&method("FAIL", 0, &[NOOP, &give(&op(op::ADD, &[&package(&[]), ONE, NOWHERE]))])]),
        &method("MAIN", 0, &[&call("\\DEVI.FAIL", &[])]),
    ]);
    let error = bench.run("MAIN", &[]).unwrap_err();
    assert_eq!(error.to_string(), "a package where a number is needed (\\DEVI.FAIL, TEST at 0x34)");
    let error = bench.run("ELSE", &[]).unwrap_err();
    assert_eq!(error.to_string(), "ELSE names nothing");
    assert_eq!(bench.run("not a name", &[]).unwrap_err().why, Why::BadName);
}

#[test]
fn the_questions_about_devices_are_answered() {
    let mut bench = Bench::new(&[
        &scope("\\_SB", &[
            &device("BATT", &[&def_name("_HID", &int(u64::from(crate::eisa_id("PNP0C0A").unwrap()))), &def_name("_UID", ONE)]),
            &device("TPAD", &[
                &def_name("_HID", &text("*acme0001")),
                &def_name("_CID", &package(&[&text("PNP0C50"), &int(u64::from(crate::eisa_id("PNP0F13").unwrap())), &buffer(&[1])])),
                &method("_STA", 0, &[&give(&int(0xb))]),
            ]),
            &device("LOST", &[&def_name("_CID", &text("PNP0C08")), &method("_STA", 0, &[&give(&name("NOPE"))])]),
            &part(op::PROCESSOR, &[&name("CPU0"), &[3], &[0; 4], &[0]]),
        ]),
        &scope("\\_TZ", &[&part(op::THERMAL_ZONE, &[&name("ZONE")])]),
        &scope("\\_GPE", &[&method("_L1D", 0, &[]), &method("_E02", 0, &[]), &method("_Lxx", 0, &[]), &method("HELP", 0, &[]), &def_name("_L03", ONE)]),
    ]);
    let Bench { machine, host } = &mut bench;
    let devices: Vec<_> = machine.devices().collect();
    let paths: Vec<String> = devices.iter().map(|&device| machine.path(device).to_string()).collect();
    assert_eq!(paths, ["\\_SB.BATT", "\\_SB.TPAD", "\\_SB.LOST", "\\_SB.CPU0", "\\_TZ.ZONE"]);
    let ids = machine.ids(host, devices[0]);
    assert!(ids.has("PNP0C0A") && !ids.has("PNP0C50") && ids.compatible.is_empty());
    let ids = machine.ids(host, devices[1]);
    assert_eq!(ids.own.as_deref(), Some("ACME0001"));
    assert_eq!(ids.compatible, ["PNP0C50", "PNP0F13"]);
    let ids = machine.ids(host, devices[2]);
    assert_eq!((ids.own, ids.compatible), (None, vec!["PNP0C08".to_string()]));
    // Whose `_STA` fails is left alone, whose has none is there.
    let states: Vec<u32> = devices.iter().map(|&device| machine.status(host, device)).collect();
    assert_eq!(states, [0xf, 0xb, 0, 0xf, 0xf]);
    // Not everybody answers with a number.
    for (state, bits) in [(text("0x0B"), 0xb), (text("11"), 0xb), (buffer(&[0xf, 0]), 0xf), (package(&[]), 0)] {
        let mut bench = Bench::new(&[&device("DEVI", &[&method("_STA", 0, &[&give(&state)])])]);
        let device = bench.machine.find("DEVI").unwrap();
        assert_eq!(bench.machine.status(&mut bench.host, device), bits);
    }
    assert_eq!(machine.event_methods(), [(0x02, crate::Trigger::Edge), (0x1d, crate::Trigger::Level)]);
    assert_eq!(machine.evaluate_at(host, devices[0], "_BST", &[]), Ok(None));
    assert_eq!(machine.evaluate_at(host, devices[0], "_UID", &[]), Ok(Some(number(1))));
    assert_eq!(machine.parent(devices[0]), machine.find("\\_SB"));
    assert_eq!(machine.children(machine.find("\\_TZ").unwrap()).collect::<Vec<_>>(), [devices[4]]);
}

#[test]
fn time_goes_by_while_a_table_waits() {
    let mut bench = Bench::new(&[
        &op(op::EVENT, &[&name("EVNT")]),
        &method("MAIN", 0, &[&store(TIMER, &local(0)), &op(op::SLEEP, &[&int(20)]), &op(op::STALL, &[&int(50)]), &op(op::WAIT, &[&name("EVNT"), &int(30)]), &give(&op(op::SUBTRACT, &[TIMER, &local(0), NOWHERE]))]),
    ]);
    assert_eq!(bench.get("MAIN"), number(500_500));
    assert_eq!(bench.host.waited_us, [20_000, 50, 30_000]);
}

#[test]
fn the_interpreter_can_go_from_one_task_to_another() {
    fn goes<T: Send>(_: &T) {}
    let bench = Bench::new(&[]);
    goes(&bench.machine);
}
