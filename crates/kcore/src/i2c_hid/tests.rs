use duffos_hid::samples::TOUCHPAD;
use duffos_hid::{Action, ContactMap, Features, FrameReader, PadFacts, Preferences, Role, Touchpad};

use super::*;
use crate::designware::Fault;
use crate::i2c_played::bench::Bench;
use crate::i2c_played::{Habits, Hand, Pad, Played, Trouble as Wrong};

/// Where the tables say that the descriptor is.
const AT: u16 = 0x20;

/// The descriptor of a touchpad as the standard shows one, with a register for output.
const EXAMPLE: [u8; DESCRIPTOR_BYTES] = [
    0x1E, 0x00, 0x00, 0x01, 0xDB, 0x01, 0x21, 0x00, 0x24, 0x00, 0x1B, 0x00, 0x25, 0x00, 0x11, 0x00, 0x22, 0x00, 0x23, 0x00, 0xF3, 0x04, 0x70, 0x06, 0x00,
    0x01, 0, 0, 0, 0,
];

fn pad(habits: Habits) -> Pad {
    Pad::new(0x2C, TOUCHPAD).with(habits)
}

fn bench(habits: Habits) -> Bench {
    Bench::with_pad(pad(habits))
}

fn with(change: impl FnOnce(&mut [u8; DESCRIPTOR_BYTES])) -> Result<Descriptor, DescriptorFault> {
    let mut bytes = EXAMPLE;
    change(&mut bytes);
    Descriptor::parse(&bytes)
}

#[test]
fn the_descriptor_is_read() {
    let descriptor = Descriptor::parse(&EXAMPLE).unwrap();
    assert_eq!((descriptor.report_descriptor, descriptor.report_descriptor_bytes), (0x21, 0x1DB));
    assert_eq!((descriptor.longest_input, descriptor.output), (0x1B, Some(0x25)));
    assert_eq!((descriptor.command, descriptor.data), (0x22, 0x23));
    assert_eq!((descriptor.vendor, descriptor.product), (0x04F3, 0x0670));
    // One that cannot be sent anything through a register.
    assert_eq!(with(|bytes| bytes[14] = 0).unwrap().output, None);
}

#[test]
fn a_descriptor_that_cannot_be_right_is_refused() {
    assert_eq!(with(|bytes| bytes[0] = 0x1C), Err(DescriptorFault::Length(0x1C)));
    assert_eq!(with(|bytes| bytes.fill(0)), Err(DescriptorFault::Length(0)));
    assert_eq!(with(|bytes| bytes.fill(0xFF)), Err(DescriptorFault::Length(0xFFFF)));
    assert_eq!(with(|bytes| bytes[3] = 2), Err(DescriptorFault::Version(0x200)));
    assert_eq!(with(|bytes| bytes[4..6].fill(0)), Err(DescriptorFault::NothingToReport));
    assert_eq!(with(|bytes| bytes[10] = 2), Err(DescriptorFault::NothingToReport));
    let faults = [DescriptorFault::Length(28), DescriptorFault::Version(0x201), DescriptorFault::NothingToReport];
    assert_eq!(faults.map(|fault| Trouble::Descriptor(fault).to_string()), [
        "what it says about itself makes no sense: a length of 28 bytes instead of 30",
        "what it says about itself makes no sense: version 2.01 of the protocol, which is not known",
        "what it says about itself makes no sense: no reports",
    ]);
}

