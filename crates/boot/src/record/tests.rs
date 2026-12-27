use duffos_fs::crc::crc32;

use super::text::UNKNOWN_BYTES;
use super::*;

const ROOT: Guid = Guid::BASIC_DATA;

fn kernels(versions: &[&str]) -> Vec<String> {
    versions.iter().map(|version| String::from(*version)).collect()
}

/// A system that is used as every day, with a version to go back to.
fn daily() -> Record {
    Record {
        current: Some("0.7.0".into()),
        previous: Some("0.6.0".into()),
        root: Some(ROOT),
        ..Record::default()
    }
}

fn plain() -> Options {
    Options { manager: true, root: Some(ROOT), ..Options::default() }
}

fn started(next: Next) -> Start {
    match next {
        Next::Start(start) => start,
        Next::Ask { why, .. } => panic!("asked: {why:?}"),
    }
}

/// A question to which "nobody is there" is a normal start.
fn asks(why: AskWhy, marked: Choice, seconds: u8) -> Next {
    Next::Ask { why, marked, seconds, otherwise: Choice::Normal }
}

/// A record of these lines, with the right checksum.
fn with_lines(lines: &str) -> [u8; RECORD_BYTES] {
    let mut text = format!("DuffOS boot record 1\n{lines}");
    let sum = crc32(text.as_bytes());
    text.push_str(&format!("check = {sum:08X}\n"));
    let mut bytes = [b' '; RECORD_BYTES];
    bytes[..text.len()].copy_from_slice(text.as_bytes());
    bytes
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) as usize % limit
    }
}

// --- The file --------------------------------------------------------------

#[test]
fn the_record_is_text_of_one_sector() {
    let bytes = Record::new("0.7.0", ROOT).unwrap().bytes();
    let text = str::from_utf8(&bytes).unwrap();
    assert_eq!(
        text.trim_end(),
        "DuffOS boot record 1\n\
         current = 0.7.0\n\
         previous =\n\
         trying =\n\
         tried =\n\
         failed =\n\
         unfinished = 0\n\
         once =\n\
         wait = 0\n\
         entry = wanted\n\
         root = EBD0A0A2-B9E5-4433-87C0-68B6B72699C7\n\
         oldest =\n\
         check = 114DDF25"
    );
    assert!(text.ends_with(' '));
    assert_eq!(Record::new("0.7/0", ROOT), None);
    assert_eq!(Record::new("", ROOT), None);
}

#[test]
fn every_field_comes_back() {
    let record = Record {
        current: Some("0.8.0".into()),
        previous: Some("0.7.0".into()),
        trying: Some("0.9.0-beta".into()),
        tried: Some("0.8.1+7".into()),
        failed: Some("0.8.0-rc1".into()),
        unfinished: 255,
        once: Some(Once::Choices),
        wait: 60,
        entry_wanted: true,
        root: Some(Guid(core::array::from_fn(|index| index as u8))),
        oldest: Some("0.7.0".into()),
        unknown: "colour = blue\n".into(),
    };
    assert_eq!(Record::parse(&record.bytes()), Ok(record.clone()));
    for once in [Once::Safe, Once::Recovery, Once::Choices, Once::Previous, Once::Check] {
        let record = Record { once: Some(once), ..record.clone() };
        assert_eq!(Record::parse(&record.bytes()), Ok(record));
    }
    assert_eq!(Record::parse(&Record::default().bytes()), Ok(Record::default()));
}

#[test]
fn the_longest_record_fits() {
    let long = Some(String::from("123456789012345678901234"));
    let mut line = "x".repeat(UNKNOWN_BYTES - 1);
    line.push('\n');
    let record = Record {
        current: long.clone(),
        previous: long.clone(),
        trying: long.clone(),
        tried: long.clone(),
        failed: long.clone(),
        unfinished: 255,
        once: Some(Once::Recovery),
        wait: 60,
        entry_wanted: true,
        root: Some(ROOT),
        oldest: long,
        unknown: line,
    };
    let bytes = record.bytes();
    assert_eq!(Record::parse(&bytes), Ok(record));
    // There is not a byte to spare, so nobody makes one of them longer
    // without coming by here.
    assert_eq!(bytes[RECORD_BYTES - 1], b'\n');
}

#[test]
fn a_damaged_record_is_not_used() {
    let good = daily().bytes();
    // Every single bit of what is written, and of the blanks behind it.
    for bit in 0..RECORD_BYTES * 8 {
        let mut bytes = good;
        bytes[bit / 8] ^= 1 << (bit % 8);
        match Record::parse(&bytes) {
            Err(_) => {}
            // Nothing that counts can have changed.
            Ok(record) => {
                assert_eq!(record, daily(), "bit {bit}");
                let sum = str::from_utf8(&bytes).unwrap().find("check =").unwrap();
                assert!(bit / 8 > sum, "bit {bit}");
            }
        }
    }
    // Any other length, also one with a good record in it.
    let mut longer = good.to_vec();
    for length in 0..RECORD_BYTES {
        assert_eq!(Record::parse(&good[..length]), Err(RecordError::Length(length)));
    }
    longer.push(b' ');
    assert_eq!(Record::parse(&longer), Err(RecordError::Length(513)));
}

