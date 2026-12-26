use std::cell::RefCell;

use duffos_hid::samples::TOUCHPAD;

use super::*;
use crate::i2c_played::bench::{Bench, Turns};
use crate::i2c_played::{Habits, Pad, Played, Trouble};

/// The register with the descriptor of the played device, and the one with its report descriptor.
const DESCRIPTOR: [u8; 2] = [0x20, 0];
const LONG: [u8; 2] = [0x21, 0];

fn pad() -> Pad {
    Pad::new(0x2C, TOUCHPAD)
}

fn missing() -> Pad {
    pad().with(Habits { is_missing: true, ..Habits::default() })
}

#[test]
fn a_controller_is_got_ready() {
    let mut bench = Bench::new(Played::new(64, 32));
    let controller = bench.start(Reset::None, None).unwrap();
    assert_eq!(controller.speed(), Speed::Fast);
    assert_eq!((controller.commands, controller.bytes), (64, 32));
    // Master, 400 kHz, may begin anew, and is no device itself.
    assert_eq!(bench.played.read(register::CONTROL), 0b110_0101);
    // The data stays for as long after what the devices say.
    assert_eq!(bench.played.get_mut().clock(), (192, 345, 50 | 1 << 16));
    assert_eq!(bench.played.read(register::INTERRUPT_MASK), 0);
    bench.assert_clean();
}

#[test]
fn a_controller_is_taken_out_of_its_reset() {
    let mut whole = Bench::new(Played::new(64, 64).in_reset());
    assert_eq!(whole.start(Reset::None, None), Err(Unfit::Unknown(0)));
    whole.start(Reset::Whole, None).unwrap();

    let mut old = Bench::new(Played::new(64, 64).in_old_reset());
    assert_eq!(old.start(Reset::Whole, None), Err(Unfit::Unknown(0)));
    let mut old = Bench::new(Played::new(64, 64).in_old_reset());
    old.start(Reset::LetGo, None).unwrap();
}

#[test]
fn what_is_no_such_controller_is_not_used() {
    let start = |trouble| {
        let mut played = Played::new(64, 64);
        played.trouble = trouble;
        Bench::new(played).start(Reset::Whole, None)
    };
    assert_eq!(start(Trouble::Asleep), Err(Unfit::Asleep));
    assert_eq!(start(Trouble::Another), Err(Unfit::Unknown(0x1234_5678)));
    assert_eq!(start(Trouble::Stuck), Err(Unfit::Stuck));
    let said: Vec<String> = [Unfit::Asleep, Unfit::Unknown(0x1234_5678), Unfit::Stuck].iter().map(Unfit::to_string).collect();
    assert_eq!(said, [
        "its registers do not answer, so it has no power or no clock",
        "it is no DesignWare controller (its type is 0x12345678)",
        "it does not switch itself off",
    ]);
}

#[test]
fn the_clock_is_what_somebody_says_who_knows_it() {
    let clock = |played: Played, reset, said| {
        let mut bench = Bench::new(played);
        bench.start(reset, said).unwrap();
        let (high, low, hold) = bench.played.get_mut().clock();
        (high, low, hold & 0xFFFF)
    };
    let by_firmware = || Played::new(64, 64).set_up_by_firmware(130, 200, 40);
    // The tables come first, then what the firmware has written there.
    let said = Clock::said(&[101, 160, 30]);
    assert_eq!(clock(by_firmware(), Reset::Whole, said), (101, 160, 30));
    assert_eq!(clock(by_firmware(), Reset::Whole, None), (130, 200, 40));
    // What every controller begins with says nothing. Without a reset nobody can tell whether it is
    // that.
    assert_eq!(clock(Played::new(64, 64), Reset::Whole, None), (192, 345, 50));
    assert_eq!(clock(by_firmware(), Reset::None, None), (192, 345, 50));
    // Nor is there anything to learn from one that was in its reset until now.
    assert_eq!(clock(by_firmware().in_reset(), Reset::Whole, None), (192, 345, 50));
    // Firmware that has written nonsense.
    assert_eq!(clock(Played::new(64, 64).set_up_by_firmware(0, 0, 0), Reset::Whole, None), (192, 345, 50));
}