#[test]
fn requests_are_written_as_the_standard_shows_them() {
    let descriptor = Descriptor::parse(&EXAMPLE).unwrap();
    assert_eq!(Request::register(0x0120).as_slice(), [0x20, 0x01]);
    assert_eq!(descriptor.reset().as_slice(), [0x22, 0, 0, 1]);
    assert_eq!(descriptor.set_power(true).as_slice(), [0x22, 0, 0, 8]);
    assert_eq!(descriptor.set_power(false).as_slice(), [0x22, 0, 1, 8]);
    assert_eq!(descriptor.get_report(Kind::Feature, 3).as_slice(), [0x22, 0, 0x33, 2, 0x23, 0]);
    // Numbers from 15 on have a byte of their own.
    assert_eq!(descriptor.get_report(Kind::Feature, 14).as_slice(), [0x22, 0, 0x3E, 2, 0x23, 0]);
    assert_eq!(descriptor.get_report(Kind::Feature, 15).as_slice(), [0x22, 0, 0x3F, 2, 15, 0x23, 0]);
    assert_eq!(descriptor.set_report(Kind::Feature, 200, 3).unwrap().as_slice(), [0x22, 0, 0x3F, 3, 200, 0x23, 0, 5, 0]);
    // The lights of a keyboard go to their register, or with a command if there is none.
    assert_eq!(descriptor.set_report(Kind::Output, 0, 1).unwrap().as_slice(), [0x25, 0, 3, 0]);
    let without = with(|bytes| bytes[14] = 0).unwrap();
    assert_eq!(without.set_report(Kind::Output, 1, 2).unwrap().as_slice(), [0x22, 0, 0x21, 3, 0x23, 0, 4, 0]);
    assert_eq!(descriptor.set_report(Kind::Feature, 1, 0xFFFD).unwrap().as_slice()[6..], [0xFF, 0xFF]);
    assert_eq!(descriptor.set_report(Kind::Feature, 1, 0xFFFE), None);
    assert_eq!(descriptor.set_report(Kind::Feature, 1, usize::MAX), None);
}

#[test]
fn answers_that_lie_about_their_length_are_seen() {
    assert_eq!(answer(&[5, 0, 1, 2, 3, 0, 0]), Answer::Report(&[1, 2, 3]));
    assert_eq!(answer(&[5, 0, 1, 2, 3]), Answer::Report(&[1, 2, 3]));
    assert_eq!(answer(&[0, 0, 9, 9]), Answer::Nothing);
    assert_eq!(answer(&[2, 0, 9, 9]), Answer::Nothing);
    assert_eq!(answer(&[0xFF; 20]), Answer::Nothing);
    assert_eq!(answer(&[]), Answer::Nothing);
    assert_eq!(answer(&[7]), Answer::Nothing);
    // Longer than what was read, and shorter than its own length.
    assert_eq!(answer(&[6, 0, 1, 2, 3]), Answer::Rubbish(6));
    assert_eq!(answer(&[1, 0, 1, 2, 3]), Answer::Rubbish(1));
    assert_eq!(answer(&[0x5A; 22]), Answer::Rubbish(0x5A5A));
}

#[test]
fn a_device_that_nobody_touches_is_asked_less_often() {
    let mut pace = Pace::new(1_000);
    assert_eq!(pace.next_ms(1_000, true), 10);
    assert_eq!(pace.next_ms(1_199, true), 10);
    assert_eq!(pace.next_ms(1_200, true), 30);
    assert_eq!(pace.next_ms(60_999, true), 30);
    assert_eq!(pace.next_ms(61_000, true), 100);
    assert_eq!(pace.next_ms(61_000, false), 30);
    pace.heard(70_000);
    assert_eq!(pace.next_ms(70_010, true), 10);
    // A clock that is behind harms nobody.
    assert_eq!(pace.next_ms(69_000, true), 10);
}

#[test]
fn a_device_that_answers_wrongly_is_not_asked_for_ever() {
    let wrong = |trust: &mut Trust| (0..Trust::MOST).map(|_| trust.wrong()).collect::<Vec<_>>();
    let mut trust = Trust::default();
    let verdicts = wrong(&mut trust);
    assert!(verdicts[..49].iter().all(|&verdict| verdict == Verdict::GoOn));
    assert_eq!(verdicts[49], Verdict::GiveUp);

    // Now and then something may go wrong.
    let mut trust = Trust::default();
    for _ in 0..1_000 {
        assert_eq!(trust.wrong(), Verdict::GoOn);
        trust.right(false);
    }
    // One that has reported something is started anew, but not for ever, and one that reports nothing
    // after that is given up.
    let mut trust = Trust::default();
    trust.right(true);
    assert_eq!(wrong(&mut trust)[49], Verdict::StartAnew);
    trust.right(false);
    assert_eq!(wrong(&mut trust)[49], Verdict::GiveUp);
    let mut trust = Trust::default();
    for _ in 0..5 {
        trust.right(true);
        assert_eq!(wrong(&mut trust)[49], Verdict::StartAnew);
    }
    trust.right(true);
    assert_eq!(wrong(&mut trust)[49], Verdict::GiveUp);
}

