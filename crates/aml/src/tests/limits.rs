//! How far a table can go.

use std::thread;

use super::asm::*;
use super::*;
use crate::Space;
use crate::code::op;

fn limited(limits: Limits, statements: &[&[u8]]) -> Bench {
    Bench::with(2, limits, &[&method("MAIN", 0, statements), &def_name("GOOD", &int(5))])
}

/// So many of an operation that takes one value, inside of each other.
fn nested(count: usize) -> Bytes {
    let mut code: Bytes = op(op::NOT, &[]).repeat(count);
    code.push(1);
    // Each has its target behind it.
    code.extend(vec![0; count]);
    code
}

#[test]
fn a_loop_without_end_ends_with_the_steps() {
    let mut bench = limited(Limits { steps: 10_000, ..Limits::default() }, &[&repeat(ONE, &[])]);
    assert_eq!(bench.why("MAIN"), Why::TooManySteps);
    // Whoever comes next has as many again.
    assert_eq!(bench.get("GOOD"), number(5));
    let loaded = bench.load(&[&def_name("ONE_", ONE), &repeat(ONE, &[]), &def_name("LOST", ONE)]);
    assert_eq!((loaded.objects, loaded.faults.len()), (1, 1));
    assert_eq!(loaded.faults[0].why, Why::TooManySteps);
    assert_eq!(bench.get("GOOD"), number(5));
}

#[test]
fn large_values_cost_steps_as_well() {
    // 200 rounds would be nothing, 200 times 100,000 bytes are something.
    let round = [&store(&local(0), &local(1))[..], &op(op::INCREMENT, &[&local(2)])];
    let program = |bytes: u64| {
        let whole = part(op::BUFFER, &[&int(bytes)]);
        [store(ZERO, &local(2)), store(&whole, &local(0)), repeat(&op(op::LLESS, &[&local(2), &int(200)]), &round)]
    };
    let limits = Limits { steps: 100_000, ..Limits::default() };
    assert!(limited(limits, &program(100).each_ref().map(Vec::as_slice)).run("MAIN", &[]).is_ok());
    assert_eq!(limited(limits, &program(100_000).each_ref().map(Vec::as_slice)).why("MAIN"), Why::TooManySteps);
    // A package is large with the elements it has, not with those it gives.
    let rounds = repeat(&op(op::LLESS, &[&op(op::INCREMENT, &[&local(2)]), &int(200)]), &[&part(op::VAR_PACKAGE, &[&int(5000)])]);
    assert_eq!(limited(limits, &[&store(ZERO, &local(2)), &rounds]).why("MAIN"), Why::TooManySteps);
}

#[test]
fn what_is_passed_over_costs_steps_as_well() {
    let mut bench = Bench::with(2, Limits { steps: 10_000, ..Limits::default() }, &[&def_name("CNTR", ZERO)]);
    // A name as long as a table can make it, that leads nowhere.
    let nowhere = [&b"^".repeat(100_000)[..], b"NOPE"].concat();
    let round = [&op(op::INCREMENT, &[&name("CNTR")])[..], &store(ONE, &nowhere)];
    let loaded = bench.load(&[&repeat(ONE, &round)]);
    assert_eq!(loaded.faults.last().unwrap().why, Why::TooManySteps);
    assert!(bench.get("CNTR").integer().unwrap() <= 2);
}

#[test]
fn only_so_much_can_be_begun_at_once() {
    let limits = Limits { depth: 20, ..Limits::default() };
    // The method and the `Return` count too.
    assert!(limited(limits, &[&give(&nested(18))]).run("MAIN", &[]).is_ok());
    assert_eq!(limited(limits, &[&give(&nested(19))]).why("MAIN"), Why::TooDeep);
    let mut blocks: Bytes = NOOP.to_vec();
    for _ in 0..30 {
        blocks = when(ONE, &[&blocks]);
    }
    assert_eq!(limited(limits, &[&blocks]).why("MAIN"), Why::TooDeep);
    assert_eq!(limited(limits, &[&call("\\MAIN", &[])]).why("MAIN"), Why::TooDeep);
    // The same with the limit there is.
    assert_eq!(limited(Limits::default(), &[&call("\\MAIN", &[])]).why("MAIN"), Why::TooDeep);
}

