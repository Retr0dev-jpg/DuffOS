use alloc::string::ToString;

use super::*;
use crate::Problem;

/// A pad with the line it works on, as a program has them.
struct Desk {
    pad: Pad,
    line: String,
    selected: Range<usize>,
}

impl Desk {
    fn new(mode: Mode) -> Self {
        let mut pad = Pad::new();
        pad.set_mode(mode, "");
        Self { pad, line: String::new(), selected: 0..0 }
    }

    fn take(&mut self, put: Option<Put>) -> &mut Self {
        if let Some(put) = put {
            self.line = put.on(&self.line);
            self.selected = put.caret..put.caret;
        }
        self
    }

    fn press(&mut self, key: Key<'_>) -> &mut Self {
        let put = self.pad.press(key, &self.line, self.selected.clone());
        self.take(put)
    }

    /// Presses the keys that have these words on them. `<-` is the one that takes
    /// a character away.
    fn keys(&mut self, words: &str) -> &mut Self {
        for word in words.split_whitespace() {
            let word = if word == "<-" { "" } else { word };
            let word = if word == "-" { "\u{2013}" } else { word };
            let labelled = layout(self.pad.mode()).iter().flat_map(|row| row.iter()).find(|(label, _)| *label == word);
            let (_, key) = labelled.unwrap_or_else(|| panic!("no key says {word:?}"));
            self.press(*key);
        }
        self
    }

    fn typed(&mut self, text: &str) -> &mut Self {
        for ch in text.chars() {
            self.press(Key::Typed(ch));
        }
        self
    }

    fn earlier(&mut self) -> &mut Self {
        let put = self.pad.step(true, &self.line);
        self.take(put)
    }

    fn later(&mut self) -> &mut Self {
        let put = self.pad.step(false, &self.line);
        self.take(put)
    }

    /// The line and what is below it: `(4)` for what it would come to, `4` for a
    /// result.
    fn all(&self) -> String {
        let below = match self.pad.shown(&self.line) {
            Shown::Nothing => String::new(),
            Shown::Preview(value) => alloc::format!(" ({})", self.pad.written(value)),
            Shown::Result(value) => alloc::format!(" = {}", self.pad.written(value)),
            Shown::Error(error) => alloc::format!(" ! {} at {}", error.what, error.at),
        };
        alloc::format!("{}{below}", self.line)
    }
}

#[track_caller]
fn check(mode: Mode, cases: &[(&str, &str)]) {
    for (keys, expected) in cases {
        assert_eq!(Desk::new(mode).keys(keys).all(), *expected, "{keys}");
    }
}

#[test]
fn a_term_is_put_together_with_the_keys() {
    check(Mode::Standard, &[
        ("", ""),
        ("1 2", "12 (12)"),
        ("0 . 1 + . 2 =", "0.1+0.2 = 0.3"),
        ("2 0 0 + 1 0 % =", "200+10% = 220"),
        ("6 \u{d7} 7 - 2 \u{f7} 4 =", "6\u{d7}7-2\u{f7}4 = 41.5"),
        ("1 +", "1+"),
        ("1 2 <- 3", "13 (13)"),
        ("1 2 AC", ""),
        ("( 1 + 2 ) \u{d7} 3 =", "(1+2)\u{d7}3 = 9"),
        // One decimal sign is enough.
        ("1 . 5 . 2", "1.52 (1.52)"),
    ]);
}

