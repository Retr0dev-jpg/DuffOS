//! What a device says of itself, and what is kept of it.

use duffos_hid::{KeyChange, KeyReader, Motion, PointerReader, Role};

use super::KEYBOARD;
use crate::address::Address;
use crate::bond::{Bond, KeyKind, LinkKey};
use crate::class::{Class, Kind};
use crate::hidp::{self, Protocol, Word};
use crate::played::{Dice, KEYS, POINTER};
use crate::played::far::record as write;
use crate::sdp::{MAX_DESCRIPTOR_BYTES, Question, Record, Step};

fn record() -> Record {
    Record {
        descriptor: KEYS.to_vec(),
        has_boot_protocol: true,
        calls_back: true,
        has_virtual_cable: false,
        lost_after: Some(0x0C80),
    }
}

/// An answer with a part of the records, and where they go on.
fn answer(number: u16, part: &[u8], continuation: &[u8]) -> Vec<u8> {
    let mut content = (part.len() as u16).to_be_bytes().to_vec();
    content.extend(part);
    content.push(continuation.len() as u8);
    content.extend(continuation);
    [&[0x07][..], &number.to_be_bytes(), &(content.len() as u16).to_be_bytes(), &content].concat()
}

#[test]
fn the_question_for_a_record() {
    let mut question = Question::default();
    let first = [
        0x06, 0x00, 0x01, 0x00, 0x0F, 0x35, 0x03, 0x19, 0x11, 0x24, 0xFF, 0xFF, 0x35, 0x05, 0x0A, 0x00, 0x00, 0xFF, 0xFF, 0x00,
    ];
    assert_eq!(question.begin(), first);
    let records = write::of(KEYS, true, true, false);
    let (one, other) = records.split_at(90);
    let Some(Step::Ask(second)) = question.on_answer(&answer(1, one, &[0xAB, 0xCD])) else { panic!() };
    assert_eq!(second[..5], [0x06, 0x00, 0x02, 0x00, 0x11]);
    assert_eq!(second[5..19], first[5..19]);
    assert_eq!(second[19..], [2, 0xAB, 0xCD]);
    // Late, for something else, and too short: no answers to this.
    for nothing in [answer(1, other, &[]), vec![0x03, 0, 2, 0, 0], vec![0x07, 0], Vec::new()] {
        assert_eq!(question.on_answer(&nothing), None);
    }
    assert_eq!(question.on_answer(&answer(2, other, &[])), Some(Step::Done(Some(record()))));
}

fn read(records: &[u8]) -> Option<Record> {
    let mut question = Question::default();
    question.begin();
    match question.on_answer(&answer(1, records, &[])) {
        Some(Step::Done(record)) => record,
        other => panic!("{other:?}"),
    }
}

#[test]
fn records_that_are_of_no_use() {
    let mut question = Question::default();
    question.begin();
    // An error, and an answer that promises more than it has.
    assert_eq!(question.on_answer(&[0x01, 0, 1, 0, 2, 0, 3]), Some(Step::Done(None)));
    let mut cut = answer(1, &[1, 2, 3], &[]);
    cut.pop();
    assert_eq!(question.on_answer(&cut), Some(Step::Done(None)));
    // It goes on and on without a word, or says where with too many.
    assert_eq!(question.on_answer(&answer(1, &[], &[1])), Some(Step::Done(None)));
    assert_eq!(question.on_answer(&answer(1, &[1], &[1; 17])), Some(Step::Done(None)));

    assert_eq!(read(&[]), None);
    assert_eq!(read(&write::list(&[])), None);
    assert_eq!(read(&write::list(&[write::list(&[write::number(1), write::flag(true)])])), None);
    // Without a descriptor and without the plain reports nobody could use it.
    assert_eq!(read(&write::of(&[], false, true, true)), None);
    let long = vec![0; MAX_DESCRIPTOR_BYTES + 1];
    assert_eq!(read(&write::of(&long, false, true, true)), None);
    assert_eq!(read(&write::of(&long[1..], false, true, true)).unwrap().descriptor.len(), MAX_DESCRIPTOR_BYTES);
    // The first one that is good counts. A list of lists of up to 65535 bytes has
    // three bytes in front.
    let [useless, good] = [write::of(&[], false, true, true), write::of(KEYS, true, true, false)].map(|all| all[3..].to_vec());
    let of_two = |records: [Vec<u8>; 2]| {
        let both = records.concat();
        read(&[&[0x36], &(both.len() as u16).to_be_bytes()[..], &both].concat())
    };
    assert_eq!(of_two([useless.clone(), good.clone()]), Some(record()));
    assert_eq!(of_two([good, useless.clone()]), Some(record()));
    assert_eq!(of_two([useless.clone(), useless]), None);
}