#[test]
fn what_else_can_be_in_its_place() {
    for (bytes, error) in [
        // What a disk or a file system leaves.
        ([0; RECORD_BYTES], RecordError::NoRecord),
        ([0xFF; RECORD_BYTES], RecordError::NoRecord),
        ([b' '; RECORD_BYTES], RecordError::NoRecord),
    ] {
        assert_eq!(Record::parse(&bytes), Err(error));
    }
    let text = |text: &str| {
        let mut bytes = [b' '; RECORD_BYTES];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Record::parse(&bytes)
    };
    assert_eq!(text("DuffOS boot record"), Err(RecordError::NoRecord));
    assert_eq!(text("DuffOS boot record \n"), Err(RecordError::NoRecord));
    assert_eq!(text("DuffOS boot record x\n"), Err(RecordError::NoRecord));
    assert_eq!(text("DuffOS boot record 99999999999999\n"), Err(RecordError::NoRecord));
    assert_eq!(text("DuffOS boot record 2\n"), Err(RecordError::Format(2)));
    assert_eq!(text("DuffOS boot record 1\ncurrent = 0.7.0\n"), Err(RecordError::Checksum));
    assert_eq!(text("DuffOS boot record 1\ncurrent = 0.7.0\ncheck =\n"), Err(RecordError::Checksum));
    assert_eq!(text("DuffOS boot record 1\ncheck = +0000000\n"), Err(RecordError::Checksum));

    // The checksum is right, but there is something behind it: two records
    // that were mixed.
    let mut mixed = with_lines("current = 0.7.0\n");
    mixed[500..].copy_from_slice(b"current = 0.");
    assert_eq!(Record::parse(&mixed), Err(RecordError::Checksum));
    // Half of the new one and half of the old one, which a disk does not leave
    // but a program that copies files might.
    let (old, new) = (daily().bytes(), Record { unfinished: 1, ..daily() }.bytes());
    let mut half = old;
    half[256..].copy_from_slice(&new[256..]);
    assert!(Record::parse(&half).is_err() || half == old || half == new);

    for (error, text) in [
        (RecordError::Length(3), "it has 3 bytes and not 512"),
        (RecordError::NoRecord, "it is not a boot record"),
        (RecordError::Format(2), "it is of a later kind (2)"),
        (RecordError::Checksum, "its checksum is wrong"),
    ] {
        assert_eq!(error.to_string(), text);
    }
}

#[test]
fn nonsense_in_one_field_takes_nothing_else_with_it() {
    for (field, nonsense) in [
        ("current", &["", "../../x", "0.7 0", "a\\b", "è", "1234567890123456789012345", ".."][..]),
        ("previous", &["", "/", "\0"]),
        ("trying", &["", "?", "0.8.0 0.9.0"]),
        ("tried", &["", "= =", "\u{202E}0.8.0"]),
        ("unfinished", &["", "-1", "256", "two", "0x2", "99999999999999999999"]),
        ("once", &["", "dance", "SAFE", "safe recovery"]),
        ("wait", &["", "-5", "999", "5 s"]),
        ("entry", &["", "yes", "Wanted"]),
        ("root", &["", "6F1C", "EBD0A0A2-B9E5-4433-87C0-68B6B72699C", "/dev/sda2"]),
        ("oldest", &["", "none/", "0,7"]),
    ] {
        for nonsense in nonsense {
            // Everything says something, and then this field does not.
            let full = "current = 0.7.0\nprevious = 0.6.0\ntrying = 0.8.0\ntried = 0.9.0\nunfinished = 1\nonce = safe\nwait = 5\n\
                        entry = wanted\nroot = EBD0A0A2-B9E5-4433-87C0-68B6B72699C7\noldest = 0.6.0\n";
            let mut lines = String::new();
            for line in full.lines() {
                let is_it = line.split(' ').next() == Some(field);
                lines.push_str(&if is_it { format!("{field} = {nonsense}\n") } else { format!("{line}\n") });
            }
            let mut expected = Record::parse(&with_lines(full)).unwrap();
            match field {
                "current" => expected.current = None,
                "previous" => expected.previous = None,
                "trying" => expected.trying = None,
                "tried" => expected.tried = None,
                "unfinished" => expected.unfinished = 0,
                "once" => expected.once = None,
                "wait" => expected.wait = 0,
                "entry" => expected.entry_wanted = false,
                "root" => expected.root = None,
                "oldest" => expected.oldest = None,
                other => panic!("{other}"),
            }
            assert_eq!(Record::parse(&with_lines(&lines)), Ok(expected), "{field} = {nonsense}");
        }
    }
    // Nobody waits for minutes because of a number.
    assert_eq!(Record::parse(&with_lines("wait = 200\n")).unwrap().wait(), LONGEST_WAIT);
    // Lines in another order, without some, twice, empty, and with other
    // blanks and ends.
    let odd = Record::parse(&with_lines("\n\nwait=7\r\n  current   =   0.6.0  \ncurrent = 0.7.0\n = \n")).unwrap();
    assert_eq!(odd, Record { current: Some("0.7.0".into()), wait: 7, ..Record::default() });
}

#[test]
fn lines_of_a_later_version_are_kept() {
    let mut record = Record::parse(&with_lines("current = 0.7.0\ncolour = blue\nsomething\nwait = 0\n")).unwrap();
    record.ask_once(Some(Once::Safe));
    let text = String::from_utf8(record.bytes().to_vec()).unwrap();
    assert!(text.contains("\noldest =\ncolour = blue\nsomething\ncheck = "), "{text}");
    assert_eq!(Record::parse(&record.bytes()), Ok(record));

    // As many of them as always fit, whatever the others grow to.
    let line = "y".repeat(48);
    let many: String = (0..8).map(|number| format!("{number}{line}\n")).collect();
    let mut record = Record::parse(&with_lines(&many)).unwrap();
    assert_eq!(record.unknown.lines().count(), 3);
    let long = Some("9".repeat(24));
    (record.current, record.previous, record.trying) = (long.clone(), long.clone(), long.clone());
    (record.tried, record.failed, record.oldest, record.root) = (long.clone(), long.clone(), long, Some(ROOT));
    assert_eq!(Record::parse(&record.bytes()), Ok(record));
}