#[test]
fn packages_can_be_in_packages_only_so_deep() {
    let nest = |count: usize| (0..count).fold(package(&[]), |inner, _| package(&[&inner]));
    assert!(answer(&[&give(&nest(15))]).is_ok());
    assert_eq!(answer(&[&give(&nest(16))]), Err(Why::TooDeep));
    // A package that is put into itself again and again.
    let itself = store(&local(0), &op(op::INDEX, &[&local(0), ZERO, NOWHERE]));
    assert_eq!(answer(&[&store(&package(&[ZERO, ZERO]), &local(0)), &repeat(ONE, &[&itself])]), Err(Why::TooDeep));
    // References that lead to each other are no way round it.
    let mut bench = Bench::new(&[&method("LONG", 1, &[&give(&op(op::REF_OF, &[&arg(0)]))]), &method("MAIN", 0, &[&store(ONE, &local(0)), &repeat(ONE, &[&store(&call("LONG", &[&local(0)]), &local(0))])])]);
    assert_eq!(bench.why("MAIN"), Why::TooDeep);
}

#[test]
fn an_object_can_be_only_so_large() {
    let limits = Limits { object_bytes: 10_000, ..Limits::default() };
    let run = |statements: &[&[u8]]| limited(limits, statements).run("MAIN", &[]).map(|_| ()).map_err(|error| error.why);
    let of = |bytes: u64| part(op::BUFFER, &[&int(bytes)]);
    assert_eq!(run(&[&give(&of(9_000))]), Ok(()));
    assert_eq!(run(&[&give(&of(10_001))]), Err(Why::TooLarge));
    assert_eq!(run(&[&give(&of(u64::MAX))]), Err(Why::TooLarge));
    assert_eq!(run(&[&give(&part(op::VAR_PACKAGE, &[&int(u64::MAX)]))]), Err(Why::TooLarge));
    assert_eq!(run(&[&give(&part(op::VAR_PACKAGE, &[&int(1000)]))]), Err(Why::TooLarge));
    // One that grows until it cannot.
    let twice = |join| [store(&text("ab"), &local(0)), repeat(ONE, &[&op(join, &[&local(0), &local(0), &local(0)])])];
    assert_eq!(run(&twice(op::CONCATENATE).each_ref().map(Vec::as_slice)), Err(Why::TooLarge));
    assert_eq!(run(&[&give(&op(op::TO_HEX_STRING, &[&of(5_000), NOWHERE]))]), Err(Why::TooLarge));
    let nine = [&store(&of(9_000), &local(0))[..], &store(&package(&[ZERO, ZERO]), &local(1))];
    let into = |at: u64| store(&local(0), &op(op::INDEX, &[&local(1), &int(at), NOWHERE]));
    assert_eq!(run(&[nine[0], nine[1], &into(0)]), Ok(()));
    assert_eq!(run(&[nine[0], nine[1], &into(0), &into(1)]), Err(Why::TooLarge));
}

#[test]
fn a_package_does_not_grow_without_end_when_its_names_get_their_values() {
    // Four levels of a hundred names each would be a hundred million values.
    let mut table = def_name("LAST", &text("0123456789"));
    for names in ["LAST", "AAAA", "BBBB", "CCCC", "DDDD"].windows(2) {
        table.extend(def_name(names[1], &package(&vec![&name(names[0])[..]; 100])));
    }
    let limits = Limits { object_bytes: 100_000, ..Limits::default() };
    let mut bench = Bench::with(2, limits, &[&table]);
    assert!(bench.run("AAAA", &[]).is_ok());
    assert_eq!(bench.why("DDDD"), Why::TooLarge);
    // The same with references that become values at the end of a method.
    let many = package(&vec![&op(op::REF_OF, &[&local(0)])[..]; 100]);
    let program = [&store(&part(op::BUFFER, &[&int(5000)]), &local(0))[..], &give(&many)];
    assert_eq!(limited(limits, &program).why("MAIN"), Why::TooLarge);
}

