//! Terms of whole numbers with 64 bits.

use duffos_calc::programmer::{Base, eval};
use duffos_calc::{MAX_DEPTH, MAX_TEXT_BYTES, Problem};

fn check(base: Base, terms: &[(&str, &str)]) {
    for (term, expected) in terms {
        let value = eval(term, base, 0).unwrap_or_else(|error| panic!("{term}: {error:?}"));
        assert_eq!(base.written(value), *expected, "{term}");
    }
}

#[test]
fn a_number_is_read_in_the_base_that_is_chosen_or_named() {
    check(Base::Hexadecimal, &[("ff + 1", "100"), ("FF", "FF"), ("0x10", "10"), ("0o17", "F"), ("0b1", "B1"), ("1e5", "1E5")]);
    check(Base::Decimal, &[("255", "255"), ("0xFF", "255"), ("0XfF", "255"), ("0o377", "255"), ("0b1111", "15"), ("010", "10")]);
    check(Base::Octal, &[("377", "377"), ("0xFF", "377"), ("7 + 1", "10")]);
    check(Base::Binary, &[("1010", "1010"), ("0b11 + 1", "100"), ("0xF", "1111")]);
}

#[test]
fn operators_work_bit_by_bit() {
    check(Base::Hexadecimal, &[
        ("F0 and 3C", "30"),
        ("F0 or 0F", "FF"),
        ("FF XOR 0F", "F0"),
        ("not 0", "FFFFFFFFFFFFFFFF"),
        ("not not A", "A"),
        ("1 << 3F", "8000000000000000"),
        ("1 << 40", "0"),
        ("1 << 7FFFFFFFFFFFFFFF", "0"),
        ("FF >> 4", "F"),
    ]);
    check(Base::Decimal, &[
        ("not 0", "-1"),
        ("-16 >> 2", "-4"),
        ("-16 >> 64", "-1"),
        ("16 >> 100", "0"),
        ("7 / 2", "3"),
        ("-7 / 2", "-3"),
        ("-7 % 2", "-1"),
        ("7 mod 4", "3"),
        ("6 \u{d7} 7", "42"),
        ("42 \u{f7} 4", "10"),
        ("\u{2212}6 \u{2212} 4", "-10"),
        ("\u{2212}9223372036854775808", "-9223372036854775808"),
        // From the left, and in the order that Rust has.
        ("1 or 2 xor 3 and 4", "3"),
        ("1 + 2 << 3", "24"),
        ("1 << 2 + 3", "32"),
        ("6 and 3 + 1", "4"),
        ("not 1 + 1", "-1"),
        ("- 2 * 3", "-6"),
        ("100 / 10 / 5", "2"),
        ("(1 or 2) * 2", "6"),
    ]);
}

#[test]
fn a_number_has_the_bits_that_a_register_has() {
    check(Base::Hexadecimal, &[("7FFFFFFFFFFFFFFF + 1", "8000000000000000"), ("FFFFFFFFFFFFFFFF + 1", "0"), ("-1", "FFFFFFFFFFFFFFFF")]);
    check(Base::Decimal, &[
        ("0xFFFFFFFFFFFFFFFF", "-1"),
        ("9223372036854775807 + 1", "-9223372036854775808"),
        ("-9223372036854775808", "-9223372036854775808"),
        ("-9223372036854775808 / -1", "-9223372036854775808"),
        ("-9223372036854775808 % -1", "0"),
        ("- -9223372036854775808", "-9223372036854775808"),
    ]);
    // The lowest number is one only with its sign.
    for term in ["9223372036854775808", "0 - 9223372036854775808", "-(9223372036854775808)", "18446744073709551616"] {
        assert_eq!(eval(term, Base::Decimal, 0).unwrap_err().what, Problem::TooLarge, "{term}");
    }
    assert_eq!(eval("10000000000000000", Base::Hexadecimal, 0).unwrap_err().what, Problem::TooLarge);
}

#[test]
fn what_is_written_is_read_again() {
    for value in [0, 1, -1, 10, i64::MAX, i64::MIN, 0x1234_5678_9abc_def0] {
        for base in Base::ALL {
            assert_eq!(eval(&base.written(value), base, 0), Ok(value), "{base:?}");
        }
        assert_eq!(eval("ans", Base::Binary, value), Ok(value));
    }
}

