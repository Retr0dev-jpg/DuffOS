//! Every operation there is, once.

use super::asm::*;
use super::loading::whole;
use super::*;
use crate::code::{op, operation};

/// What the examples below count on.
fn things() -> Bytes {
    all(&[
        &def_name("NUMB", &int(0x4321)),
        &def_name("TEXT", &text("Hello")),
        &def_name("BUFF", &buffer(&[0x10, 0x20, 0x30, 0x40, 0x50, 0x60])),
        &def_name("PACK", &package(&[&int(7), &text("seven"), &package(&[&int(8), &int(9)])])),
        &device("DEVI", &[&def_name("_ADR", ONE)]),
    ])
}

/// A method for each operation, and what it answers.
fn example(code: u16) -> (Bytes, Result<Value, Why>) {
    let (seven, five) = (int(7), int(5));
    let (numb, words_, buff, pack) = (name("NUMB"), name("TEXT"), name("BUFF"), name("PACK"));
    let made = name("MADE");
    // An operation whose answer is the answer, and one after which something
    // is looked at.
    let is = |takes: &[&[u8]], answer: Value| (give(&op(code, takes)), Ok(answer));
    let then = |statements: &[&[u8]], look: &[u8], answer: Value| (all(&[&all(statements), &give(look)]), Ok(answer));
    let truth = |yes| number(if yes { u64::MAX } else { 0 });

    match code {
        op::ALIAS => then(&[&op(code, &[&numb, &made]), &store(&five, &made)], &numb, number(5)),
        op::NAME => then(&[&op(code, &[&made, &seven])], &made, number(7)),
        op::SCOPE => then(&[&part(code, &[&name("DEVI"), &def_name("MADE", &seven)])], &name("\\DEVI.MADE"), number(7)),
        op::BUFFER => (give(&part(code, &[&int(4), &[1, 2]])), Ok(bytes(&[1, 2, 0, 0]))),
        op::PACKAGE => (give(&part(code, &[&[2], &seven, &text("x")])), Ok(Value::Package(vec![number(7), words("x")]))),
        op::VAR_PACKAGE => {
            let count = op(op::ADD, &[ONE, ONE, NOWHERE]);
            (give(&part(code, &[&count, &seven])), Ok(Value::Package(vec![number(7), Value::Uninit])))
        }
        op::METHOD => then(&[&part(code, &[&made, &[1], &give(&op(op::ADD, &[&arg(0), ONE, NOWHERE]))])], &call("MADE", &[&seven]), number(8)),
        op::EXTERNAL => then(&[&op(code, &[&name("\\ELSE.WHER"), &[8], &[2]])], &seven, number(7)),

        op::STORE => is(&[&seven, &local(0)], number(7)),
        op::REF_OF => then(&[&store(&op(code, &[&numb]), &local(0))], &op(op::DEREF_OF, &[&local(0)]), number(0x4321)),
        op::ADD => is(&[&seven, &five, NOWHERE], number(12)),
        op::CONCATENATE => is(&[&text("a"), &words_, NOWHERE], words("aHello")),
        op::SUBTRACT => is(&[&five, &seven, NOWHERE], number(u64::MAX - 1)),
        op::INCREMENT => then(&[&op(code, &[&numb])], &numb, number(0x4322)),
        op::DECREMENT => then(&[&op(code, &[&numb])], &numb, number(0x4320)),
        op::MULTIPLY => is(&[&seven, &five, NOWHERE], number(35)),
        // The remainder comes first, the quotient is the answer.
        op::DIVIDE => then(
            &[&op(code, &[&int(38), &five, &local(0), &local(1)])],
            &package(&[&local(0), &local(1)]),
            Value::Package(vec![number(3), number(7)]),
        ),
        op::SHIFT_LEFT => is(&[&seven, &five, NOWHERE], number(0xe0)),
        op::SHIFT_RIGHT => is(&[&numb, &five, NOWHERE], number(0x219)),
        op::AND => is(&[&seven, &int(0xd), NOWHERE], number(5)),
        op::NAND => is(&[&seven, &int(0xd), NOWHERE], number(!5)),
        op::OR => is(&[&seven, &int(0xd), NOWHERE], number(0xf)),
        op::NOR => is(&[&seven, &int(0xd), NOWHERE], number(!0xf)),
        op::XOR => is(&[&seven, &int(0xd), NOWHERE], number(0xa)),
        op::NOT => is(&[&seven, NOWHERE], number(!7)),
        op::FIND_SET_LEFT_BIT => is(&[&int(0x50), NOWHERE], number(7)),
        op::FIND_SET_RIGHT_BIT => is(&[&int(0x50), NOWHERE], number(5)),
        op::DEREF_OF => is(&[&op(op::INDEX, &[&pack, ONE, NOWHERE])], words("seven")),
        op::CONCATENATE_RESOURCES => is(
            &[&buffer(&[0x22, 1, 0, 0x79, 0]), &buffer(&[0x22, 2, 0, 0x79, 0]), NOWHERE],
            bytes(&[0x22, 1, 0, 0x22, 2, 0, 0x79, 0]),
        ),
        op::MOD => is(&[&int(38), &five, NOWHERE], number(3)),
        op::NOTIFY => then(&[&op(code, &[&name("DEVI"), ONE])], &seven, number(7)),
        op::SIZE_OF => is(&[&words_], number(5)),
        op::INDEX => is(&[&pack, ONE, NOWHERE], words("seven")),
        op::MATCH => is(&[&package(&[&five, &seven, &int(9)]), &[3], &int(9), &[5], &five, ZERO], number(1)),
        op::CREATE_DWORD_FIELD => then(&[&op(code, &[&buff, ONE, &made])], &made, number(0x5040_3020)),
        op::CREATE_WORD_FIELD => then(&[&op(code, &[&buff, ONE, &made])], &made, number(0x3020)),
        op::CREATE_BYTE_FIELD => then(&[&op(code, &[&buff, ONE, &made])], &made, number(0x20)),
        op::CREATE_BIT_FIELD => then(&[&op(code, &[&buff, &int(13), &made])], &made, number(1)),
        op::CREATE_FIELD => then(&[&op(code, &[&buff, &int(12), &int(9), &made])], &made, bytes(&[0x02, 0x01])),
        op::CREATE_QWORD_FIELD => {
            let eight = store(&buffer(&[1, 2, 3, 4, 5, 6, 7, 8]), &local(0));
            then(&[&eight, &op(code, &[&local(0), ZERO, &made])], &made, number(0x0807_0605_0403_0201))
        }
        op::OBJECT_TYPE => is(&[&buff], number(3)),
        op::LAND => is(&[&seven, ZERO], truth(false)),
        op::LOR => is(&[&seven, ZERO], truth(true)),
        op::LNOT => is(&[ZERO], truth(true)),
        op::LEQUAL => is(&[&words_, &text("Hello")], truth(true)),
        op::LGREATER => is(&[&seven, &five], truth(true)),
        op::LLESS => is(&[&seven, &five], truth(false)),
        op::TO_BUFFER => is(&[&words_, NOWHERE], bytes(b"Hello\0")),
        op::TO_DECIMAL_STRING => is(&[&numb, NOWHERE], words("17185")),
        op::TO_HEX_STRING => is(&[&numb, NOWHERE], words("0000000000004321")),
        op::TO_INTEGER => is(&[&text("0x1F"), NOWHERE], number(0x1f)),
        op::TO_STRING => is(&[&buffer(b"ab\0c"), ONES, NOWHERE], words("ab")),
        // A copy keeps what it is, a `Store` would make a number of it.
        op::COPY_OBJECT => then(&[&op(code, &[&words_, &numb])], &numb, words("Hello")),
        op::MID => is(&[&words_, ONE, &int(3), NOWHERE], words("ell")),

        op::IF => then(&[&part(code, &[ONE, &store(&seven, &local(0))])], &local(0), number(7)),
        op::ELSE => then(&[&when(ZERO, &[&store(&five, &local(0))]), &part(code, &[&store(&seven, &local(0))])], &local(0), number(7)),
        op::WHILE => then(
            &[&store(ZERO, &local(0)), &part(code, &[&op(op::LLESS, &[&local(0), &five]), &op(op::INCREMENT, &[&local(0)])])],
            &local(0),
            number(5),
        ),
        // Without them the loops would add up more, and one never end.
        op::CONTINUE => then(
            &[
                &store(ZERO, &local(0)),
                &store(ZERO, &local(1)),
                &repeat(
                    &op(op::LLESS, &[&local(0), &five]),
                    &[
                        &op(op::INCREMENT, &[&local(0)]),
                        &when(&op(op::LGREATER, &[&local(0), &int(2)]), &[&op(code, &[])]),
                        &op(op::INCREMENT, &[&local(1)]),
                    ],
                ),
            ],
            &local(1),
            number(2),
        ),
        op::BREAK => then(&[&store(ZERO, &local(0)), &repeat(ONE, &[&op(op::INCREMENT, &[&local(0)]), &op(code, &[])])], &local(0), number(1)),
        op::NOOP | op::BREAK_POINT => then(&[&op(code, &[])], &seven, number(7)),
        op::RETURN => (all(&[&op(code, &[&seven]), &op(code, &[&five])]), Ok(number(7))),

        op::MUTEX => then(&[&op(code, &[&made, &[0]])], &op(op::OBJECT_TYPE, &[&made]), number(9)),
        op::EVENT => then(&[&op(code, &[&made])], &op(op::OBJECT_TYPE, &[&made]), number(7)),
        op::SIGNAL => {
            let waited = |ms| op(op::WAIT, &[&made, &int(ms)]);
            // The first `Wait` finds what was signalled, the second does not.
            let both = package(&[&waited(10), &waited(20)]);
            then(&[&op(op::EVENT, &[&made]), &op(code, &[&made])], &both, Value::Package(vec![number(0), number(u64::MAX)]))
        }
        op::WAIT => then(&[&op(op::EVENT, &[&made])], &op(code, &[&made, &int(10)]), truth(true)),
        op::RESET => then(&[&op(op::EVENT, &[&made]), &op(op::SIGNAL, &[&made]), &op(code, &[&made])], &op(op::WAIT, &[&made, ZERO]), truth(true)),
        op::COND_REF_OF => {
            let both = package(&[&op(code, &[&numb, NOWHERE]), &op(code, &[&made, NOWHERE])]);
            (give(&both), Ok(Value::Package(vec![number(u64::MAX), number(0)])))
        }
        op::ACQUIRE => is(&[&name("\\_GL"), &[0xff, 0xff]], truth(false)),
        op::RELEASE => then(&[&op(op::ACQUIRE, &[&name("\\_GL"), &[0xff, 0xff]]), &op(code, &[&name("\\_GL")])], &seven, number(7)),
        op::LOAD => then(&[&op(code, &[&buffer(&whole(b"SSDT", "", &[&store(&seven, &name("NUMB"))])), &local(0)])], &numb, number(7)),
        // This computer has no such table.
        op::LOAD_TABLE => is(&[&text("OEM1"), &text(""), &text(""), &text(""), &text(""), ZERO], number(0)),
        op::UNLOAD => (op(code, &[&local(0)]), Err(Why::Unsupported("Unload"))),
        op::STALL | op::SLEEP => then(&[&op(code, &[&seven])], &op(op::TIMER, &[]), number(if code == op::STALL { 70 } else { 70_000 })),
        op::TIMER => is(&[], number(0)),
        op::FROM_BCD => is(&[&int(0x1234), NOWHERE], number(1234)),
        op::TO_BCD => is(&[&int(1234), NOWHERE], number(0x1234)),
        op::REVISION => is(&[], number(2)),
        op::FATAL => (op(code, &[&[3], &[1, 0, 0, 0x80], &seven]), Err(Why::Fatal { kind: 3, code: 0x8000_0001, argument: 7 })),

        op::REGION => then(&[&op(code, &[&made, &[1], &int(0xb2), &int(2)])], &op(op::OBJECT_TYPE, &[&made]), number(10)),
        op::DATA_REGION => (op(code, &[&made, &text("OEM1"), &text(""), &text("")]), Err(Why::BadValue("this computer has no such table"))),
        op::FIELD | op::INDEX_FIELD | op::BANK_FIELD => {
            // In all three the list gives a name to eight bits.
            let list = all(&[b"FLD0", &[8], b"FLD1", &[8], b"MADE", &[8]]);
            let region = op(op::REGION, &[&name("PORT"), &[1], &int(0xb2), &int(3)]);
            let first = part(op::FIELD, &[&name("PORT"), &[1], &list[..10]]);
            let look = op(op::OBJECT_TYPE, &[&made]);
            match code {
                op::FIELD => then(&[&region, &part(code, &[&name("PORT"), &[1], &list])], &look, number(5)),
                op::INDEX_FIELD => then(&[&region, &first, &part(code, &[&name("FLD0"), &name("FLD1"), &[1], &list[10..]])], &look, number(5)),
                _ => then(&[&region, &first, &part(code, &[&name("PORT"), &name("FLD0"), ONE, &[1], &list[10..]])], &look, number(5)),
            }
        }
        op::DEVICE => then(&[&part(code, &[&made, &def_name("_ADR", &seven)])], &name("MADE._ADR"), number(7)),
        op::THERMAL_ZONE => then(&[&part(code, &[&made])], &op(op::OBJECT_TYPE, &[&made]), number(13)),
        op::PROCESSOR => then(&[&part(code, &[&made, &[1], &[0x10, 4, 0, 0], &[6]])], &op(op::OBJECT_TYPE, &[&made]), number(12)),
        op::POWER_RESOURCE => then(&[&part(code, &[&made, &[1], &[2, 0]])], &op(op::OBJECT_TYPE, &[&made]), number(11)),
        code => panic!("there is no example for {code:#x}"),
    }
}

