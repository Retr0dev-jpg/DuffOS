//! Terms as people type them, and what is said about the ones that are wrong.

use std::time::{Duration, Instant};

use duffos_calc::{Angle, Decimal, MAX_DEPTH, MAX_TEXT_BYTES, Problem, State, eval};
use duffos_lang::{ENGLISH, Locale};

/// What a term comes to, as text.
fn result(term: &str) -> String {
    eval(term, &State::default()).unwrap_or_else(|error| panic!("{term}: {error:?}")).to_string()
}

fn in_degrees(term: &str) -> String {
    let state = State { angle: Angle::Degrees, ..State::default() };
    eval(term, &state).unwrap_or_else(|error| panic!("{term}: {error:?}")).to_string()
}

/// What is wrong with a term, and at which byte.
fn error(term: &str) -> (Problem, usize) {
    let error = eval(term, &State::default()).expect_err(term);
    assert!(term.is_char_boundary(error.at), "{term}: {error:?} is inside of a character");
    (error.what, error.at)
}

fn check(terms: &[(&str, &str)]) {
    for (term, expected) in terms {
        assert_eq!(result(term), *expected, "{term}");
    }
}

#[test]
fn tenths_are_tenths() {
    check(&[
        ("0.1 + 0.2", "0.3"),
        ("0.1 * 3 - 0.3", "0"),
        ("1.1 * 1.1", "1.21"),
        ("4.35 * 100", "435"),
        ("1 - 0.9", "0.1"),
        ("2^100", "1267650600228229401496703205376"),
        ("99999999999999999999 + 1", "100000000000000000000"),
    ]);
}

#[test]
fn rounding_leaves_nothing_behind() {
    check(&[
        ("1/3*3", "1"),
        ("1/3*3 - 1", "0"),
        ("1 - 1/3 - 1/3 - 1/3", "0"),
        ("sqrt(2)^2 - 2", "0"),
        ("sin(pi)", "0"),
        ("cos(pi/2)", "0"),
        ("sin(1000 * pi)", "0"),
        ("exp(1) - e", "0"),
        ("4 * atan(1) - pi", "0"),
        ("1 % (1/3)", "0"),
        ("(1/3*3) % 1", "0"),
        ("(-8)^(1/3*3)", "-8"),
        ("asin(sqrt(2)^2 / 2) - pi/2", "0"),
        ("ln(1/3*3)", "0"),
        ("log(sqrt(2)^2 / 2)", "0"),
        ("log(10/3*3)", "1"),
        ("(1/3*3)^1e49", "1"),
        ("(sqrt(2)^2 / -2)^9999 + 1", "0"),
        ("root(1/3*3; 1e-49)", "1"),
    ]);
    // What is really there stays.
    check(&[
        ("1e-60 + 1 - 1", "0"),
        ("1.0000000000000000000000000000000001 - 1", "1e-34"),
        ("1e-9000 - 1e-9001", "9e-9001"),
        ("sin(1e-50)", "1e-50"),
        ("ln(1 + 1e-49)", "1e-49"),
        ("(1 + 1e-49)^1e49 - e", "0"),
        ("pi - 3.14159265358979323846", "2.6433832795028841971693993751e-21"),
    ]);
}

#[test]
fn what_holds_tighter_comes_first() {
    check(&[
        ("1 + 2 * 3", "7"),
        ("(1 + 2) * 3", "9"),
        ("10 - 4 - 3", "3"),
        ("100 / 10 / 5", "2"),
        ("2^3^2", "512"),
        ("(2^3)^2", "64"),
        ("-2^2", "-4"),
        ("(-2)^2", "4"),
        ("2^-1", "0.5"),
        ("2^-1^2", "0.5"),
        ("2 * -3", "-6"),
        ("- - 2", "2"),
        ("+3 - -3", "6"),
        ("2 * 3^2", "18"),
        ("-sqrt(4)^2", "-4"),
        ("7 mod 4 * 2", "6"),
    ]);
}