#[test]
fn any_bytes_are_read_and_acted_on_without_a_panic() {
    let mut dice = Dice(0xD1CE);
    let installed = [kernels(&[]), kernels(&["0.6.0"]), kernels(&["0.7.0", "0.8.0", "1a", "10", "9"])];
    let choices = [Choice::Normal, Choice::Safe, Choice::Recovery, Choice::Version("0.8.0".into()), Choice::Version("..".into())];
    let words = ["0.6.0", "0.7.0", "0.8.0", "0.8.0-b", "", "..", "2", "255", "safe", "previous", "check", "wanted", "\u{1F642}"];
    for turn in 0..60_000 {
        let mut bytes = if turn % 2 == 0 {
            // Fields that go together, with values that do not.
            let mut lines = String::new();
            for key in ["current", "previous", "trying", "tried", "unfinished", "once", "wait", "entry", "root", "oldest", "new"] {
                if dice.below(4) > 0 {
                    lines.push_str(&format!("{key} = {}\n", words[dice.below(words.len())]));
                }
            }
            with_lines(&lines)
        } else {
            daily().bytes()
        };
        if turn % 3 == 0 {
            let at = dice.below(RECORD_BYTES);
            bytes[at] = dice.below(256) as u8;
        }
        let mut record = Record::parse(&bytes).unwrap_or_else(|_| Record::lost());
        let kernels = &installed[dice.below(installed.len())];
        let key = dice.below(4) == 0;
        let was_new = record.trying.clone();
        let start = match record.next(key, kernels) {
            Next::Start(start) => Some(start),
            Next::Ask { seconds, marked, otherwise, .. } => {
                assert!((1..=LONGEST_WAIT).contains(&seconds));
                let offers = record.offers(kernels);
                assert_eq!(offers.is_empty(), kernels.iter().all(|kernel| !record.can_read_root(kernel)));
                for (index, (choice, version)) in offers.iter().enumerate().skip(3) {
                    assert_eq!(*choice, Choice::Version(version.clone()));
                    // None is there twice under another name.
                    assert!(offers[..index].iter().all(|(other, same)| matches!(other, Choice::Safe | Choice::Recovery) || same != version));
                }
                if !offers.is_empty() {
                    for named in [marked, otherwise] {
                        assert!(offers.iter().any(|(choice, _)| *choice == named), "{named:?} of {offers:?}");
                    }
                }
                // Each one that is offered does what it says.
                for (choice, version) in &offers {
                    assert_eq!(record.clone().choose(choice, kernels).unwrap().version, *version);
                }
                record.choose(&choices[dice.below(choices.len())], kernels)
            }
        };
        if let Some(start) = start {
            assert!(kernels.contains(&start.version) && record.can_read_root(&start.version));
            assert!(start.options.manager);
            // Only an update is tried, and there is a way back if there is
            // another kernel at all.
            if let Some(back) = &start.options.trial {
                assert_eq!(was_new.as_deref(), Some(start.version.as_str()));
                assert_eq!(record.tried.as_ref(), Some(&start.version));
                assert_ne!(*back, start.version);
                assert!(record.can_start(back, kernels) || record.startable(kernels) == [&start.version]);
            }
            // What runs has not been left for something else.
            assert!(start.options.refused.is_none_or(|refused| !is_same(&refused, &start.version)));
            if dice.below(3) == 0 {
                record.stopped_at_the_lock(&start.version, start.options.safe);
                assert_eq!(Record::parse(&record.bytes()).as_ref(), Ok(&record));
            }
            record.started_well(&start.version, start.options.safe, start.options.trial.as_deref());
        }
        assert_eq!(Record::parse(&record.bytes()), Ok(record));
    }
}

// --- What a start does -----------------------------------------------------

#[test]
fn every_day() {
    let kernels = kernels(&["0.6.0", "0.7.0"]);
    let mut record = daily();
    assert_eq!(record.next(false, &kernels), Next::Start(Start { version: "0.7.0".into(), options: plain() }));
    assert_eq!(record, Record { unfinished: 1, ..daily() });
    assert!(record.started_well("0.7.0", false, None));
    assert_eq!(record, daily());
    // Nothing more to say, so nothing to write.
    assert!(!record.started_well("0.7.0", false, None));
}

#[test]
fn an_update_that_works() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = daily();
    assert!(record.try_version("0.8.0"));
    assert_eq!(record, Record { trying: Some("0.8.0".into()), ..daily() });
    let start = started(record.next(false, &kernels));
    assert_eq!(start, Start { version: "0.8.0".into(), options: Options { trial: Some("0.7.0".into()), ..plain() } });
    assert_eq!(record, Record { tried: Some("0.8.0".into()), ..daily() });
    assert!(record.started_well("0.8.0", false, Some("0.7.0")));
    let updated = Record { current: Some("0.8.0".into()), previous: Some("0.7.0".into()), ..daily() };
    assert_eq!(record, updated);
    assert_eq!(started(record.next(false, &kernels)), Start { version: "0.8.0".into(), options: plain() });
}

#[test]
fn an_update_that_does_not() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = daily();
    record.try_version("0.8.0");
    started(record.next(false, &kernels));
    // It never says that it is there, and the next start is here again.
    let start = started(record.next(false, &kernels));
    assert_eq!(start, Start { version: "0.7.0".into(), options: Options { refused: Some("0.8.0".into()), ..plain() } });
    assert_eq!(record, Record { unfinished: 1, failed: Some("0.8.0".into()), ..daily() });
    record.started_well("0.7.0", false, None);
    // The user is told once.
    assert_eq!(started(record.next(false, &kernels)).options, plain());
    // It can be tried again.
    assert!(record.try_version("0.8.0"));
    assert_eq!(started(record.next(false, &kernels)).version, "0.8.0");
}

#[test]
fn a_kernel_the_firmware_refuses() {
    // The boot manager asks again without the one that could not be loaded.
    let all = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = daily();
    record.try_version("0.8.0");
    assert_eq!(started(record.next(false, &all)).version, "0.8.0");
    let start = started(record.next(false, &all[..2]));
    assert_eq!((start.version.as_str(), start.options.refused.as_deref()), ("0.7.0", Some("0.8.0")));

    let mut record = daily();
    assert_eq!(started(record.next(false, &all)).version, "0.7.0");
    let next = record.next(false, &all[..1]);
    assert_eq!(next, asks(AskWhy::CannotStart("0.7.0".into()), Choice::Normal, 10));
    assert_eq!(record.choose(&Choice::Normal, &all[..1]).unwrap().version, "0.6.0");
    // It is asked again as long as nobody has put that right: the record goes
    // on naming the version that should be used.
    assert_eq!(record.current(), Some("0.7.0"));
    assert!(!record.started_well("0.6.0", false, None));
}