#[test]
fn every_operation_does_what_the_specification_says() {
    let mut count = 0;
    for code in 0..=u16::MAX {
        let Some(op) = operation(code) else { continue };
        let (statements, expected) = example(code);
        let mut bench = Bench::new(&[&things(), &method("MAIN", 0, &[&statements])]);
        let objects = bench.machine.objects();
        assert_eq!(bench.run("MAIN", &[]).map_err(|error| error.why), expected, "{}", op.name);
        // What a method has made is gone, also after an error.
        assert_eq!(bench.machine.objects(), objects, "{}", op.name);
        assert_eq!(bench.remarks(), [] as [String; 0], "{}", op.name);
        count += 1;
    }
    assert_eq!(count, 89);
}

#[test]
fn the_same_descriptions_stay_when_a_table_makes_them() {
    let kinds: [(u16, Kind); 11] = [
        (op::NAME, Kind::Data),
        (op::METHOD, Kind::Method { arguments: 1 }),
        (op::MUTEX, Kind::Mutex),
        (op::EVENT, Kind::Event),
        (op::REGION, Kind::Region),
        (op::DATA_REGION, Kind::Region),
        (op::FIELD, Kind::Field),
        (op::DEVICE, Kind::Device),
        (op::THERMAL_ZONE, Kind::ThermalZone),
        (op::PROCESSOR, Kind::Processor { id: 1, port: 0x410 }),
        (op::POWER_RESOURCE, Kind::PowerResource { level: 1, order: 2 }),
    ];
    for (code, kind) in kinds {
        let mut bench = Bench::new(&[&things()]);
        bench.load(&[&example(code).0]);
        let made = bench.machine.find("MADE").unwrap();
        assert_eq!(bench.machine.kind(made), Some(kind));
        assert_eq!(bench.machine.path(made).to_string(), "\\MADE");
    }
}