#[test]
fn all_together_can_hold_only_so_much() {
    let limits = Limits { memory_bytes: 200_000, ..Limits::default() };
    let of = |bytes: u64| part(op::BUFFER, &[&int(bytes)]);
    // Methods that call each other, each with a local.
    let mut bench = limited(limits, &[&store(&of(50_000), &local(0)), &call("\\MAIN", &[])]);
    assert_eq!(bench.why("MAIN"), Why::OutOfMemory);
    assert_eq!(bench.get("GOOD"), number(5));
    // Values that wait for the rest of a package.
    let mut bench = limited(limits, &[&give(&package(&[&of(50_000)[..]; 5]))]);
    assert_eq!(bench.why("MAIN"), Why::OutOfMemory);
    // Tables that make objects.
    let before = bench.machine.held_bytes();
    let names = ["AAAA", "BBBB", "CCCC", "DDDD", "EEEE"].map(|name| def_name(name, &of(50_000)));
    let loaded = bench.load(&names.each_ref().map(Vec::as_slice));
    assert_eq!(loaded.faults[0].why, Why::OutOfMemory);
    assert_eq!(loaded.objects, 3);
    assert!(before < 150_000 && bench.machine.held_bytes() <= 200_000);
    // What is there still answers.
    assert_eq!(bench.get("GOOD"), number(5));
    // A table that is a copy counts itself.
    let more = bench.machine.load(&mut bench.host, "MORE", NOOP.repeat(100_000));
    assert_eq!(more.unwrap_err().why, Why::OutOfMemory);
}

#[test]
fn an_evaluation_ends_with_its_time() {
    let limits = Limits { time_ms: 5000, ..Limits::default() };
    let mut bench = limited(limits, &[&repeat(ONE, &[&op(op::SLEEP, &[&int(1500)])])]);
    assert_eq!(bench.why("MAIN"), Why::TooLong);
    // It sleeps for no longer than there is time.
    assert_eq!(bench.host.waited_us, [1_500_000, 1_500_000, 1_500_000, 500_000]);
    let mut bench = limited(limits, &[&op(op::EVENT, &[&name("EVNT")]), &op(op::WAIT, &[&name("EVNT"), &int(0xffff)])]);
    assert_eq!(bench.why("MAIN"), Why::TooLong);
    assert_eq!(bench.host.waited_us, [5_000_000]);
    // A slow computer has not more of it, only fewer steps.
    let mut bench = limited(limits, &[&repeat(ONE, &[])]);
    bench.host.each_look = 10_000_000;
    assert_eq!(bench.why("MAIN"), Why::TooLong);
}

#[test]
fn whoever_waits_for_a_device_that_never_answers_is_stopped() {
    let port = [region("PORT", 1, &int(0x66), ONE), fields("PORT", BYTE, &[&named("BUSY", 1)])].concat();
    let limits = Limits { time_ms: 3000, ..Limits::default() };
    let wait = |inside: &[u8]| Bench::with(2, limits, &[&port, &method("MAIN", 0, &[&repeat(&name("BUSY"), &[inside])]), &def_name("GOOD", &int(5))]);
    // One that waits a little each time, one that does not, and one where each
    // look at the device takes long.
    let mut bench = wait(&op(op::SLEEP, &[&int(10)]));
    assert_eq!(bench.why("MAIN"), Why::TooLong);
    assert_eq!((bench.host.now, bench.host.log.len()), (3000 * 10_000, 300));
    let mut bench = wait(&op(op::STALL, &[&int(50)]));
    assert_eq!(bench.why("MAIN"), Why::TooLong);
    assert_eq!(bench.host.now, 3000 * 10_000);
    assert_eq!(wait(&[]).why("MAIN"), Why::TooManySteps);
    let mut bench = wait(&[]);
    bench.host.each_look = 400 * 10_000;
    assert_eq!(bench.why("MAIN"), Why::TooLong);
    assert!(bench.host.log.len() <= 8);
    bench.host.each_look = 0;
    assert_eq!(bench.get("GOOD"), number(5));
    // The lock that the firmware does not give back.
    let locked = repeat(&op(op::ACQUIRE, &[&name("\\_GL"), &[0x64, 0]]), &[]);
    let mut bench = limited(limits, &[&locked]);
    bench.host.lock_refused = true;
    bench.host.each_look = 100 * 10_000;
    assert_eq!(bench.why("MAIN"), Why::TooLong);
    assert!(bench.host.now < 3200 * 10_000);
}

#[test]
fn a_field_costs_what_it_takes_to_read_it() {
    // A field of half a megabyte, a byte at a time.
    let mut bench = Bench::with(
        2,
        Limits { steps: 100_000, ..Limits::default() },
        &[&region("MEMO", 0, ZERO, ONES), &fields("MEMO", BYTE, &[&named("BIG_", 4 << 20), &named("HUGE", 0xfff_ffff)])],
    );
    assert_eq!(bench.why("BIG"), Why::TooManySteps);
    assert_eq!(bench.why("HUGE"), Why::TooLarge);
    assert!(bench.host.log.len() <= 25_000);
}