#[test]
fn records_without_an_end() {
    let mut question = Question::default();
    let mut number = 0;
    question.begin();
    let step = loop {
        number += 1;
        match question.on_answer(&answer(number, &[0x35; 600], &[1])) {
            Some(Step::Ask(_)) => {}
            step => break step,
        }
    };
    assert_eq!((step, number), (Some(Step::Done(None)), 28));
    // Lists in lists in lists, 15,000 deep.
    let mut deep = vec![0x36, 0x3E, 0x00];
    deep.extend([0x35; 15_000]);
    assert_eq!(read(&deep), None);
}

#[test]
fn damaged_records_do_no_harm() {
    let mut dice = Dice(21);
    let good = write::of(KEYS, true, true, true);
    let mut understood = 0;
    for _ in 0..100_000 {
        let mut records = good.clone();
        for _ in 0..1 + dice.below(4) {
            if records.is_empty() {
                break;
            }
            let at = dice.below(records.len());
            match dice.below(5) {
                0 => records[at] = dice.roll() as u8,
                1 => records[at] ^= 1 << dice.below(8),
                2 => records.truncate(at + 1),
                3 => drop(records.remove(at)),
                _ => records.insert(at, [0x35, 0x36, 0x37, 0x25, 0x09, 0xFF][dice.below(6)]),
            }
        }
        if let Some(found) = read(&records) {
            understood += 1;
            assert!(found.descriptor.len() <= records.len());
            hidp::choose(&found, Kind::Keyboard);
        }
    }
    assert!((10_000..90_000).contains(&understood), "{understood}");
}

fn chosen(descriptor: &[u8], has_boot_protocol: bool, class: u32) -> Option<(Protocol, Vec<Role>)> {
    let record = Record {
        descriptor: descriptor.to_vec(),
        has_boot_protocol,
        ..Record::default()
    };
    hidp::choose(&record, Class(class).kind())
}

#[test]
fn what_a_device_is_used_as() {
    let (protocol, roles) = chosen(KEYS, true, KEYBOARD).unwrap();
    assert_eq!(protocol, Protocol::Report);
    assert!(matches!(roles[..], [Role::Keyboard(_), Role::Controls(_)]));
    // What it says of its reports counts, and not what it calls itself.
    let (_, roles) = chosen(POINTER, true, KEYBOARD).unwrap();
    assert!(matches!(roles[..], [Role::Mouse(_)]));
    // A pad for games, and a descriptor that is damaged.
    let pad = [
        0x05, 0x01, 0x09, 0x05, 0xA1, 0x01, 0x05, 0x09, 0x19, 0x01, 0x29, 0x08, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0xC0,
    ];
    for useless in [&pad[..], &KEYS[..KEYS.len() - 1], &[]] {
        assert_eq!(chosen(useless, false, KEYBOARD), None);
        assert_eq!(chosen(useless, true, KEYBOARD).unwrap().0, Protocol::Boot);
    }
    let plain = |class| chosen(&[], true, class).unwrap().1;
    assert!(matches!(plain(0x2540)[..], [Role::Keyboard(_)]));
    assert!(matches!(plain(0x2580)[..], [Role::Mouse(_)]));
    assert!(matches!(plain(0x25C0)[..], [Role::Keyboard(_), Role::Mouse(_)]));
    assert!(matches!(plain(0)[..], [Role::Keyboard(_), Role::Mouse(_)]));
}

#[test]
fn plain_reports_are_read() {
    let Ok([Role::Keyboard(keys), Role::Mouse(mouse)]) = <[Role; 2]>::try_from(chosen(&[], true, 0x25C0).unwrap().1) else { panic!() };
    assert_eq!(keys.light_report(0b010).unwrap().bytes, [1, 0b010]);
    let mut keys = KeyReader::new(keys);
    let mut changes = Vec::new();
    keys.report(&[1, 0x02, 0, 0x04, 0x05, 0, 0, 0, 0], &mut |change| changes.push(change));
    keys.report(&[1, 0x00, 0, 0x05, 0, 0, 0, 0, 0], &mut |change| changes.push(change));
    // More keys than it can tell apart.
    keys.report(&[1, 0, 0, 1, 1, 1, 1, 1, 1], &mut |change| changes.push(change));
    let expected = [(0xE1, true), (0x04, true), (0x05, true), (0xE1, false), (0x04, false)];
    assert_eq!(changes, expected.map(|(usage, pressed)| KeyChange { usage, pressed }));
    // A device may put more behind them, up to 46 bytes in all, but none may be missing (Human
    // Interface Device Profile, 3.2 and 3.3.2).
    changes.clear();
    keys.report(&[1, 0, 0, 0, 0, 0, 0, 0], &mut |change| changes.push(change));
    assert_eq!(changes, []);
    keys.report(&[&[1, 0, 0, 0x06, 0, 0, 0, 0, 0][..], &[0x55; 37]].concat(), &mut |change| changes.push(change));
    assert_eq!(changes, [(0x05, false), (0x06, true)].map(|(usage, pressed)| KeyChange { usage, pressed }));
    let mut mouse = PointerReader::new(mouse);
    for longer in [0, 42] {
        let change = mouse.report(&[&[2, 0b101, 3, 0xFE][..], &vec![0x55; longer]].concat()).unwrap();
        assert_eq!((change.motion, change.buttons), (Motion::Relative { dx: 3, dy: -2 }, 0b101));
    }
    assert_eq!(mouse.report(&[1, 0b101, 3, 0xFE]), None);
    assert_eq!(mouse.report(&[2, 0b101, 3]), None);
}