#[test]
fn a_function_takes_the_value_in_front_of_it() {
    check(Mode::Standard, &[
        ("1 6 \u{221a} =", "sqrt(16) = 4"),
        ("2 + 1 6 \u{221a}", "2+sqrt(16) (6)"),
        // With nothing in front, what follows is meant, and `=` closes the bracket.
        ("\u{221a} 1 6", "sqrt(16 (4)"),
        ("\u{221a} 1 6 =", "sqrt(16) = 4"),
        ("2 + \u{221a} 9 =", "2+sqrt(9) = 5"),
        ("( 9 + 7 ) \u{221a}", "sqrt(9+7) (4)"),
        ("1 6 \u{221a} \u{221a}", "sqrt(sqrt(16)) (2)"),
        ("5 x\u{b2}", "5^2 (25)"),
        ("5 0 % \u{221a}", "sqrt(50%) (0.707106781186547524400844362104849)"),
    ]);
    check(Mode::Scientific, &[
        ("2 7 \u{207f}\u{221a} 3 =", "root(27; 3) = 3"),
        ("2 7 \u{b3}\u{221a} =", "cbrt(27) = 3"),
        ("ln e =", "ln(e) = 1"),
        ("2 x\u{207f} 1 0 =", "2^10 = 1024"),
        ("1 . 5 EE 3 =", "1.5e3 = 1500"),
        ("EE 3 =", "1e3 = 1000"),
        ("1 . 5 EE \u{b1} 3 =", "1.5e-3 = 0.0015"),
        ("1 . 5 EE \u{b1} \u{b1} 3 =", "1.5e3 = 1500"),
        ("1 . 5 EE 3 EE .", "1.5e3 (1500)"),
        ("1 0 mod 3 =", "10 mod 3 = 1"),
        ("( 2 + 3", "(2+3 (5)"),
        ("( 2 \u{d7} ( 2 + 3 =", "(2\u{d7}(2+3)) = 10"),
    ]);
}

#[test]
fn between_two_values_there_is_a_times() {
    check(Mode::Scientific, &[
        ("2 \u{3c0}", "2\u{d7}pi (6.283185307179586476925286766559006)"),
        ("2 ( 3 + 4 =", "2\u{d7}(3+4) = 14"),
        ("( 2 ) 3 =", "(2)\u{d7}3 = 6"),
        ("e 2", "e\u{d7}2 (5.436563656918090470720574942705325)"),
        ("5 0 % 8 0 =", "50%\u{d7}80 = 40"),
        ("( 2 ) . 5 =", "(2)\u{d7}0.5 = 1"),
        ("( 2 ) EE 2 =", "(2)\u{d7}1e2 = 200"),
        ("2 + \u{3c0}", "2+pi (5.141592653589793238462643383279503)"),
    ]);
}

#[test]
fn the_sign_of_a_value_is_turned() {
    check(Mode::Standard, &[
        ("5 \u{b1}", "-5 (-5)"),
        ("5 \u{b1} \u{b1}", "5 (5)"),
        ("1 2 - 5 \u{b1} =", "12--5 = 17"),
        ("1 2 - 5 \u{b1} \u{b1} =", "12-5 = 7"),
        ("\u{b1}", "-"),
        ("\u{b1} \u{b1}", ""),
        ("\u{b1} 5", "-5 (-5)"),
        ("2 \u{d7} ( 3 + 4 ) \u{b1}", "2\u{d7}-(3+4) (-14)"),
        ("9 \u{221a} \u{b1}", "-sqrt(9) (-3)"),
    ]);
}

#[test]
fn a_key_behind_a_result_goes_on_with_it_or_begins_anew() {
    check(Mode::Scientific, &[
        ("2 + 3 = \u{d7} 4 =", "5\u{d7}4 = 20"),
        ("2 + 3 = 4", "4 (4)"),
        ("2 + 3 = .", "0. (0)"),
        ("2 + 3 = ( 1", "(1 (1)"),
        ("7 + 9 = \u{221a}", "sqrt(16) (4)"),
        ("2 + 3 = \u{b1}", "-5 (-5)"),
        ("2 - 7 = \u{b1}", "5 (5)"),
        // The square of the result, and not of 5.
        ("2 - 7 = x\u{b2} =", "(-5)^2 = 25"),
        ("2 - 7 = + 1 =", "-5+1 = -4"),
        // More digits than are shown.
        ("1 \u{f7} 3 = \u{d7} 3 =", "ans\u{d7}3 = 1"),
        ("1 \u{f7} 3 = \u{b1} =", "-ans = -0.3333333333333333333333333333333333"),
        ("2 + 3 = \u{3c0} + ans", "pi+ans (8.141592653589793238462643383279503)"),
        // These are for the term itself.
        ("2 + 3 = <- 4 =", "2+4 = 6"),
        // Once is enough.
        ("2 + 3 = =", "2+3 = 5"),
    ]);
    // With the caret somewhere in the term, that is changed.
    let mut desk = Desk::new(Mode::Standard);
    desk.keys("2 + 3 =").selected = 1..1;
    assert_eq!(desk.keys("4 =").all(), "24+3 = 27");
}