/// Everything until the device can report.
fn start(bench: &mut Bench) -> Result<(Descriptor, Vec<u8>), Trouble> {
    let descriptor = Descriptor::read(bench, AT)?;
    let mut room = vec![0; descriptor.longest_input.into()];
    descriptor.start(bench, &mut room)?;
    let mut room = vec![0; 8_192];
    let bytes = descriptor.read_report_descriptor(bench, &mut room)?.to_vec();
    Ok((descriptor, bytes))
}

#[test]
fn a_device_is_started() {
    let mut bench = bench(Habits::default());
    let (_, bytes) = start(&mut bench).unwrap();
    assert_eq!(bytes, TOUCHPAD);
    assert!(bench.pad().is_on() && !bench.pad().pulls());
    assert!(bench.now_ms() < 200, "{}", bench.now_ms());
    bench.assert_clean();
}

#[test]
fn a_device_may_be_slow_and_forgetful() {
    // It has slept, and is busy for a while after it was reset.
    let mut slow = bench(Habits { sleeps: 2, is_busy: 30, ..Habits::default() });
    assert!(start(&mut slow).is_ok());
    slow.assert_clean();
    // It says nothing at all when there is no news, but it does say that it has begun anew.
    let mut silent = bench(Habits { no_news: 0xFF, ..Habits::default() });
    assert!(start(&mut silent).is_ok());
    assert!(silent.now_ms() < 200);
    // It forgets to. It is waited for a second then and not five.
    let mut forgetful = bench(Habits { no_news: 0xFF, forgets_reset: true, ..Habits::default() });
    assert!(start(&mut forgetful).is_ok());
    assert!((1_000..1_500).contains(&forgetful.now_ms()), "{}", forgetful.now_ms());
    // Between the two it answers nonsense, which is nothing to wait for either.
    let mut confused = bench(Habits { rubbish: 5, ..Habits::default() });
    assert!(start(&mut confused).is_ok());
}

#[test]
fn why_a_device_cannot_be_used_is_known() {
    let why = |habits| start(&mut bench(habits)).unwrap_err();
    assert_eq!(why(Habits { is_missing: true, ..Habits::default() }), Trouble::Bus(Fault::NobodyAnswers(0x2C)));
    assert_eq!(why(Habits { sleeps: 3, ..Habits::default() }), Trouble::Bus(Fault::NobodyAnswers(0x2C)));
    assert_eq!(why(Habits { refuses: Some(1), ..Habits::default() }), Trouble::Bus(Fault::Refused));
    assert_eq!(why(Habits { refuses: Some(3), ..Habits::default() }), Trouble::Bus(Fault::Refused));
    assert_eq!(why(Habits { version: 0x0200, ..Habits::default() }), Trouble::Descriptor(DescriptorFault::Version(0x200)));
    assert_eq!(why(Habits { descriptor_bytes: 32, ..Habits::default() }), Trouble::Descriptor(DescriptorFault::Length(32)));
    assert_eq!(why(Habits { report_descriptor_bytes: Some(0), ..Habits::default() }), Trouble::Descriptor(DescriptorFault::NothingToReport));
    assert_eq!(why(Habits { report_descriptor_bytes: Some(0xFFFF), ..Habits::default() }), Trouble::TooLong(0xFFFF));
    // It is busy for ever after the reset. It is waited for five seconds, and then it does not answer.
    let mut busy = bench(Habits { is_busy: usize::MAX, ..Habits::default() });
    assert_eq!(start(&mut busy), Err(Trouble::Bus(Fault::NobodyAnswers(0x2C))));
    assert!((5_000..6_000).contains(&busy.now_ms()), "{}", busy.now_ms());
    let troubles = [Trouble::TooLong(9_000), Trouble::NoReport, Trouble::Stopped, Trouble::Bus(Fault::Refused)];
    assert_eq!(troubles.map(|trouble| trouble.to_string()), [
        "it wants to say 9000 bytes at once, which is too much",
        "it did not answer with the report that it was asked for",
        "the computer is being switched off",
        "it did not take what was written to it",
    ]);
}