#[test]
fn the_clock_is_looked_at_however_the_steps_go_on() {
    // What is passed over after a fault counts many steps at once. Here these
    // are 4096 and a few in each round, so that the clock was hardly ever
    // looked at when somebody did that only at every full thousand.
    for more in 0..64 {
        let fails = store(&op(op::ADD, &[&name("NOPE"), &buffer(&vec![0; 16_320 + more]), NOWHERE]), &local(0));
        let mut bench = Bench::new(&[]);
        bench.host.each_look = 10_000_000;
        let loaded = bench.load(&[&repeat(ONE, &[&fails])]);
        assert!(loaded.more_faults < 10, "{more}: {}", loaded.more_faults);
        let mut bench = Bench::with(2, Limits { time_ms: 1, ..Limits::default() }, &[]);
        bench.host.each_look = 10_000_000;
        assert_eq!(bench.load(&[&repeat(ONE, &[&fails])]).faults.last().unwrap().why, Why::TooLong);
    }
}

#[test]
fn a_limit_as_large_as_can_be_is_one_too() {
    // What cannot be counted any more is too much: nothing else would end
    // this, since the clock is looked at when the steps have gone on.
    let fails = store(&op(op::ADD, &[&name("NOPE"), &buffer(&vec![0; 900_000]), NOWHERE]), &local(0));
    let mut bench = Bench::with(2, Limits { steps: u32::MAX, ..Limits::default() }, &[]);
    assert_eq!(bench.load(&[&repeat(ONE, &[&fails])]).faults.last().unwrap().why, Why::TooManySteps);
}

#[test]
fn there_can_be_only_so_many_tables() {
    let mut bench = Bench::new(&[]);
    for _ in 1..=u16::MAX {
        assert!(bench.machine.load(&mut bench.host, "", &[][..]).is_ok());
    }
    assert_eq!(bench.machine.load(&mut bench.host, "", &[][..]).unwrap_err().why, Why::TooManyTables);
}

/// Runs something with half the stack that a task of the kernel has.
pub fn on_a_small_stack(run: impl FnOnce() + Send + 'static) {
    thread::Builder::new().stack_size(64 * 1024).spawn(run).unwrap().join().unwrap();
}

/// Devices in a row. Where one is on the bus is what a method of the next one
/// answers, and each method copies a package with others in it, and in the
/// last of them the name of a field that is behind four registers.
fn devices_that_need_the_next(count: usize) -> Bench {
    let one = |at: usize| {
        let mut inside = all(&[
            &method("_ADR", 0, &[&give(&op(op::MULTIPLY, &[&call(&format!("\\DV{0:02}.MAIN", at + 1), &[]), &int(0x1_0000), NOWHERE]))]),
            &region("REGI", 2, ZERO, &int(4)),
            &fields("REGI", DWORD, &[&named("LEV0", 7)]),
        ]);
        let mut packed = name("LEV4");
        for level in 0..4 {
            let (from, to) = (format!("LEV{level}"), format!("LEV{}", level + 1));
            inside.extend(index_fields(&from, &from, BYTE, &[&named(&to, 7)]));
        }
        for _ in 0..14 {
            packed = package(&[&packed]);
        }
        inside.extend(def_name("PACK", &packed));
        inside.extend(method("MAIN", 0, &[&op(op::COPY_OBJECT, &[&name("PACK"), &local(0)]), &give(ZERO)]));
        device(&format!("DV{at:02}"), &[&inside])
    };
    let devices: Vec<Bytes> = (0..count).map(one).collect();
    let mut bench = Bench::new(&[&devices.concat(), &device(&format!("DV{count:02}"), &[&method("MAIN", 0, &[&give(ZERO)])])]);
    bench.host.set(Space::PciConfig { bus: 0, device: 0, function: 0 }, 0, 4, 0);
    bench
}

#[test]
fn everything_that_is_deep_at_once_does_not_need_a_deep_stack() {
    on_a_small_stack(|| {
        assert_eq!(devices_that_need_the_next(4).get("DV00.MAIN"), number(0));
        assert_eq!(devices_that_need_the_next(5).why("DV00.MAIN"), Why::TooDeep);
        assert_eq!(devices_that_need_the_next(90).why("DV00.MAIN"), Why::TooDeep);
    });
}