#[test]
fn what_is_typed_stays_as_it_is() {
    for (text, expected) in [
        ("2*3", "2*3 (6)"),
        ("2pi", "2pi"),
        ("sqrt(9", "sqrt(9 (3)"),
        ("1,5+1", "1,5+1 (2.5)"),
        ("(1+2)(3)", "(1+2)(3)"),
    ] {
        assert_eq!(Desk::new(Mode::Standard).typed(text).all(), expected, "{text}");
    }
    // Behind a result as with the keys.
    let mut desk = Desk::new(Mode::Standard);
    assert_eq!(desk.typed("2+3").press(Key::Equals).typed("*4").all(), "5*4 (20)");
    assert_eq!(desk.press(Key::Equals).typed(" mod 7").all(), "20 mod 7 (6)");
    assert_eq!(desk.press(Key::Equals).typed("7").all(), "7 (7)");
    assert_eq!(desk.press(Key::Equals).press(Key::Pasted("+1")).all(), "+1 (1)");
    // A choice is written over, and given to a function as a whole.
    let mut desk = Desk::new(Mode::Standard);
    desk.typed("9+16+1").selected = 0..4;
    assert_eq!(desk.keys("\u{221a}").all(), "sqrt(9+16)+1 (6)");
    desk.selected = 0..10;
    assert_eq!(desk.keys("\u{b1}").all(), "-(sqrt(9+16))+1 (-4)");
    desk.selected = 2..2;
    assert_eq!(desk.keys("AC 2 5").all(), "25 (25)");
    desk.selected = 1..1;
    assert_eq!(desk.press(Key::Name("pi")).all(), "2\u{d7}pi\u{d7}5 (31.41592653589793238462643383279503)");
    desk.selected = 0..desk.line.len();
    assert_eq!(desk.keys("<-").all(), "");
}

#[test]
fn an_error_says_what_is_wrong_and_the_caret_goes_there() {
    let mut desk = Desk::new(Mode::Standard);
    desk.keys("5 \u{f7} ( 2 - 2 =");
    assert_eq!(desk.all(), "5\u{f7}(2-2) ! Division by zero at 1");
    assert_eq!(desk.selected, 1..1);
    // The term is there to be put right, and nothing goes on with an error.
    assert_eq!(desk.keys("5").all(), "55\u{f7}(2-2)");
    assert_eq!(Desk::new(Mode::Standard).keys("1 + =").all(), "1+ ! A number is missing at 2");
    assert_eq!(Desk::new(Mode::Standard).typed("sin 3").press(Key::Equals).all(), "sin 3 ! A bracket is missing at 4");
    // Nothing is no error.
    assert_eq!(Desk::new(Mode::Standard).keys("=").all(), "");
    // An error is not remembered.
    assert_eq!(desk.pad.terms().count(), 0);
}