/// A report descriptor that is longer than the device says ends early, and one that is shorter has
/// zeros behind it. Neither harms anybody.
#[test]
fn a_report_descriptor_of_another_length_is_no_danger() {
    for bytes in 1..TOUCHPAD.len() as u16 + 40 {
        let mut bench = bench(Habits { report_descriptor_bytes: Some(bytes), ..Habits::default() });
        let (_, read) = start(&mut bench).unwrap();
        assert_eq!(read.len(), usize::from(bytes));
        if let Ok(described) = duffos_hid::parse(&read) {
            duffos_hid::roles(&described);
        }
    }
}

#[test]
fn a_bus_that_hangs_is_not_waited_for_at_every_question() {
    let mut held = bench(Habits::default());
    held.played.get_mut().trouble = Wrong::Held;
    assert_eq!(start(&mut held), Err(Trouble::Bus(Fault::BusHeld)));
    let mut gone = bench(Habits::default());
    gone.played.get_mut().trouble = Wrong::Asleep;
    assert_eq!(start(&mut gone), Err(Trouble::Bus(Fault::Gone)));
    assert_eq!(gone.now_us, 0);
}

#[test]
fn a_computer_that_is_switched_off_waits_for_no_device() {
    for ends_ms in [0, 50, 110, 150, 1_000, 3_000] {
        let mut bench = bench(Habits { sleeps: 1, is_busy: usize::MAX, ..Habits::default() });
        bench.ends_ms = ends_ms;
        assert_eq!(start(&mut bench), Err(Trouble::Stopped), "{ends_ms}");
        assert!(bench.now_ms() <= ends_ms + 100);
    }
}

/// How the kernel sets a touchpad up through it.
struct Way<'a>(&'a mut Bench, &'a Descriptor);

impl Features for Way<'_> {
    type Error = Trouble;

    fn get(&mut self, number: u8, report: &mut [u8]) -> Result<usize, Trouble> {
        let mut room = vec![0; LENGTH_BYTES + report.len()];
        let answer = self.1.get_feature(self.0, number, report.len(), &mut room)?;
        report[..answer.len()].copy_from_slice(answer);
        Ok(answer.len())
    }

    fn set(&mut self, number: u8, report: &[u8]) -> Result<(), Trouble> {
        self.1.send(self.0, Kind::Feature, number, report, &mut [0; 64])
    }
}

fn map_of(bytes: &[u8]) -> (duffos_hid::Descriptor, ContactMap) {
    let described = duffos_hid::parse(bytes).unwrap();
    let map = duffos_hid::roles(&described)
        .into_iter()
        .find_map(|role| match role {
            Role::Touchpad(map) => Some(map),
            _ => None,
        })
        .unwrap();
    (described, map)
}

fn set_up(bench: &mut Bench) -> Result<(ContactMap, PadFacts), Trouble> {
    let (descriptor, bytes) = start(bench)?;
    let (described, map) = map_of(&bytes);
    let facts = duffos_hid::set_up(&described, &map, &mut Way(bench, &descriptor))?;
    Ok((map, facts))
}

#[test]
fn a_touchpad_is_told_to_be_one() {
    let mut bench = bench(Habits::default());
    let (map, facts) = set_up(&mut bench).unwrap();
    assert!(bench.pad().is_touchpad());
    assert_eq!(facts.abilities(&map), "3 fingers, 102 x 70 mm, one button");
    bench.assert_clean();
}

#[test]
fn one_that_does_not_want_to_be_a_touchpad_is_noticed() {
    // It takes commands, and nothing that is as long as a report with what stands before it.
    let mut bench = bench(Habits { refuses: Some(8), ..Habits::default() });
    assert_eq!(set_up(&mut bench).unwrap_err(), Trouble::Bus(Fault::Refused));
    assert!(!bench.pad().is_touchpad());
}