#[test]
fn a_percent_sign_is_what_it_looks_like() {
    check(&[
        // A part of a hundred by itself, and with what is multiplied.
        ("10%", "0.1"),
        ("50% * 80", "40"),
        ("80 * 50%", "40"),
        ("30 / 20%", "150"),
        ("2^300%", "8"),
        // A part of the number that it is added to.
        ("200 + 10%", "220"),
        ("200 - 10%", "180"),
        ("200 + -10%", "180"),
        ("100 + 10% + 10%", "121"),
        ("10% - 3", "-2.9"),
        ("10% + 10%", "0.11"),
        // But not in brackets, or if something was done with it.
        ("200 + (10%)", "200.1"),
        ("200 + 2 * 10%", "200.2"),
        // What a division leaves, if a number follows.
        ("10 % 3", "1"),
        ("10%3", "1"),
        ("10 mod 3", "1"),
        ("-7 % 3", "-1"),
        ("7.5 % 2", "1.5"),
        ("10 % (2 + 1)", "1"),
        ("10 % pi", "0.5752220392306202846120698501614913"),
        ("1e9999 % 7", "6"),
        // Of a percent, too.
        ("350% mod 2", "1.5"),
    ]);
}

#[test]
fn numbers_are_read_as_people_write_them() {
    check(&[
        ("1,5 * 2", "3"),
        ("1.5 * 2", "3"),
        (".5", "0.5"),
        (",5", "0.5"),
        ("5.", "5"),
        ("007", "7"),
        ("2e3", "2000"),
        ("2E+3", "2000"),
        ("1.5e-3", "0.0015"),
        ("0.000", "0"),
        ("-0", "0"),
        ("\t 1\u{a0}+ 1 ", "2"),
        ("6 \u{d7} 7", "42"),
        ("6 \u{f7} 4", "1.5"),
        ("\u{2212}6 \u{2212} 4", "-10"),
    ]);
    assert_eq!(error("1.234,56"), (Problem::BadNumber, 0));
    assert_eq!(error("2 + 1.2.3"), (Problem::BadNumber, 4));
    assert_eq!(error("."), (Problem::BadNumber, 0));
    // More digits than a number keeps are read and rounded.
    let long = format!("{}.{}", "1".repeat(200), "9".repeat(200));
    assert_eq!(result(&long), "1.111111111111111111111111111111111e+199");
    let small = format!("0.{}1", "0".repeat(2000));
    assert_eq!(result(&small), "1e-2001");
}

#[test]
fn names_and_functions_are_known() {
    check(&[
        ("pi", "3.141592653589793238462643383279503"),
        ("PI", "3.141592653589793238462643383279503"),
        ("e", "2.718281828459045235360287471352662"),
        ("Sqrt(16)", "4"),
        ("sqrt(0.25)", "0.5"),
        ("cbrt(27)", "3"),
        ("cbrt(-27)", "-3"),
        ("root(1024; 10)", "2"),
        ("root(2; 0.5)", "4"),
        ("root(4; -2)", "0.5"),
        ("exp(0)", "1"),
        ("ln(e^2)", "2"),
        ("log(1000)", "3"),
        ("log(0.001)", "-3"),
        ("log(2e50)", "50.30102999566398119521373889472449"),
        ("tan(pi/4)", "1"),
        ("asin(1) * 2 - pi", "0"),
        ("acos(1)", "0"),
        ("atan(0)", "0"),
        ("2^0.5 - sqrt(2)", "0"),
        ("0^0", "1"),
        ("0^2", "0"),
    ]);
    assert_eq!(in_degrees("sin(30)"), "0.5");
    assert_eq!(in_degrees("cos(60)"), "0.5");
    assert_eq!(in_degrees("sin(180)"), "0");
    assert_eq!(in_degrees("tan(-45)"), "-1");
    assert_eq!(in_degrees("cos(3600000000000000360)"), "1");
    assert_eq!(in_degrees("asin(0.5)"), "30");
    assert_eq!(in_degrees("acos(-1)"), "180");
    assert_eq!(in_degrees("atan(1)"), "45");
}

#[test]
fn the_last_result_can_be_used() {
    let mut state = State::default();
    assert_eq!(eval("ans + 1", &state).unwrap().to_string(), "1");
    state.ans = eval("1/3", &state).unwrap();
    // With all its digits, and it is remembered that they were rounded.
    state.ans = eval("ans * 3 - 1", &state).unwrap();
    assert_eq!(state.ans, Decimal::ZERO);
    state.ans = Decimal::from(-5);
    assert_eq!(eval("ANS^2", &state).unwrap(), Decimal::from(25));
}