#[test]
fn what_has_worked_comes_before_what_has_not() {
    let mut record = daily();
    record.try_version("0.8.0");
    let all = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    started(record.next(false, &all));
    // It has failed. Its kernel stays until there is another update.
    started(record.next(false, &all));
    record.started_well("0.7.0", false, None);
    assert_eq!(record, Record { failed: Some("0.8.0".into()), ..daily() });
    // The kernel of 0.7.0 cannot be read any more, and nobody is there.
    let left = kernels(&["0.6.0", "0.8.0"]);
    let next = record.next(false, &left);
    assert_eq!(next, asks(AskWhy::CannotStart("0.7.0".into()), Choice::Normal, 10));
    assert_eq!(record.choose(&Choice::Normal, &left).unwrap().version, "0.6.0");
    // An update that comes to such a computer goes back to a version it has,
    // which can also be chosen in its place.
    record.try_version("0.8.0");
    let offers = record.offers(&left);
    assert_eq!(offers[0], (Choice::Normal, "0.8.0".into()));
    assert_eq!(offers[3..], [(Choice::Version("0.6.0".into()), "0.6.0".into())]);
    // The same if the record does not name that one either.
    for previous in [record.previous.clone(), None] {
        let mut record = Record { previous, ..record.clone() };
        let start = started(record.next(false, &left));
        assert_eq!((start.version.as_str(), start.options.trial.as_deref()), ("0.8.0", Some("0.6.0")));
        assert!(matches!(record.next(false, &left), Next::Ask { why: AskWhy::CannotStart(_), .. }));
        let start = record.choose(&Choice::Normal, &left).unwrap();
        assert_eq!((start.version.as_str(), start.options.refused.as_deref()), ("0.6.0", Some("0.8.0")));
    }
}

#[test]
fn the_only_kernel_there_is() {
    let only = kernels(&["0.8.0"]);
    let mut record = daily();
    record.try_version("0.8.0");
    assert_eq!(started(record.next(false, &only)).options.trial.as_deref(), Some("0.7.0"));
    // It is started again although it has failed, but nobody is told that the
    // computer has left it.
    let mut again = record.clone();
    assert!(matches!(again.next(false, &only), Next::Ask { why: AskWhy::CannotStart(_), .. }));
    let start = again.choose(&Choice::Normal, &only).unwrap();
    assert_eq!((start.version.as_str(), start.options), ("0.8.0", plain()));
    // If it works, it is the one that is used.
    assert!(record.started_well("0.8.0", false, Some("0.7.0")));
    assert_eq!(started(record.next(false, &only)), Start { version: "0.8.0".into(), options: plain() });
}

#[test]
fn an_update_that_helps_where_the_version_that_is_used_does_not_start() {
    // The kernel of 0.7.0 is lost, so 0.6.0 runs, and somebody installs an update.
    let left = kernels(&["0.6.0", "0.8.0"]);
    let mut record = daily();
    assert!(record.try_version("0.8.0"));
    let start = started(record.next(false, &left));
    assert_eq!((start.version.as_str(), start.options.trial.as_deref()), ("0.8.0", Some("0.6.0")));
    assert!(record.started_well("0.8.0", false, Some("0.6.0")));
    // What one can go back to is what the computer would have gone back to by itself, and
    // not the version that cannot be started.
    assert_eq!((record.current(), record.version_before(&left)), (Some("0.8.0"), Some("0.6.0")));
    assert!(record.needs("0.6.0") && record.may_use("0.6.0", "0.8.0"));
}

#[test]
fn a_record_that_cannot_be_written() {
    // The medium is read only, so each start finds the same record: an update
    // would be tried for ever. The boot manager goes on without it.
    let all = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut on_the_disk = daily();
    on_the_disk.try_version("0.8.0");
    for _ in 0..3 {
        let mut record = on_the_disk.clone();
        assert!(started(record.next(false, &all)).options.trial.is_some());
        let mut record = on_the_disk.clone();
        let start = started(record.next(false, &all[..2]));
        assert_eq!(start, Start { version: "0.7.0".into(), options: Options { refused: Some("0.8.0".into()), ..plain() } });
    }
}

#[test]
fn what_was_brought_waits_and_what_has_failed_goes() {
    let mut record = daily();
    let left = |record: &Record| ["0.5.0", "0.6.0", "0.7.0", "0.8.0"].map(|version| record.may_use(version, "0.7.0"));
    assert_eq!(left(&record), [false, true, true, true]);
    record.try_version("0.8.0");
    assert_eq!(left(&record), [false, true, true, true]);
    record.failed = Some("0.8.0".into());
    record.trying = None;
    assert_eq!(left(&record), [false, true, true, false]);
    // It is not needed for a start, so its kernel goes at once.
    assert!(!daily().needs("0.8.0"));
}

#[test]
fn an_update_without_a_kernel_has_failed() {
    let kernels = kernels(&["0.6.0", "0.7.0"]);
    let mut record = daily();
    record.try_version("0.8.0");
    let start = started(record.next(false, &kernels));
    assert_eq!(start, Start { version: "0.7.0".into(), options: Options { refused: Some("0.8.0".into()), ..plain() } });
    assert_eq!(record, Record { unfinished: 1, failed: Some("0.8.0".into()), ..daily() });
}

#[test]
fn what_has_failed_can_be_looked_up() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0", "0.9.0"]);
    let mut record = daily();
    assert_eq!(record.failed(), None);
    record.try_version("0.8.0");
    started(record.next(false, &kernels));
    // Its first start is under way: nothing has failed yet.
    assert_eq!(record.failed(), None);
    // From the next start on, whatever comes then, going back as well.
    for _ in 0..3 {
        started(record.next(false, &kernels));
        record.started_well("0.7.0", false, None);
        assert_eq!(record.failed(), Some("0.8.0"));
    }
    assert!(record.go_back(&kernels));
    assert_eq!(record.failed(), Some("0.8.0"));
    // Until another one is tried, or the same.
    assert!(!record.clone().try_version("0.6.0"));
    let mut again = record.clone();
    for (record, version) in [(&mut again, "0.8.0"), (&mut record, "0.9.0")] {
        assert!(record.try_version(version));
        assert_eq!(record.failed(), None);
    }
    // One that is started by hand and works has not failed.
    let mut lost = Record { current: None, failed: Some("0.8.0".into()), ..daily() };
    assert_eq!(lost.choose(&Choice::Version("0.8.0".into()), &kernels).unwrap().version, "0.8.0");
    assert!(!lost.clone().started_well("0.8.0", true, None));
    assert!(lost.started_well("0.8.0", false, None));
    assert_eq!(lost.failed(), None);
}