#[test]
fn numbers_of_the_tables_that_cannot_be_right_are_not_used() {
    assert_eq!(Clock::said(&[100, 200, 30]), Some(Clock { high: 100, low: 200, hold: 30 }));
    // Without a word about the data, and with one that would not leave time for it.
    assert_eq!(Clock::said(&[100, 200]), Some(Clock { high: 100, low: 200, hold: 50 }));
    assert_eq!(Clock::said(&[100, 200, 0]), Some(Clock { high: 100, low: 200, hold: 50 }));
    assert_eq!(Clock::said(&[100, 200, 199]), Some(Clock { high: 100, low: 200, hold: 100 }));
    for wrong in [&[][..], &[100], &[0, 0, 0], &[5, 200, 30], &[100, 7, 30], &[0x1_0000, 200, 30], &[0xFFFF, 0xFFFF, 0xFFFF], &[u64::MAX; 3]] {
        assert_eq!(Clock::said(wrong), None, "{wrong:?}");
    }
}

/// With the clocks that there are the bus is never faster than its devices can follow. What the
/// controller adds itself is counted as nothing.
#[test]
fn the_safe_clock_is_safe() {
    let ns = |clocks: u16, megahertz: u64| u64::from(clocks) * 1_000 / megahertz;
    for megahertz in [100, 120, 133, 150, 200, 216] {
        let fast = Clock::for_the_fastest(Speed::Fast);
        assert!(ns(fast.high, megahertz) >= 600 && ns(fast.low, megahertz) >= 1_300, "{megahertz}");
        assert!(ns(fast.hold, megahertz) <= 900 && ns(fast.hold, megahertz) >= 200, "{megahertz}");
        let standard = Clock::for_the_fastest(Speed::Standard);
        assert!(ns(standard.high, megahertz) >= 4_000 && ns(standard.low, megahertz) >= 4_700, "{megahertz}");
    }
}

#[test]
fn the_speed_is_one_that_the_device_can_follow() {
    assert_eq!([100_000, 399_999, 400_000, 1_000_000].map(|hertz| Speed::for_device(hertz).kilohertz()), [100, 100, 400, 400]);
    assert_eq!([Speed::Standard, Speed::Fast].map(Speed::method), ["SSCN", "FMCN"]);
}

#[test]
fn the_reset_depends_on_the_chipset() {
    assert_eq!(Reset::of_pci(0x8086, 0x51E8), Reset::Whole);
    assert_eq!(Reset::of_pci(0x8086, 0x9C61), Reset::LetGo);
    assert_eq!(Reset::of_pci(0x1022, 0x51E8), Reset::None);
    assert_eq!(Reset::of_name("INT3433"), Reset::LetGo);
    assert_eq!(Reset::of_name("AMDI0010"), Reset::None);
    assert_eq!([Reset::None, Reset::Whole, Reset::LetGo].map(Reset::bytes), [0x100, 0x208, 0x808]);
}

#[test]
fn a_transfer_says_what_is_meant_and_where_it_ends() {
    let played = RefCell::new(Played::new(64, 64).with(pad()));
    let controller = Controller::start(&played, Reset::None, Speed::Fast, None).unwrap();
    let mut read = [0; 3];
    let transfer = controller.begin(&played, 0x2C, &[0x20, 0x01], &mut read).unwrap();
    let commands: Vec<u32> = (0..5).map(|at| transfer.command(at)).collect();
    assert_eq!(commands, [0x20, 0x01, command::READ | command::RESTART, command::READ, command::READ | command::STOP]);
    // Without anything to write there is nothing to begin anew for.
    let transfer = controller.begin(&played, 0x2C, &[], &mut read).unwrap();
    assert_eq!(transfer.command(0), command::READ);
    let transfer = controller.begin(&played, 0x2C, &[7], &mut []).unwrap();
    assert_eq!(transfer.command(0), 7 | command::STOP);
    stop(&played, true);
}

/// Queues of every depth, of which one can be shorter than the other, and transfers that are
/// shorter and longer than both, whether somebody looks at once or a little late.
#[test]
fn queues_of_every_depth_do() {
    for commands in [1, 2, 3, 4, 7, 8, 16, 31, 32, 64, 128, 256] {
        for bytes in [1, 2, 3, 5, 8, 16, 32, 63, 64, 256] {
            for is_late_by in [0, 1, 5, 300] {
                let mut bench = Bench::new(Played::new(commands, bytes).with(pad()));
                bench.is_late_by = is_late_by;
                bench.start(Reset::None, None).unwrap();
                for length in [1, 2, 29, 30, 31, 64, 65, 200, TOUCHPAD.len()] {
                    let mut read = vec![0xEE; length];
                    bench.exchange_with(0x2C, &LONG, &mut read).unwrap();
                    assert_eq!(read, TOUCHPAD[..length], "{commands} commands, {bytes} bytes, {is_late_by} late");
                }
                bench.assert_clean();
            }
        }
    }
}