#[test]
fn whole_numbers_in_four_bases() {
    let mut desk = Desk::new(Mode::Programmer);
    let base = |desk: &mut Desk, base| {
        let put = desk.pad.set_base(base, &desk.line);
        desk.take(put);
    };
    assert!(!desk.pad.is_usable(Key::Digit('A')) && desk.pad.is_usable(Key::Digit('9')));
    base(&mut desk, Base::Hexadecimal);
    assert!(desk.pad.is_usable(Key::Digit('A')));
    assert_eq!(desk.keys("F F and 3 C").all(), "FF and 3C (3C)");
    // The numbers of the line go along to the other base.
    base(&mut desk, Base::Binary);
    assert_eq!(desk.all(), "11111111 and 111100 (111100)");
    assert!(!desk.pad.is_usable(Key::Digit('2')));
    base(&mut desk, Base::Decimal);
    assert_eq!(desk.keys("= << 2 =").all(), "60 << 2 = 240");
    base(&mut desk, Base::Octal);
    assert_eq!(desk.all(), "74 << 2 = 360");
    assert_eq!(desk.keys("not").all(), "not 360 (1777777777777777777417)");
    assert_eq!(desk.keys("AC not 7").all(), "not 7 (1777777777777777777770)");
    base(&mut desk, Base::Decimal);
    assert_eq!(desk.keys("AC 7 mod 4 or 8 =").all(), "7 mod 4 or 8 = 11");
    assert_eq!(desk.keys("+ ans =").all(), "11+ans = 22");
    // A sign that is written, and one that is a bit.
    desk.keys("AC").typed("5-0xFF not");
    base(&mut desk, Base::Hexadecimal);
    assert_eq!(desk.line, "5-0xFF not");
    desk.keys("AC").typed("-8000000000000000");
    base(&mut desk, Base::Decimal);
    assert_eq!(desk.all(), "--9223372036854775808 (-9223372036854775808)");
    base(&mut desk, Base::Hexadecimal);
    assert_eq!(desk.all(), "--8000000000000000 (8000000000000000)");
}

#[test]
fn the_value_goes_along_to_another_calculator() {
    let mut desk = Desk::new(Mode::Standard);
    let mode = |desk: &mut Desk, mode| {
        let put = desk.pad.set_mode(mode, &desk.line);
        desk.take(put);
    };
    desk.keys("7 \u{f7} 2");
    mode(&mut desk, Mode::Scientific);
    assert_eq!(desk.all(), "7\u{f7}2 (3.5)");
    mode(&mut desk, Mode::Programmer);
    assert_eq!(desk.all(), "3 = 3");
    assert_eq!(desk.keys("+ 1 =").all(), "3+1 = 4");
    mode(&mut desk, Mode::Standard);
    assert_eq!(desk.keys("\u{f7} 8 =").all(), "4\u{f7}8 = 0.5");
    // Each has terms of its own.
    assert_eq!(desk.pad.terms().map(|worked| worked.term.as_str()).collect::<Vec<_>>(), ["4\u{f7}8"]);
    // A number that 64 bits do not have, and no number at all.
    desk.keys("AC").typed("1e30");
    mode(&mut desk, Mode::Programmer);
    assert_eq!(desk.all(), "");
    desk.typed("1 +");
    mode(&mut desk, Mode::Standard);
    assert_eq!(desk.all(), "");
}

#[test]
fn the_terms_before_come_back() {
    let mut desk = Desk::new(Mode::Standard);
    desk.keys("1 + 1 = 2 + 2 = 3 + 3 = 4");
    assert_eq!(desk.earlier().all(), "3+3 = 6");
    assert_eq!(desk.earlier().earlier().all(), "1+1 = 2");
    assert_eq!(desk.earlier().all(), "1+1 = 2");
    assert_eq!(desk.later().all(), "2+2 = 4");
    // What was being typed is not lost.
    assert_eq!(desk.later().later().all(), "4 (4)");
    assert_eq!(desk.later().all(), "4 (4)");
    // One of them is changed, and worked out again.
    assert_eq!(desk.earlier().earlier().keys("<- 5 =").all(), "2+5 = 7");
    assert_eq!(desk.earlier().all(), "3+3 = 6");
    // Behind the result, the one before it is meant.
    assert_eq!(desk.keys("8 - 1 =").earlier().all(), "2+5 = 7");
    // The same term twice in a row is one.
    assert_eq!(desk.keys("AC 8 - 1 =").pad.terms().count(), 5);
    desk.keys("AC 8 - 1 =");
    assert_eq!(desk.pad.terms().count(), 5);
    let put = desk.pad.bring_back(0, &desk.line);
    assert_eq!(desk.take(put).keys("+ 1 =").all(), "2+1 = 3");
    desk.pad.forget_terms();
    assert_eq!(desk.earlier().all(), "2+1 = 3");
    assert_eq!(desk.pad.bring_back(0, ""), None);
    // Old ones are forgotten.
    for number in 0..MAX_TERMS + 5 {
        desk.typed(&alloc::format!("{number}")).press(Key::Equals);
    }
    assert_eq!(desk.pad.terms().count(), MAX_TERMS);
    assert_eq!(desk.pad.terms().next().unwrap().result(), "5");
}