#[test]
fn an_error_says_where_it_is() {
    for (term, problem, at) in [
        ("", Problem::Empty, 0),
        ("   ", Problem::Empty, 3),
        ("1 +", Problem::NumberMissing, 3),
        ("* 2", Problem::NumberMissing, 0),
        ("1 + * 2", Problem::NumberMissing, 4),
        ("()", Problem::NumberMissing, 1),
        ("2 mod", Problem::NumberMissing, 5),
        ("mod 2", Problem::NumberMissing, 0),
        ("%", Problem::NumberMissing, 0),
        ("1 2", Problem::OperatorMissing, 2),
        ("2(3)", Problem::OperatorMissing, 1),
        ("2 pi", Problem::OperatorMissing, 2),
        ("(1 2)", Problem::OperatorMissing, 3),
        ("(1 + 2", Problem::BracketMissing, 6),
        ("sin 1", Problem::BracketMissing, 4),
        ("sin", Problem::BracketMissing, 3),
        ("1 + 2)", Problem::BracketTooMany, 5),
        ("2 & 3", Problem::UnknownSign, 2),
        ("2 + \u{20ac}", Problem::UnknownSign, 4),
        ("5\u{b2}", Problem::UnknownSign, 1),
        ("\u{20ac}5", Problem::UnknownSign, 0),
        ("1 + sen(2)", Problem::UnknownName, 4),
        ("citt\u{e0}", Problem::UnknownName, 0),
        ("root(8)", Problem::NumberCount, 0),
        ("sin(1; 2)", Problem::NumberCount, 0),
        ("root(1; 2; 3)", Problem::NumberCount, 9),
        ("(1; 2)", Problem::NumberCount, 0),
        ("1; 2", Problem::NumberCount, 1),
        ("5 / (2 - 2)", Problem::DivisionByZero, 2),
        ("5 % 0", Problem::DivisionByZero, 2),
        ("5 mod 0", Problem::DivisionByZero, 2),
        ("0^-1", Problem::DivisionByZero, 1),
        ("root(2; 0)", Problem::DivisionByZero, 0),
        ("1 + sqrt(-1)", Problem::NoResult, 4),
        ("(-8)^0.5", Problem::NoResult, 4),
        ("root(-4; 2)", Problem::NoResult, 0),
        ("ln(0)", Problem::NoResult, 0),
        ("log(-1)", Problem::NoResult, 0),
        ("asin(1.0001)", Problem::NoResult, 0),
        ("acos(-2)", Problem::NoResult, 0),
        ("tan(pi / 2)", Problem::NoResult, 0),
        ("1e80 % pi", Problem::NoResult, 5),
        ("sin(1e20)", Problem::AngleTooLarge, 0),
    ] {
        assert_eq!(error(term), (problem, at), "{term}");
    }
    let state = State { angle: Angle::Degrees, ..State::default() };
    assert_eq!(eval("tan(90)", &state).unwrap_err().what, Problem::NoResult);
}

#[test]
fn numbers_end_somewhere() {
    check(&[("10^9999", "1e+9999"), ("10^-9999", "1e-9999"), ("9.9e9999 - 9.8e9999", "1e+9998")]);
    for (term, problem) in [
        ("10^10000", Problem::TooLarge),
        ("9e9999 + 9e9999", Problem::TooLarge),
        ("1e5000 * 1e5000", Problem::TooLarge),
        ("1e9999 / 0.1", Problem::TooLarge),
        ("1e10000", Problem::TooLarge),
        ("1e99999999999999999999", Problem::TooLarge),
        ("exp(1e30)", Problem::TooLarge),
        ("exp(23100)", Problem::TooLarge),
        ("0.5^1e30", Problem::TooSmall),
        ("10^-10000", Problem::TooSmall),
        ("1e-9999%", Problem::TooSmall),
        ("1e-99999999999999999999", Problem::TooSmall),
        ("1e-5000^2", Problem::TooSmall),
        ("exp(-1e30)", Problem::TooSmall),
        ("root(1e-9000; 0.5)", Problem::TooSmall),
    ] {
        assert_eq!(error(term).0, problem, "{term}");
    }
    // Zero has any power of ten.
    check(&[("0e99999999999999999999", "0"), ("0e-99999999999999999999 + 1", "1")]);
}