#[test]
fn writing_alone_works_with_every_depth() {
    for commands in 1..=20 {
        let mut bench = Bench::new(Played::new(commands, 16).with(pad()));
        bench.start(Reset::None, None).unwrap();
        // The device does not understand it, but has all of it.
        bench.exchange_with(0x2C, &[1; 17], &mut []).unwrap();
        assert_eq!(bench.pad().confused, 1);
        assert!(bench.played.get_mut().mistakes.is_empty());
    }
}

#[test]
fn nobody_at_the_address_is_seen() {
    let mut bench = Bench::with_pad(missing());
    let mut read = [0; 30];
    for _ in 0..3 {
        assert_eq!(bench.exchange_with(0x2C, &DESCRIPTOR, &mut read), Err(Fault::NobodyAnswers(0x2C)));
        assert_eq!(bench.exchange_with(0x15, &[], &mut read), Err(Fault::NobodyAnswers(0x15)));
    }
    bench.pad().habits.is_missing = false;
    assert_eq!(bench.exchange_with(0x2C, &DESCRIPTOR, &mut read), Ok(()));
    bench.assert_clean();
}

#[test]
fn a_transfer_that_is_broken_off_does_not_harm_the_next() {
    let mut read = [0; 100];
    for at in 0..=1 {
        let mut bench = Bench::with_pad(pad().with(Habits { refuses: Some(at), ..Habits::default() }));
        assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Err(Fault::Refused));
        bench.pad().habits.refuses = None;
        assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Ok(()));
        bench.assert_clean();
    }
    for bytes in [0, 1, 2, 3, 50, 101] {
        let mut bench = Bench::with_pad(pad());
        bench.played.get_mut().trouble = Trouble::LostAfter(bytes);
        assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Err(Fault::Disturbed), "{bytes}");
        read.fill(0);
        assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Ok(()));
        assert_eq!(read, TOUCHPAD[..100]);
        assert!(bench.played.get_mut().mistakes.is_empty());
    }
}

#[test]
fn a_bus_that_hangs_is_given_up_and_can_be_used_when_it_is_free() {
    let mut read = [0; 100];
    let mut bench = Bench::with_pad(pad());
    bench.played.get_mut().trouble = Trouble::Held;
    assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Err(Fault::BusHeld));
    assert!((100..150).contains(&bench.now_ms()), "{}", bench.now_ms());
    bench.played.get_mut().trouble = Trouble::HeldAfter(40);
    assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Err(Fault::Late));
    bench.played.get_mut().trouble = Trouble::None;
    assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Ok(()));
    assert_eq!(read, TOUCHPAD[..100]);
    bench.assert_clean();
}

#[test]
fn a_controller_that_goes_away_is_noticed_everywhere() {
    let played = RefCell::new(Played::new(8, 8).with(pad()));
    let controller = Controller::start(&played, Reset::None, Speed::Fast, None).unwrap();
    let mut read = [0; 100];
    let mut transfer = controller.begin(&played, 0x2C, &LONG, &mut read).unwrap();
    assert!(matches!(transfer.go_on(&played), Ok(Progress::Waits(_))));
    played.borrow_mut().trouble = Trouble::Asleep;
    assert_eq!(transfer.go_on(&played), Err(Fault::Gone));
    assert_eq!(transfer.too_late(&played), Fault::Gone);
    stop(&played, false);
    assert_eq!(controller.begin(&played, 0x2C, &LONG, &mut read), Err(Fault::Gone));
    assert_eq!(controller.set_up(&played), Err(Unfit::Stuck));
    // Its handler does not take all ones for an interrupt.
    assert!(!has_interrupted(&played));

    played.borrow_mut().trouble = Trouble::Stuck;
    assert_eq!(controller.begin(&played, 0x2C, &LONG, &mut read), Err(Fault::Stuck));
}