#[test]
fn words_and_reports() {
    assert_eq!(hidp::read_word(&[0x00]), Some(Word::Done));
    assert_eq!(hidp::read_word(&[0x01]), Some(Word::NotReady));
    for refusal in 0x02..=0x0F {
        assert_eq!(hidp::read_word(&[refusal]), Some(Word::Refused));
    }
    assert_eq!(hidp::read_word(&[0x15]), Some(Word::Unplugged));
    assert_eq!(hidp::read_word(&[0x13]), None);
    assert_eq!(hidp::read_word(&[]), None);
    assert_eq!(hidp::read_report(&[0xA1, 1, 2]), Some(&[1, 2][..]));
    for nothing in [&[0xA1][..], &[0xA2, 1, 2], &[0xA3, 1], &[]] {
        assert_eq!(hidp::read_report(nothing), None);
    }
    assert_eq!(hidp::output(&[1, 2]), [0xA2, 1, 2]);
}

fn bond() -> Bond {
    Bond {
        address: Address::from_bytes([1, 0, 0, 0x5D, 0x88, 0x34]),
        name: Some("Tastatur für Anna".into()),
        class: Class(KEYBOARD),
        key: LinkKey::copy_of(&core::array::from_fn(|index| index as u8 * 17)),
        kind: KeyKind::Confirmed,
        record: record(),
    }
}

fn from_lines(lines: &[String]) -> Option<Bond> {
    Bond::from_lines(lines.iter().map(String::as_str))
}

#[test]
fn a_device_is_kept_as_text() {
    let lines = bond().to_lines();
    assert_eq!(lines[..7], [
        "address 34:88:5D:00:00:01",
        "class 002540",
        "key confirmed 00112233445566778899aabbccddeeff",
        "name Tastatur für Anna",
        "boot-protocol",
        "calls-back",
        "lost-after 3200",
    ]);
    assert_eq!(from_lines(&lines), Some(bond()));
    // Without all that can be missing, and with as much as there can be.
    let mut least = bond();
    least.name = None;
    least.record = Record::default();
    least.kind = KeyKind::Code;
    assert_eq!(from_lines(&least.to_lines()), Some(least));
    let mut most = bond();
    most.name = Some("\u{1F600}".repeat(60));
    most.kind = KeyKind::Unconfirmed;
    most.record.descriptor = vec![0xA5; MAX_DESCRIPTOR_BYTES];
    most.record.has_virtual_cable = true;
    most.record.lost_after = Some(u16::MAX);
    let lines = most.to_lines();
    assert!(lines.len() <= 50 && lines.iter().all(|line| line.len() <= 256));
    assert_eq!(from_lines(&lines), Some(most));
    // A word that a later version may have written.
    let mut lines = bond().to_lines();
    lines.insert(2, "colour green".into());
    lines.push(String::new());
    assert_eq!(from_lines(&lines), Some(bond()));
}

#[test]
fn damaged_text_is_no_device() {
    let lines = bond().to_lines();
    for missing in [0, 2] {
        let mut lines = lines.clone();
        lines.remove(missing);
        assert_eq!(from_lines(&lines), None);
    }
    for damaged in [
        "address 34:88:5D:00:00",
        "address 34:88:5D:00:00:01:02",
        "address 34:88:5D:00:00:1",
        "address 34:88:5D:00:00:0g",
        "address",
        "class green",
        "key confirmed 0011",
        "key confirmed 00112233445566778899aabbccddeeff00",
        "key good 00112233445566778899aabbccddeeff",
        "key",
        "lost-after",
        "lost-after 65536",
        "lost-after -1",
        "reports 5",
        "reports +5",
        "reports ä",
    ] {
        let mut lines = lines.clone();
        lines.push(damaged.into());
        assert_eq!(from_lines(&lines), None, "{damaged}");
    }
    let mut long = lines;
    long.extend(vec![format!("reports {}", "00".repeat(100)); 41]);
    assert_eq!(from_lines(&long), None);
}

#[test]
fn keys_that_everybody_knows_are_none() {
    let kinds: Vec<_> = (0..10).map(KeyKind::from_number).collect();
    use KeyKind::{Code, Confirmed, Unconfirmed};
    let expected = [Some(Code), None, None, None, Some(Unconfirmed), Some(Confirmed), None, Some(Unconfirmed), Some(Confirmed), None];
    assert_eq!(kinds, expected);
}