#[test]
fn an_update_to_the_version_that_is_used_is_none() {
    let kernels = kernels(&["0.7.0"]);
    assert!(!daily().try_version("0.7.0"));
    // A record can say so nevertheless.
    for field in ["trying", "tried"] {
        let mut record = Record::parse(&with_lines(&format!("current = 0.7.0\n{field} = 0.7.0\n"))).unwrap();
        let start = started(record.next(false, &kernels));
        assert_eq!((start.version.as_str(), start.options.trial), ("0.7.0", None));
        assert_eq!((record.trying(), record.unfinished), (None, 1));
        record.started_well("0.7.0", false, None);
        assert_eq!(record.current(), Some("0.7.0"));
        assert_eq!(record.previous, None);
    }
}

#[test]
fn for_one_start_only() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let safe = Options { safe: true, ..plain() };
    for (once, version, options, unfinished) in [
        (Once::Safe, "0.7.0", safe.clone(), 0),
        (Once::Recovery, "0.7.0", Options { recovery: true, ..safe }, 0),
        (Once::Check, "0.7.0", Options { check: true, ..plain() }, 1),
        (Once::Previous, "0.6.0", plain(), 0),
    ] {
        let mut record = daily();
        record.ask_once(Some(once));
        assert_eq!(started(record.next(false, &kernels)), Start { version: version.into(), options }, "{once:?}");
        assert_eq!(record, Record { unfinished, ..daily() }, "{once:?}");
    }
    // An update waits for the start after it.
    for once in [Once::Safe, Once::Recovery, Once::Previous] {
        let mut record = daily();
        record.try_version("0.8.0");
        record.ask_once(Some(once));
        assert_ne!(started(record.next(false, &kernels)).version, "0.8.0");
        assert_eq!(started(record.next(false, &kernels)).version, "0.8.0", "{once:?}");
    }
    // A check that was asked for is done whatever comes in between.
    let mut record = daily();
    record.ask_once(Some(Once::Check));
    assert!(matches!(record.next(false, &kernels[..1]), Next::Ask { why: AskWhy::CannotStart(_), .. }));
    for choice in [Choice::Normal, Choice::Safe, Choice::Version("0.6.0".into())] {
        let mut record = record.clone();
        assert!(record.choose(&choice, &kernels).unwrap().options.check, "{choice:?}");
        assert!(!record.choose(&choice, &kernels).unwrap().options.check, "{choice:?}");
    }
    // It can be taken back.
    let mut record = daily();
    record.ask_once(Some(Once::Safe));
    record.ask_once(None);
    assert_eq!(started(record.next(false, &kernels)).options, plain());
}

#[test]
fn asked_for_before() {
    let kernels = kernels(&["0.7.0"]);
    let asked = asks(AskWhy::AskedBefore, Choice::Normal, 30);
    let mut record = daily();
    record.ask_once(Some(Once::Choices));
    assert_eq!(record.next(false, &kernels), asked);
    // Turned off without an answer: the next start is as ever.
    assert_eq!(record, daily());
    // The version before is not there, or there is none.
    record.ask_once(Some(Once::Previous));
    assert_eq!(record.next(false, &kernels), asked);
    let mut record = Record { previous: None, ..daily() };
    record.ask_once(Some(Once::Previous));
    assert_eq!(record.next(false, &kernels), asked);
    // Safe mode of a version that cannot be started.
    for once in [Once::Safe, Once::Recovery] {
        let mut record = daily();
        record.ask_once(Some(once));
        assert_eq!(record.next(false, &kernels[..0]), asked);
    }
}

/// Recovery is there for a version that cannot be started, so it comes with another one.
#[test]
fn recovery_does_not_need_the_version_that_is_used() {
    let mut record = daily();
    record.ask_once(Some(Once::Recovery));
    let start = started(record.next(false, &kernels(&["0.6.0", "0.8.0"])));
    assert_eq!(start, Start { version: "0.6.0".into(), options: Options { safe: true, recovery: true, ..plain() } });
    // Only that start: the record says what it has said, and the next one asks again.
    assert_eq!(record, daily());
    assert!(matches!(record.next(false, &kernels(&["0.6.0"])), Next::Ask { why: AskWhy::CannotStart(_), .. }));
}

#[test]
fn two_starts_that_did_not_get_there() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = daily();
    started(record.next(false, &kernels));
    started(record.next(false, &kernels));
    let before = record.clone();
    let next = record.next(false, &kernels);
    assert_eq!(next, asks(AskWhy::Unfinished(2), Choice::Safe, 30));
    assert_eq!(record, before);

    // Nobody is there: a normal start, which may be the good one.
    let mut unattended = record.clone();
    assert_eq!(unattended.choose(&Choice::Normal, &kernels).unwrap().options, plain());
    assert_eq!(unattended.unfinished, 3);
    unattended.started_well("0.7.0", false, None);
    assert_eq!(unattended, daily());

    // Safe mode shows nothing about the usual start.
    let start = record.choose(&Choice::Safe, &kernels).unwrap();
    assert!(start.options.safe);
    assert_eq!(record, before);
    assert!(!record.started_well("0.7.0", true, None));
    assert_eq!(record, before);

    // What was asked for in there is done without another question: the check
    // of the volume, or an update that may help.
    let mut checked = record.clone();
    checked.ask_once(Some(Once::Check));
    assert!(started(checked.next(false, &kernels)).options.check);
    record.try_version("0.8.0");
    assert_eq!(started(record.next(false, &kernels)).options.trial.as_deref(), Some("0.7.0"));
    // If it does not help either, there is a question again.
    assert!(matches!(record.next(false, &kernels), Next::Ask { why: AskWhy::Unfinished(2), .. }));
    assert_eq!(record.choose(&Choice::Normal, &kernels).unwrap().options.refused.as_deref(), Some("0.8.0"));
}