/// A controller that lets go of the bus by itself when no commands wait, because nobody came in
/// time to give more. What was read until then is not taken for all of it, and at the next
/// attempt nobody is late.
#[test]
fn a_transfer_that_ends_too_early_is_carried_out_in_a_hurry() {
    let played = RefCell::new(Played::new(8, 8).that_ends_when_empty().with(pad()));
    let controller = Controller::start(&played, Reset::None, Speed::Fast, None).unwrap();
    let mut read = [0; 100];
    let mut transfer = controller.begin(&played, 0x2C, &LONG, &mut read).unwrap();
    assert!(matches!(transfer.go_on(&played), Ok(Progress::Waits(_))));
    while played.borrow_mut().go_on() {}
    assert_eq!(transfer.go_on(&played), Err(Fault::CutShort));
    stop(&played, false);

    for (commands, bytes) in [(8, 8), (16, 64), (64, 16), (64, 64)] {
        let mut bench = Bench::new(Played::new(commands, bytes).that_ends_when_empty().with(pad()));
        bench.start(Reset::None, None).unwrap();
        // Whoever is quick enough has no need to hurry.
        read.fill(0);
        bench.exchange_with(0x2C, &LONG, &mut read).unwrap();
        assert_eq!((&read[..], bench.hurried), (&TOUCHPAD[..100], 0));
        bench.is_late_by = 200;
        read.fill(0);
        bench.exchange_with(0x2C, &LONG, &mut read).unwrap();
        assert_eq!(read, TOUCHPAD[..100]);
        // Not for longer than something moves.
        assert!((1..=102).contains(&bench.hurried), "{}", bench.hurried);
        // What fits into the queues can wait for everybody.
        bench.hurried = 0;
        bench.exchange_with(0x2C, &DESCRIPTOR, &mut read[..6]).unwrap();
        assert_eq!(bench.hurried, 0);
        bench.assert_clean();
    }
}

/// Nobody hurries for a device that hangs.
#[test]
fn a_hurry_ends_when_nothing_moves() {
    let mut read = [0; 100];
    let mut bench = Bench::new(Played::new(8, 8).that_ends_when_empty().with(pad()));
    let controller = bench.start(Reset::None, None).unwrap();
    bench.played.get_mut().trouble = Trouble::HeldAfter(40);
    let Bench { played, now_us, hurried, .. } = &mut bench;
    let mut turns = Turns { played, is_late_by: 0, others_ms: 0, hurried, now_us };
    assert_eq!(controller.carry_out(played, &mut turns, 0x2C, &LONG, &mut read, true), Err(Fault::Late));
    assert!(*hurried <= 42 + 3 * 1_000 / 23, "{hurried}");
}

/// The other tasks have a lot to do. The device can do nothing for that, and is not blamed for it.
#[test]
fn a_busy_computer_makes_no_transfer_late() {
    let mut bench = Bench::new(Played::new(16, 8).with(pad()));
    bench.others_ms = 90;
    bench.start(Reset::None, None).unwrap();
    let mut read = [0; 100];
    bench.exchange_with(0x2C, &LONG, &mut read).unwrap();
    assert_eq!(read, TOUCHPAD[..100]);
    assert!(bench.now_ms() > 1_000);
    // It is not for ever.
    let mut bench = Bench::new(Played::new(1, 1).with(pad()));
    bench.others_ms = 90;
    bench.start(Reset::None, None).unwrap();
    assert_eq!(bench.exchange_with(0x2C, &LONG, &mut read), Err(Fault::Late));
    assert!((5_000..5_200).contains(&bench.now_ms()), "{}", bench.now_ms());
}

#[test]
fn an_interrupt_can_be_asked_for_without_a_word_on_the_bus() {
    let mut bench = Bench::with_pad(missing());
    let controller = bench.controller.unwrap();
    assert!(!has_interrupted(&bench.played));
    controller.ask_for_interrupt(&bench.played);
    assert!(bench.played.get_mut().interrupts());
    assert!(has_interrupted(&bench.played));
    assert!(!bench.played.get_mut().interrupts() && !has_interrupted(&bench.played));
    stop(&bench.played, true);
    assert_eq!(bench.played.read(register::ENABLE), 0);
}

#[test]
fn faults_are_said_in_words() {
    let said = [
        (Fault::NobodyAnswers(0x2C), "nobody answers at address 0x2c"),
        (Fault::Refused, "it did not take what was written to it"),
        (Fault::Disturbed, "something else spoke on the bus at the same time"),
        (Fault::BusHeld, "the bus does not get free"),
        (Fault::Late, "it stopped in the middle of a transfer"),
        (Fault::CutShort, "a transfer ended before all of it was there"),
        (Fault::Stuck, "the I2C controller does not switch itself off"),
        (Fault::Gone, "the I2C controller does not answer any more"),
        (Fault::BrokenOff(0x200), "the I2C controller broke a transfer off (reason 0x200)"),
    ];
    for (fault, words) in said {
        assert_eq!(fault.to_string(), words);
    }
    // Every reason there is a word for, and the first that counts.
    let of = |reasons| Fault::of_abort(reasons, 0x2C);
    assert_eq!([1, 2, 4, 0b1001].map(of), [Fault::NobodyAnswers(0x2C); 4]);
    assert_eq!([1 << 3, 1 << 12, 1 << 17, 1 << 9].map(of), [Fault::Refused, Fault::Disturbed, Fault::BusHeld, Fault::BrokenOff(1 << 9)]);
}