#[test]
fn a_term_comes_back_with_its_base_and_its_angles() {
    let mut desk = Desk::new(Mode::Scientific);
    desk.pad.set_angle(Angle::Degrees);
    desk.keys("sin 3 0 =");
    assert_eq!(desk.all(), "sin(30) = 0.5");
    // In other angles the result is another one.
    desk.pad.set_angle(Angle::Radians);
    assert_eq!(desk.all(), "sin(30) (-0.9880316240928617899877489072944582)");
    desk.keys("AC").earlier();
    assert_eq!((desk.all().as_str(), desk.pad.angle()), ("sin(30) = 0.5", Angle::Degrees));

    assert!(desk.keys("AC 2 ln =").pad.terms().map(Worked::has_angles).eq([true, false]));

    let mut desk = Desk::new(Mode::Programmer);
    desk.pad.set_base(Base::Hexadecimal, "");
    desk.keys("F F + 1 =");
    let put = desk.pad.set_base(Base::Decimal, &desk.line);
    assert_eq!(desk.take(put).all(), "255+1 = 256");
    assert_eq!(desk.keys("AC").earlier().all(), "FF+1 = 100");
    assert_eq!(desk.pad.terms().next().unwrap().result(), "100");
}

#[test]
fn the_memory() {
    let mut desk = Desk::new(Mode::Standard);
    assert!(!desk.pad.is_usable(Key::Recall));
    assert_eq!(desk.press(Key::Recall).all(), "");
    // An unfinished term has no value.
    assert!(!desk.keys("1 +").pad.remember_value(Memory::Store, "1+"));
    assert!(desk.pad.remember_value(Memory::Plus, "2"));
    assert!(desk.pad.remember_value(Memory::Plus, "2*2"));
    assert!(desk.pad.remember_value(Memory::Minus, "1"));
    assert_eq!(desk.pad.memory().as_deref(), Some("5"));
    assert_eq!(desk.press(Key::Recall).all(), "1+5 (6)");
    assert_eq!(desk.press(Key::Recall).all(), "1+5\u{d7}5 (26)");
    // All its digits.
    assert!(desk.pad.remember_value(Memory::Store, "1/3"));
    assert_eq!(desk.pad.memory().as_deref(), Some("mem"));
    assert_eq!(desk.keys("AC 3 \u{d7}").press(Key::Recall).press(Key::Equals).all(), "3\u{d7}mem = 1");
    // To the other calculator and back.
    assert!(desk.pad.remember_value(Memory::Store, "17.5"));
    desk.pad.set_mode(Mode::Programmer, "");
    desk.pad.set_base(Base::Hexadecimal, "");
    assert_eq!(desk.keys("AC").press(Key::Recall).all(), "11 (11)");
    assert!(desk.pad.remember_value(Memory::Clear, "") && !desk.pad.remember_value(Memory::Clear, ""));
    assert_eq!(desk.pad.memory(), None);
    // What the memory has no number for.
    let mut desk = Desk::new(Mode::Standard);
    assert!(desk.pad.remember_value(Memory::Store, "9.9e9999") && !desk.pad.remember_value(Memory::Plus, "9.9e9999"));
    desk.pad.set_mode(Mode::Programmer, "");
    assert!(!desk.pad.is_usable(Key::Recall));
}