#[test]
fn features_that_it_does_not_have_are_no_report() {
    let mut bench = bench(Habits::default());
    let (descriptor, _) = start(&mut bench).unwrap();
    let mut room = [0; 40];
    assert_eq!(descriptor.get_feature(&mut bench, 9, 5, &mut room), Err(Trouble::NoReport));
    assert_eq!(descriptor.get_feature(&mut bench, 2, 5, &mut room), Ok(&[2, 3][..]));
    // There is no room for it.
    assert_eq!(descriptor.get_feature(&mut bench, 8, 39, &mut room), Err(Trouble::TooLong(39)));
    assert_eq!(descriptor.send(&mut bench, Kind::Feature, 3, &[3, 3], &mut [0; 9]), Err(Trouble::TooLong(2)));
    // The certificate is longer than what is asked for: that is no report either.
    assert_eq!(descriptor.get_feature(&mut bench, 8, 30, &mut room), Err(Trouble::NoReport));
}

/// The whole way: a finger glides over the pad, and the pointer moves by as much.
#[test]
fn a_finger_moves_the_pointer() {
    let mut bench = bench(Habits::default());
    let (map, facts) = set_up(&mut bench).unwrap();
    let mut frames = FrameReader::new(map, facts.most_fingers);
    let preferences = Preferences { speed: 5, tap: true, natural: true, ignore_while_typing: true };
    let mut touchpad = Touchpad::new(frames.size(), facts.kind, preferences);
    let (mut way, mut others) = ((0, 0), Vec::new());
    let mut room = [0; 22];
    for step in 0..=50 {
        // Twenty millimetres in half a second, and then the finger is lifted.
        let hand = Hand { fingers: usize::from(step < 50), at: (2_000 + 40 * step.min(49), 3_000), is_pressed: false };
        bench.look(hand);
        assert!(bench.pad().pulls());
        bench.exchange(&[], &mut room).unwrap();
        assert!(!bench.pad().pulls());
        let Answer::Report(report) = answer(&room) else { panic!("no report") };
        let now_ms = bench.now_ms();
        frames.report(report, &mut |frame| {
            touchpad.frame(frame, now_ms, None, &mut |action| match action {
                Action::Move { dx, dy } => way = (way.0 + dx, way.1 + dy),
                other => others.push(other),
            });
        });
    }
    assert!((100..400).contains(&way.0) && way.1 == 0, "{way:?}");
    assert!(others.is_empty(), "{others:?}");
    bench.exchange(&[], &mut room).unwrap();
    assert_eq!(answer(&room), Answer::Nothing);
    bench.assert_clean();
}

#[test]
fn a_device_that_babbles_is_understood_as_soon_as_it_stops() {
    let mut bench = bench(Habits::default());
    set_up(&mut bench).unwrap();
    bench.pad().habits.rubbish = 50;
    let (mut trust, mut room) = (Trust::default(), [0; 22]);
    let mut verdict = Verdict::GoOn;
    for _ in 0..50 {
        bench.exchange(&[], &mut room).unwrap();
        assert_eq!(answer(&room), Answer::Rubbish(0x5A5A));
        verdict = trust.wrong();
    }
    assert_eq!(verdict, Verdict::GiveUp);
    bench.look(Hand { fingers: 1, at: (100, 100), is_pressed: true });
    bench.exchange(&[], &mut room).unwrap();
    assert!(matches!(answer(&room), Answer::Report(report) if report.len() == 20));
}

/// Two devices behind one controller do not get into each other's way.
#[test]
fn several_devices_share_a_bus() {
    let other = Pad::new(0x15, TOUCHPAD).with(Habits { no_news: 0xFF, ..Habits::default() });
    let mut bench = Bench::new(Played::new(32, 16).with(pad(Habits::default())).with(other));
    bench.start(crate::designware::Reset::None, None).unwrap();
    set_up(&mut bench).unwrap();
    bench.address = 0x15;
    set_up(&mut bench).unwrap();
    bench.look(Hand { fingers: 1, at: (100, 100), is_pressed: false });
    let mut room = [0; 22];
    bench.exchange(&[], &mut room).unwrap();
    assert_eq!(answer(&room), Answer::Nothing);
    bench.address = 0x2C;
    bench.exchange(&[], &mut room).unwrap();
    assert!(matches!(answer(&room), Answer::Report(_)));
    bench.assert_clean();
}