/// Whoever is asked for the password of the disk and switches the computer off has said nothing
/// about the version that asks.
#[test]
fn starts_that_ended_at_the_lock_of_the_disk() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = daily();
    for _ in 0..5 {
        assert_eq!(started(record.next(false, &kernels)).options, plain());
        assert!(record.stopped_at_the_lock("0.7.0", false));
        assert_eq!(record, daily());
    }
    // An update is tried once more, and goes on being one that is tried.
    record.try_version("0.8.0");
    for _ in 0..3 {
        assert_eq!(started(record.next(false, &kernels)).options.trial.as_deref(), Some("0.7.0"));
        assert!(record.stopped_at_the_lock("0.8.0", false));
    }
    assert_eq!(started(record.next(false, &kernels)).options.trial.as_deref(), Some("0.7.0"));
    assert!(record.started_well("0.8.0", false, Some("0.7.0")));
    assert_eq!((record.current(), record.previous()), (Some("0.8.0"), Some("0.7.0")));
    // It takes nothing back that another start has left, and safe mode has never counted.
    let mut record = Record { unfinished: 1, ..daily() };
    assert!(!record.stopped_at_the_lock("0.7.0", true));
    assert!(!record.stopped_at_the_lock("0.6.0", false));
    started(record.next(false, &kernels));
    assert!(record.stopped_at_the_lock("0.7.0", false));
    assert_eq!(record.unfinished, 1);
}

#[test]
fn the_count_does_not_run_over() {
    let kernels = kernels(&["0.7.0"]);
    let mut record = Record { unfinished: 254, ..daily() };
    for _ in 0..3 {
        record.choose(&Choice::Normal, &kernels);
    }
    assert_eq!(record.unfinished, 255);
}

#[test]
fn asking_changes_nothing() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut updating = daily();
    updating.try_version("0.8.0");
    let mut failed = updating.clone();
    started(failed.next(false, &kernels));
    let asked = [Once::Safe, Once::Recovery, Once::Choices, Once::Previous, Once::Check];
    let asked = asked.map(|once| Record { once: Some(once), ..daily() });
    let records = [daily(), updating, failed, Record { unfinished: 7, ..daily() }, Record::lost()];
    for record in records.into_iter().chain(asked) {
        // With a key, and where the choices are shown at every start.
        let mut with_key = record.clone();
        let Next::Ask { why: AskWhy::Key, seconds: 30, otherwise, .. } = with_key.next(true, &kernels) else {
            panic!("not asked");
        };
        assert_eq!(with_key, record);
        // Whoever does not answer gets the start there would have been.
        let without = match record.clone().next(false, &kernels) {
            Next::Start(start) => start,
            Next::Ask { otherwise, .. } => record.clone().choose(&otherwise, &kernels).unwrap(),
        };
        assert_eq!(with_key.choose(&otherwise, &kernels), Some(without));
        if record.once.is_some() {
            continue;
        }
        let mut always = Record { wait: 5, ..record.clone() };
        let same = always.clone();
        let Next::Ask { why, .. } = always.next(false, &kernels) else {
            panic!("not asked");
        };
        assert!(record.unfinished > 0 || record.current.is_none() || why == AskWhy::Always);
        assert_eq!(always, same);
    }
}

#[test]
fn what_is_offered() {
    let all = kernels(&["0.6.0", "0.8.0", "0.7.0"]);
    let shown = |record: &Record, kernels: &[String]| -> Vec<String> {
        record.offers(kernels).iter().map(|(choice, version)| format!("{choice:?} {version}")).collect()
    };
    let mut record = daily();
    assert_eq!(shown(&record, &all), ["Normal 0.7.0", "Safe 0.7.0", "Recovery 0.7.0", "Version(\"0.6.0\") 0.6.0"]);
    record.try_version("0.8.0");
    assert_eq!(shown(&record, &all)[..2], ["Normal 0.8.0", "Safe 0.7.0"]);
    assert_eq!(shown(&record, &all[2..]), ["Normal 0.7.0", "Safe 0.7.0", "Recovery 0.7.0"]);
    // Nobody knows which one: all of them, the latest first.
    let lost = ["Normal 0.8.0", "Safe 0.8.0", "Recovery 0.8.0", "Version(\"0.7.0\") 0.7.0", "Version(\"0.6.0\") 0.6.0"];
    assert_eq!(shown(&Record::lost(), &all), lost);
    // The one that is used is not there.
    let missing = ["Normal 0.6.0", "Safe 0.6.0", "Recovery 0.6.0", "Version(\"0.8.0\") 0.8.0"];
    assert_eq!(shown(&daily(), &all[..2]), missing);
    assert_eq!(shown(&daily(), &[]), [""; 0]);
}

#[test]
fn a_lost_record_is_made_again() {
    let all = kernels(&["0.6.0", "0.10.0", "0.9.0"]);
    let mut record = Record::parse(&[0; RECORD_BYTES]).unwrap_or_else(|_| Record::lost());
    let next = record.next(false, &all);
    assert_eq!(next, asks(AskWhy::NoRecord, Choice::Normal, 10));
    assert_eq!(record, Record::lost());

    // Without an answer it is the latest.
    let mut unattended = record.clone();
    let start = unattended.choose(&Choice::Normal, &all).unwrap();
    assert_eq!(start, Start { version: "0.10.0".into(), options: Options { manager: true, ..Options::default() } });
    assert_eq!((unattended.current(), unattended.version_before(&all)), (Some("0.10.0"), Some("0.9.0")));
    assert_eq!((unattended.unfinished, unattended.wait()), (1, WAIT_BESIDE_OTHERS));

    // Somebody knows that the latest is not the right one.
    let start = record.choose(&Choice::Version("0.9.0".into()), &all).unwrap();
    assert_eq!((start.version.as_str(), start.options.trial), ("0.9.0", None));
    assert_eq!((record.current(), record.version_before(&all)), (Some("0.9.0"), Some("0.10.0")));
    assert!(record.started_well("0.9.0", false, None));

    // There is nothing to start, and nothing to write.
    let mut record = Record::lost();
    assert!(matches!(record.next(false, &[]), Next::Ask { why: AskWhy::NoRecord, .. }));
    assert_eq!(record.choose(&Choice::Normal, &[]), None);
    assert_eq!(record, Record::lost());
}