#[test]
fn the_deepest_nesting_does_not_need_a_deep_stack() {
    on_a_small_stack(|| {
        let depth = Limits::default().depth;
        assert!(answer(&[&give(&nested(depth - 2))]).is_ok());
        assert_eq!(answer(&[&give(&nested(100_000))]), Err(Why::TooDeep));
        // Blocks in blocks, and methods in methods.
        let mut blocks: Bytes = give(&int(7));
        for _ in 0..depth - 2 {
            blocks = when(ONE, &[&blocks]);
        }
        assert_eq!(answer(&[&blocks]), Ok(number(7)));
        assert_eq!(answer(&[&call("\\MAIN", &[])]), Err(Why::TooDeep));
        let mut called = Bench::new(&[&method("DOWN", 1, &[&when(&arg(0), &[&give(&call("DOWN", &[&op(op::SUBTRACT, &[&arg(0), ONE, NOWHERE])]))]), &give(&int(7))])]);
        assert_eq!(called.run("DOWN", &[number(100)]), Ok(number(7)));
        // Values in values, made, copied, compared, shown and thrown away.
        let packages = (0..15).fold(package(&[]), |inner, _| package(&[&inner]));
        let program = [&store(&packages, &local(0))[..], &store(&local(0), DEBUG), &store(&local(0), &local(1)), &op(op::COPY_OBJECT, &[&local(1), &local(2)]), &give(&local(2))];
        assert!(answer(&program).is_ok());
        // The same with names that lead to each other, down to a local that
        // goes with its method.
        let names: Vec<String> = (0..14).map(|at| format!("PK{at:02}")).collect();
        let mut chain: Vec<Bytes> = vec![store(&int(7), &local(0)), def_name(&names[0], &package(&[&op(op::REF_OF, &[&local(0)])]))];
        chain.extend(names.windows(2).map(|two| def_name(&two[1], &package(&[&name(&two[0])]))));
        chain.push(give(&name(&names[13])));
        let mut value = answer(&chain.iter().map(Vec::as_slice).collect::<Vec<_>>()).unwrap();
        for _ in 0..14 {
            let Value::Package(mut inside) = value else { panic!() };
            value = inside.remove(0);
        }
        assert!(matches!(value, Value::Reference(_)));
        // Descriptions in descriptions, down to the last name a path can have.
        let mut devices: Bytes = def_name("LAST", ONE);
        for _ in 0..254 {
            devices = device("DEVI", &[&devices]);
        }
        let mut bench = Bench::new(&[&devices]);
        assert_eq!(bench.get(&("\\".to_string() + &"DEVI.".repeat(254) + "LAST")), number(1));
        let loaded = bench.load(&[&device("MORE", &[&devices, &def_name("KEPT", ONE)])]);
        assert_eq!(loaded.faults[0].why, Why::TooDeep);
        assert_eq!(bench.get("\\MORE.KEPT"), number(1));
        // Regions whose address is in a field of the next one, which is worked
        // out in the middle of reading that: so deep it goes, and no deeper.
        let chain = |count: usize| {
            let regions: Vec<Bytes> = (0..count)
                .map(|at| all(&[&region(&format!("RE{at:02}"), 0, &call(&format!("ME{:02}", at + 1), &[]), &int(4)), &fields(&format!("RE{at:02}"), DWORD, &[&named(&format!("FI{at:02}"), 32)]), &method(&format!("ME{at:02}"), 0, &[&give(&name(&format!("FI{at:02}")))])]))
                .collect();
            Bench::new(&[&regions.concat(), &method(&format!("ME{count:02}"), 0, &[&give(ZERO)])])
        };
        assert_eq!(chain(4).get("ME00"), number(0));
        assert_eq!(chain(5).why("ME00"), Why::TooDeep);
        // One that depends on itself.
        let itself = [region("SELF", 0, &call("MSEL", &[]), &int(4)), fields("SELF", DWORD, &[&named("FSEL", 32)]), method("MSEL", 0, &[&give(&name("FSEL"))])];
        assert_eq!(Bench::new(&[&itself.concat()]).why("FSEL"), Why::TooDeep);
        // A description that is passed over, nested as deep as it likes.
        let port = |depth| region("PORT", 1, &nested(depth), ONE);
        assert!(Bench::new(&[&port(depth - 2)]).machine.find("PORT").is_some());
        assert_eq!(bench.load(&[&port(100_000)]).faults[0].why, Why::CutOff);
    });
}