/// With whole numbers of any length these would not end before the memory does.
#[test]
fn a_power_of_a_power_is_too_large_at_once() {
    let begin = Instant::now();
    assert_eq!(error("9^9^9^9"), (Problem::TooLarge, 3));
    assert_eq!(error("2^2^2^2^2^2^2").0, Problem::TooLarge);
    assert_eq!(result("1.0000000001^10000000000"), "2.718281828323131143949794001297229");
    assert_eq!(result("(-1)^9999999999999999999999"), "-1");
    assert_eq!(result("0.99999^9999"), "0.9048460140744882588856304234660546");
    assert!(begin.elapsed() < Duration::from_secs(2), "it took {:?}", begin.elapsed());
}

/// Runs something with the stack that a thread of a program may have left when
/// it gets here.
fn with_small_stack(run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(128 * 1024).spawn(run).unwrap().join().unwrap();
}

#[test]
fn what_is_too_deep_is_an_error_and_no_crash() {
    with_small_stack(|| {
        // What is behind an operator is one deeper than what is in front of it.
        for (open, close, deep) in [("(", ")", 1), ("-", "", 1), ("2^", "", 1), ("sqrt(", ")", 1), ("root(1; ", ")", 1), ("1 + (", ")", 2)] {
            let nested = |count: usize| format!("{}1{}", open.repeat(count), close.repeat(count));
            let most = (MAX_DEPTH - 1) / deep;
            match eval(&nested(most), &State::default()) {
                Ok(_) => {}
                Err(error) => assert_eq!((error.what, open), (Problem::TooLarge, "2^")),
            }
            for count in [most + 1, 1000.min(MAX_TEXT_BYTES / open.len())] {
                let (problem, at) = error(&open.repeat(count));
                assert_eq!(problem, Problem::TooDeep, "{open}");
                assert!((most * open.len()..=(most + 1) * open.len()).contains(&at), "{open} at {at}");
            }
        }
    });
}

#[test]
fn a_long_term_is_worked_out_and_a_longer_one_is_not() {
    let sum = "1+".repeat(MAX_TEXT_BYTES / 2 - 1) + "11";
    assert_eq!(sum.len(), MAX_TEXT_BYTES);
    assert_eq!(result(&sum), (MAX_TEXT_BYTES / 2 + 10).to_string());
    assert_eq!(error(&(sum + "1")), (Problem::TooLong, MAX_TEXT_BYTES));
    assert_eq!(error(&"\u{20ac}".repeat(2000)), (Problem::TooLong, MAX_TEXT_BYTES - 1));

    // The slowest functions, as many as fit.
    let begin = Instant::now();
    result(&("asin(.1)+".repeat(MAX_TEXT_BYTES / 9 - 1) + "1"));
    assert!(begin.elapsed() < Duration::from_secs(5), "it took {:?}", begin.elapsed());
}

/// Pieces of terms in any order, and characters that nobody expects.
#[test]
fn any_text_has_a_result_or_an_error() {
    const PIECES: &[&str] = &[
        "1", "2.5", "1/3", "99999999999999999999999", ",", ".", "e", "e9", "E-", "1e9999", "1e-9999", "0", "pi", "ans",
        "sin(", "tan(", "root(", "exp(", "ln(", "acos(", "cbrt(", "(", ")", ")", "+", "-", "*", "/", "%", "^", ";", " ", "mod",
        "\u{d7}", "\u{2212}", "\u{20ac}", "\u{0}", "\u{1f600}", "\u{301}", "x", "\n",
    ];
    let mut state = 1u64;
    let mut next = |limit: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % limit
    };
    let mut results = 0;
    for _ in 0..200_000 {
        let text: String = (0..1 + next(12)).map(|_| PIECES[next(PIECES.len())]).collect();
        let angle = if next(2) == 0 { Angle::Radians } else { Angle::Degrees };
        match eval(&text, &State { ans: Decimal::from(-3), angle, ..State::default() }) {
            Ok(value) => {
                results += 1;
                // What is shown can be typed again, and is shown the same.
                let shown = value.to_string();
                assert_eq!(result(&shown), shown, "{text}");
            }
            Err(error) => assert!(text.is_char_boundary(error.at), "{text}: {error:?}"),
        }
    }
    assert!(results > 1000, "only {results} terms had a result");
}