#[test]
fn a_record_made_anew_by_the_system_that_runs() {
    // It is that system that is used, and not the latest one: this one works.
    let all = kernels(&["0.6.0", "0.10.0", "0.9.0"]);
    let record = Record::made_anew("0.9.0", ROOT, &all).unwrap();
    assert_eq!((record.current(), record.version_before(&all)), (Some("0.9.0"), Some("0.10.0")));
    assert_eq!((record.root(), record.wait(), record.once()), (Some(ROOT), WAIT_BESIDE_OTHERS, None));
    // Alone it has none before it, and one without its own kernel counts all the same: the
    // kernel is written as well.
    assert_eq!(Record::made_anew("0.9.0", ROOT, &kernels(&["0.9.0"])).unwrap().version_before(&all), None);
    assert_eq!(Record::made_anew("0.9.0", ROOT, &[]).unwrap().current(), Some("0.9.0"));
    assert_eq!(Record::made_anew("../x", ROOT, &all), None);
    // It is one that can be read again.
    assert_eq!(Record::parse(&record.bytes()), Ok(record));
}

#[test]
fn a_record_that_names_an_update_but_no_version() {
    // There is nothing an update could go back to.
    let kernels = kernels(&["0.7.0", "0.8.0"]);
    let mut record = Record::parse(&with_lines("trying = 0.8.0\ntried = 0.9.0\n")).unwrap();
    assert!(matches!(record.next(false, &kernels), Next::Ask { why: AskWhy::NoRecord, .. }));
    let start = record.choose(&Choice::Version("0.7.0".into()), &kernels).unwrap();
    assert_eq!((start.options.trial, start.options.refused.as_deref()), (None, Some("0.9.0")));
    assert_eq!((record.current(), record.trying(), record.tried.as_deref()), (Some("0.7.0"), None, None));
}

#[test]
fn going_back_for_good() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = Record { unfinished: 2, ..daily() };
    record.try_version("0.8.0");
    record.ask_once(Some(Once::Previous));
    assert!(record.go_back(&kernels));
    assert_eq!(record, Record { current: Some("0.6.0".into()), previous: Some("0.7.0".into()), ..daily() });
    assert_eq!(started(record.next(false, &kernels)).version, "0.6.0");
    assert!(record.started_well("0.6.0", false, None));
    // And forth again.
    assert!(record.go_back(&kernels));
    assert_eq!(record, daily());

    assert!(!record.go_back(&kernels[1..]));
    assert!(!Record { previous: None, ..daily() }.go_back(&kernels));
    assert!(!Record { previous: Some("0.7.0".into()), ..daily() }.go_back(&kernels));
    assert_eq!(record, daily());
}

#[test]
fn going_back_in_the_first_start_of_a_new_version() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = daily();
    record.try_version("0.8.0");
    started(record.next(false, &kernels));
    // It has not said yet that it works. The version before it is the one that
    // is still named as the one that is used, not the one before that.
    assert_eq!(record.version_before(&kernels), Some("0.7.0"));
    let mut back = record.clone();
    assert!(back.go_back(&kernels));
    assert_eq!(back, daily());
    // The same for one start.
    let mut once = record.clone();
    once.ask_once(Some(Once::Previous));
    assert_eq!(started(once.next(false, &kernels)).version, "0.7.0");
    // And if it has said so, it comes to the same.
    assert!(record.started_well("0.8.0", false, None));
    assert_eq!(record.version_before(&kernels), Some("0.7.0"));
    assert!(record.go_back(&kernels));
    assert_eq!(record.current(), Some("0.7.0"));

    // Where it has failed, the choices have the one before the one that is used.
    let mut failed = daily();
    failed.try_version("0.8.0");
    started(failed.next(false, &kernels));
    failed.next(true, &kernels);
    assert_eq!(failed.offers(&kernels).last(), Some(&(Choice::Version("0.6.0".into()), "0.6.0".into())));
}

#[test]
fn the_version_before_makes_room() {
    let mut record = daily();
    assert!(record.forget_previous());
    assert!(!record.needs("0.6.0"));
    assert_eq!(record.version_before(&kernels(&["0.6.0", "0.7.0"])), None);
    assert!(!record.forget_previous());
}