#[test]
fn an_error_says_where_it_is() {
    for (term, base, problem, at) in [
        ("", Base::Decimal, Problem::Empty, 0),
        ("1 +", Base::Decimal, Problem::NumberMissing, 3),
        ("and 1", Base::Decimal, Problem::NumberMissing, 0),
        ("()", Base::Decimal, Problem::NumberMissing, 1),
        ("1 2", Base::Decimal, Problem::OperatorMissing, 2),
        ("(1 2)", Base::Decimal, Problem::OperatorMissing, 3),
        ("1 not 2", Base::Decimal, Problem::OperatorMissing, 2),
        ("(1", Base::Decimal, Problem::BracketMissing, 2),
        ("1)", Base::Decimal, Problem::BracketTooMany, 1),
        ("1.5", Base::Decimal, Problem::UnknownSign, 1),
        ("1 < 2", Base::Decimal, Problem::UnknownSign, 2),
        ("2 + \u{20ac}", Base::Decimal, Problem::UnknownSign, 4),
        ("1 + sqrt(4)", Base::Decimal, Problem::UnknownName, 4),
        ("\u{e0}", Base::Decimal, Problem::UnknownName, 0),
        ("12", Base::Binary, Problem::BadNumber, 0),
        ("1 + 8", Base::Octal, Problem::BadNumber, 4),
        ("FG", Base::Hexadecimal, Problem::BadNumber, 0),
        ("0x", Base::Decimal, Problem::BadNumber, 0),
        ("5\u{b2}", Base::Decimal, Problem::BadNumber, 0),
        ("1 / 0", Base::Decimal, Problem::DivisionByZero, 2),
        ("1 mod 0", Base::Decimal, Problem::DivisionByZero, 2),
        ("1 << -1", Base::Decimal, Problem::NoResult, 2),
    ] {
        let error = eval(term, base, 0).expect_err(term);
        assert_eq!((error.what, error.at), (problem, at), "{term}");
    }
}

#[test]
fn what_is_too_deep_or_too_long_is_an_error() {
    let nested = |count: usize| format!("{}1{}", "(".repeat(count), ")".repeat(count));
    assert_eq!(eval(&nested(MAX_DEPTH - 1), Base::Decimal, 0), Ok(1));
    for term in [nested(MAX_DEPTH), nested(1000), "-".repeat(1000), "not ".repeat(1000)] {
        assert_eq!(eval(&term, Base::Decimal, 0).unwrap_err().what, Problem::TooDeep);
    }
    assert_eq!(eval(&"1".repeat(MAX_TEXT_BYTES + 1), Base::Decimal, 0).unwrap_err().what, Problem::TooLong);
}

#[test]
fn any_text_has_a_result_or_an_error() {
    const PIECES: &[&str] = &[
        "1", "0", "F", "0x", "0b1", "9", "and", "or", "xor", "not", "mod", " ", " ", "+", "-", "*", "/", "%", "<<", ">>", "<", "(", ")", "ans",
        "\u{e0}", "\u{1f600}", ".",
    ];
    let mut state = 1u64;
    let mut next = |limit: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % limit
    };
    let mut results = 0;
    for _ in 0..200_000 {
        let text: String = (0..1 + next(12)).map(|_| PIECES[next(PIECES.len())]).collect();
        match eval(&text, Base::ALL[next(4)], i64::MIN) {
            Ok(_) => results += 1,
            Err(error) => assert!(text.is_char_boundary(error.at), "{text}: {error:?}"),
        }
    }
    assert!(results > 1000, "only {results} terms had a result");
}

#[test]
fn digits_stand_in_groups_for_reading() {
    for (base, value, expected) in [
        (Base::Hexadecimal, 0, "0"),
        (Base::Hexadecimal, 0x1_F00D, "1 F00D"),
        (Base::Hexadecimal, -1, "FFFF FFFF FFFF FFFF"),
        (Base::Decimal, 999, "999"),
        (Base::Decimal, -123, "-123"),
        (Base::Decimal, -1_234_567, "-1 234 567"),
        (Base::Octal, 0o1234, "1 234"),
        (Base::Binary, 0, "0000"),
        (Base::Binary, 0b1_0110, "0001 0110"),
    ] {
        assert_eq!(base.grouped(value), expected);
    }
    assert_eq!(Base::Binary.grouped(i64::MIN).len(), 64 + 15);
}