#[test]
fn a_result_is_written_as_the_language_writes_numbers() {
    let (italian, wrong) = Locale::parse(include_str!("../../../languages/it/language.txt"));
    assert!(wrong.is_empty());
    let shown = |term: &str, locale: &Locale| eval(term, &State::default()).unwrap().shown(locale);
    for (term, english, in_italian) in [
        ("1/4", "0.25", "0,25"),
        ("-2.5", "-2.5", "-2,5"),
        ("1234567.5", "1234567.5", "1234567,5"),
        ("1000000", "1000000", "1000000"),
        ("1.5e40", "1.5e+40", "1,5e+40"),
        ("2e40", "2e+40", "2e+40"),
        ("1/3e20", "3.333333333333333333333333333333333e-21", "3,333333333333333333333333333333333e-21"),
        ("0", "0", "0"),
    ] {
        assert_eq!(shown(term, &ENGLISH), english, "{term}");
        assert_eq!(shown(term, &italian), in_italian, "{term}");
        assert_eq!(result(&shown(term, &italian)), result(term), "{term}");
    }
}

#[test]
fn very_large_and_small_results_have_a_power_of_ten() {
    check(&[
        ("10^33", &format!("1{}", "0".repeat(33))),
        ("10^34", "1e+34"),
        ("1e-7", "0.0000001"),
        ("1e-8", "1e-8"),
        ("-1.25e-7", "-0.000000125"),
        ("2/3", "0.6666666666666666666666666666666667"),
        ("2/3 * 10^20", "66666666666666666666.66666666666667"),
        // Rounded up to one digit more.
        ("10^34 - 1", "9999999999999999999999999999999999"),
        ("10^35 - 1", "1e+35"),
        ("1 - 1e-40", "1"),
    ]);
    // As wide as is asked for, for a column.
    assert_eq!(format!("{:>6}|{:<6}|", Decimal::from(12), Decimal::from(-3)), "    12|-3    |");
}

#[test]
fn the_keys_of_a_calculator_need_no_text() {
    let [three, minus_seven] = [3, -7].map(Decimal::from);
    assert_eq!(three.plus(minus_seven), Ok(Decimal::from(-4)));
    assert_eq!(three.minus(minus_seven), Ok(Decimal::from(10)));
    assert_eq!(three.times(minus_seven), Ok(Decimal::from(-21)));
    assert_eq!(Decimal::from(-21).over(three), Ok(minus_seven));
    assert_eq!(minus_seven.remainder(three), Ok(Decimal::from(-1)));
    assert_eq!(three.over(Decimal::ZERO), Err(Problem::DivisionByZero));
    assert_eq!(minus_seven.negated(), Decimal::from(7));
    assert!(minus_seven.is_negative() && !Decimal::ZERO.negated().is_negative());
    assert!(Decimal::default().is_zero());
}

/// Switching to the numbers of programmers and back.
#[test]
fn a_number_becomes_a_whole_one_and_comes_back() {
    let whole = |term: &str| eval(term, &State::default()).unwrap().whole_part();
    assert_eq!(whole("2.99"), Some(2));
    assert_eq!(whole("-2.99"), Some(-2));
    assert_eq!(whole("0.5"), Some(0));
    assert_eq!(whole("1e-9000"), Some(0));
    // This is one, although its digits say 0.999..
    assert_eq!(whole("1/3*3"), Some(1));
    assert_eq!(whole("9223372036854775807"), Some(i64::MAX));
    assert_eq!(whole("-9223372036854775808"), Some(i64::MIN));
    assert_eq!(whole("9223372036854775808"), None);
    assert_eq!(whole("1e9999"), None);
    for value in [0, 1, -1, 1000, i64::MAX, i64::MIN] {
        assert_eq!(Decimal::from(value).whole_part(), Some(value));
        assert_eq!(Decimal::from(value).to_string(), value.to_string());
    }
}

#[test]
fn each_problem_has_a_text_of_its_own() {
    let all = [
        Problem::Empty,
        Problem::UnknownSign,
        Problem::UnknownName,
        Problem::BadNumber,
        Problem::NumberMissing,
        Problem::OperatorMissing,
        Problem::BracketMissing,
        Problem::BracketTooMany,
        Problem::NumberCount,
        Problem::TooDeep,
        Problem::TooLong,
        Problem::DivisionByZero,
        Problem::NoResult,
        Problem::TooLarge,
        Problem::TooSmall,
        Problem::AngleTooLarge,
    ];
    let texts: std::collections::BTreeSet<_> = all.iter().map(|problem| problem.text()).collect();
    assert_eq!(texts.len(), all.len());
    assert_eq!(Problem::DivisionByZero.to_string(), "Division by zero");
    // They stand in the place of the result, which is not a wide one.
    assert!(texts.iter().all(|text| text.len() <= 50 && !text.ends_with('.')));
}