#[test]
fn a_version_that_cannot_read_the_volume_is_not_started() {
    let kernels = kernels(&["0.6.0", "0.7.0", "0.8.0"]);
    let mut record = daily();
    assert!(record.root_needs("0.7.0"));
    assert!(!record.root_needs("0.7.0"));
    assert_eq!(record.version_before(&kernels), None);
    assert!(!record.go_back(&kernels));
    assert_eq!(record.offers(&kernels).len(), 3);
    assert_eq!(record.choose(&Choice::Version("0.6.0".into()), &kernels), None);
    record.ask_once(Some(Once::Previous));
    assert!(matches!(record.next(false, &kernels), Next::Ask { why: AskWhy::AskedBefore, .. }));
    assert!(!record.try_version("0.6.9"));
    assert!(record.try_version("0.8.0"));
    // It never becomes less, and nonsense does not count.
    assert!(!record.root_needs("0.5.0"));
    assert!(!record.root_needs("99/1"));
    assert_eq!(record.oldest.as_deref(), Some("0.7.0"));

    // A new version that has changed the volume before it had proved itself,
    // which none may do: the old one would find nothing.
    started(record.next(false, &kernels));
    record.root_needs("0.8.0");
    let next = record.next(false, &kernels);
    assert_eq!(next, asks(AskWhy::CannotStart("0.7.0".into()), Choice::Normal, 10));
    assert_eq!(record.choose(&Choice::Normal, &kernels).unwrap().version, "0.8.0");
    // None can: then there is nothing to choose either.
    record.root_needs("0.9.0");
    assert_eq!(record.offers(&kernels), []);
    // What was needed before a version was finished, the finished one can do.
    let mut tester = Record::new("0.8.0-beta", ROOT).unwrap();
    assert!(tester.root_needs("0.8.0-beta"));
    assert!(tester.try_version("0.8.0"));
    // A record that names a version nobody has ever heard of.
    let mut odd = Record::parse(&with_lines("current = 0.7.0\noldest = 99999999999999999999.zz\n")).unwrap();
    assert!(matches!(odd.next(false, &kernels), Next::Ask { why: AskWhy::CannotStart(_), .. }));
    assert_eq!(odd.choose(&Choice::Normal, &kernels), None);
}

#[test]
fn a_start_says_nothing_about_another_version() {
    let mut record = daily();
    started(record.next(false, &kernels(&["0.7.0"])));
    let before = record.clone();
    for (version, safe) in [("0.6.0", false), ("0.9.0", false), ("", false), ("0.7.0", true)] {
        assert!(!record.started_well(version, safe, None));
    }
    assert_eq!(record, before);
}

#[test]
fn small_and_large_letters_are_the_same_version() {
    let kernels = kernels(&["0.7.0-RC1"]);
    let mut record = Record::new("0.7.0-rc1", ROOT).unwrap();
    assert_eq!(started(record.next(false, &kernels)).version, "0.7.0-rc1");
    assert!(record.needs("0.7.0-RC1"));
    assert!(record.started_well("0.7.0-Rc1", false, None));
    assert!(!record.try_version("0.7.0-RC1"));
}

#[test]
fn what_the_running_system_says() {
    let mut record = Record::new("0.7.0", ROOT).unwrap();
    assert!(record.is_entry_wanted());
    record.entry_made();
    assert!(!record.is_entry_wanted());
    record.set_wait(WAIT_BESIDE_OTHERS);
    assert_eq!(record.wait(), 5);
    record.set_wait(255);
    assert_eq!(record.wait(), LONGEST_WAIT);
    for nonsense in ["", "..", "1/2", "a b"] {
        assert!(!record.try_version(nonsense));
    }
    assert!(!Record::lost().try_version("0.8.0"));
    record.try_version("0.8.0");
    record.previous = Some("0.6.0".into());
    record.tried = Some("0.7.1".into());
    for (version, needed) in [("0.6.0", true), ("0.7.0", true), ("0.7.1", true), ("0.8.0", true), ("0.5.0", false), ("", false)] {
        assert_eq!(record.needs(version), needed, "{version}");
    }
}

/// Whether the made-up version of [`a_long_life`] gets to the desktop.
fn works(version: &str) -> bool {
    version.bytes().last().is_some_and(|digit| digit % 3 != 0)
}

#[test]
fn a_long_life() {
    // Updates that work and that do not, everything that can be asked for, keys
    // and answers at random, and starts that are cut off, all mixed.
    let mut dice = Dice(0x11FE);
    let mut kernels = kernels(&["1.1"]);
    let mut record = Record::new("1.1", ROOT).unwrap();
    // The update that has been entered and not started yet, and the one whose
    // first start did not say that it works.
    let mut waiting: Option<String> = None;
    let mut failed: Option<String> = None;
    let (mut updates, mut trials, mut asked) = (0, 0, 0);
    for turn in 0..50_000 {
        let next = record.next(dice.below(8) == 0, &kernels);
        let is_somebody_there = dice.below(2) == 0;
        let start = match next {
            Next::Start(start) => start,
            Next::Ask { otherwise, .. } => {
                asked += 1;
                let mut offers = record.offers(&kernels);
                let choice = if is_somebody_there { offers.swap_remove(dice.below(offers.len())).0 } else { otherwise };
                record.choose(&choice, &kernels).unwrap()
            }
        };
        record = Record::parse(&record.bytes()).unwrap();

        // Of a first start that did not get there, the next one hears, and
        // only that one.
        assert_eq!(start.options.refused, failed.take(), "turn {turn}");
        if start.options.trial.is_some() {
            // Each update has one first start, however it ends.
            assert_eq!(waiting.take().as_ref(), Some(&start.version), "turn {turn}");
            assert!(start.options.trial.as_deref().is_some_and(works));
            trials += 1;
        } else {
            // Any other start is one of a version that has worked before.
            assert!(works(&start.version), "turn {turn}: {start:?}");
        }
        if !works(&start.version) || dice.below(6) == 0 {
            // It stands still, or somebody has switched the computer off.
            failed = start.options.trial.is_some().then_some(start.version);
            continue;
        }

        record.started_well(&start.version, start.options.safe, start.options.trial.as_deref());
        if start.options.trial.is_some() {
            assert_eq!(record.current(), Some(start.version.as_str()));
            assert_eq!(record.version_before(&kernels), start.options.trial.as_deref());
        }
        match dice.below(10) {
            0..3 => {
                updates += 1;
                let version = format!("1.{}", updates + 1);
                kernels.retain(|kernel| record.needs(kernel) || *kernel == start.version);
                kernels.push(version.clone());
                assert!(record.try_version(&version));
                waiting = Some(version);
            }
            3 if record.go_back(&kernels) => waiting = None,
            4 => record.ask_once(Some([Once::Safe, Once::Recovery, Once::Choices, Once::Previous, Once::Check][dice.below(5)])),
            5 => record.set_wait(dice.below(3) as u8),
            _ => {}
        }
        assert!(kernels.len() <= 6, "{kernels:?}");
    }
    assert!(updates > 5_000 && trials > 3_000 && asked > 5_000, "{updates} {trials} {asked}");
}