#[test]
fn a_number_from_elsewhere_is_read() {
    for (text, expected) in [
        ("42", "42"),
        (" 42\n", "42"),
        ("1,234.50", "1234.50"),
        ("1.234,50", "1234,50"),
        ("-1.234.567", "-1234567"),
        ("1,234,567", "1234567"),
        ("1 234 567,8", "1234567,8"),
        ("1\u{a0}234", "1234"),
        ("1'234.5", "1234.5"),
        // One sign alone is the decimal one, as when it is typed.
        ("1.234", "1.234"),
        ("1,234", "1,234"),
        // No groups of three, and no number.
        ("1.2.3", "1.2.3"),
        ("12 34", "12 34"),
        ("1234 567", "1234 567"),
        ("1,23,456", "1,23,456"),
        ("1 + 2", "1 + 2"),
        ("sqrt(2)", "sqrt(2)"),
        ("192.168.1.20", "192.168.1.20"),
        ("", ""),
    ] {
        assert_eq!(pasted(text, None), expected, "{text}");
    }
    assert_eq!(pasted("FFFF 0001", Some(Base::Hexadecimal)), "FFFF0001");
    assert_eq!(pasted("1111_0000", Some(Base::Binary)), "11110000");
    assert_eq!(pasted("1 and 0", Some(Base::Binary)), "1 and 0");
    assert_eq!(Desk::new(Mode::Standard).keys("2 \u{d7}").press(Key::Pasted("1,234.5")).all(), "2\u{d7}1234.5 (2469)");
}

/// A line that was changed is one that somebody is typing, also when it comes to
/// say again what was worked out: the next digit belongs to it then.
#[test]
fn a_line_that_was_changed_is_no_result_any_more() {
    check(Mode::Standard, &[
        ("2 + 3 =", "2+3 = 5"),
        ("2 + 3 = <- 3", "2+3 (5)"),
        ("2 + 3 = <- 3 4", "2+34 (36)"),
        ("2 + 3 = <- 3 4 =", "2+34 = 36"),
        // Without a change it is one, whatever else was pressed.
        ("2 + 3 = = 4", "4 (4)"),
    ]);
    // The field changes the line as well, without asking the pad.
    let mut desk = Desk::new(Mode::Standard);
    desk.keys("2 + 3 =").pad.changed("2+3");
    assert_eq!(desk.all(), "2+3 = 5");
    desk.pad.changed("2+");
    assert_eq!(desk.all(), "2+3 (5)");
}

/// Every key of every calculator makes a line of what the crate can read, in
/// whatever order the keys are pressed.
#[test]
fn no_order_of_keys_makes_a_word_that_nobody_knows() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    for mode in [Mode::Standard, Mode::Scientific, Mode::Programmer] {
        let keys: Vec<Key<'_>> = layout(mode).iter().flat_map(|row| row.iter()).map(|(_, key)| *key).collect();
        for _ in 0..4_000 {
            let mut desk = Desk::new(mode);
            for _ in 0..12 {
                let key = keys[random(keys.len())];
                // Taking away the last letter of a name leaves something else.
                if matches!(key, Key::Back | Key::Clear) || !desk.pad.is_usable(key) {
                    continue;
                }
                desk.press(key);
                assert!(desk.line.is_char_boundary(desk.selected.end), "{}", desk.line);
                if let Err(error) = desk.pad.work_out(&desk.line) {
                    assert!(!matches!(error.what, Problem::UnknownSign | Problem::UnknownName), "{}: {error:?}", desk.line);
                }
            }
        }
    }
}

#[test]
fn the_keys_stand_in_rows() {
    for (mode, columns) in [(Mode::Standard, 4), (Mode::Scientific, 6), (Mode::Programmer, 6)] {
        let rows = layout(mode);
        assert!(rows.iter().all(|row| row.len() == columns || row == rows.last().unwrap()), "{mode:?}");
        assert_eq!(rows.last().unwrap().last(), Some(&("=", Key::Equals)));
        // Each once, and nine digits in three rows.
        let all: Vec<_> = rows.iter().flat_map(|row| row.iter()).collect();
        for (index, one) in all.iter().enumerate() {
            assert!(!all[..index].contains(one), "{one:?}");
        }
        assert!((0..10).all(|digit| all.iter().any(|(label, _)| *label == digit.to_string())));
    }
}
