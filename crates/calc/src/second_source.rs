//! The same calculations by this crate and by programs that know nothing of it:
//! the `decimal` module of `python3` for the arithmetic, and `bc -l` for the
//! angles. All fifty digits are compared, not only the ones that are shown.
//!
//! A computer that does not have the programs says so and leaves the tests out;
//! `tests/results.txt` is there for it.

use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::process::{Command, Stdio};

use crate::decimal::{Decimal, KEPT, MOST};
use crate::programmer::{self, Base};
use crate::{Angle, Problem, State, eval, functions, text};

/// Works out lines that are single operations: the name of one and two numbers.
/// Those of Python are right to the last digit, but for a power, which is worked
/// out with more digits and rounded.
const OPERATIONS: &str = r#"
import sys
from decimal import *
kept = Context(prec=50, rounding=ROUND_HALF_EVEN, Emin=MIN_EMIN, Emax=MAX_EMAX)
more = Context(prec=700, Emin=MIN_EMIN, Emax=MAX_EMAX)
fine = Context(prec=90, Emin=MIN_EMIN, Emax=MAX_EMAX)
operations = {
    'add': kept.add, 'subtract': kept.subtract, 'multiply': kept.multiply, 'divide': kept.divide,
    'remainder': lambda a, b: kept.plus(more.remainder(a, b)),
    'power': lambda a, b: kept.plus(fine.power(a, b)),
    'sqrt': lambda a, b: kept.sqrt(a), 'ln': lambda a, b: kept.ln(a),
    'log': lambda a, b: kept.log10(a), 'exp': lambda a, b: kept.exp(a),
}
lines = sys.stdin.read().splitlines()
for line in lines:
    name, a, b = line.split()
    result = operations[name](more.create_decimal(a), more.create_decimal(b))
    if result and result.adjusted() >= 10000: print('TooLarge')
    elif result and result.adjusted() <= -10000: print('TooSmall')
    else: print(result)
"#;

/// Works out whole terms, with many more digits, and with them how far fifty
/// digits can be off the result: each operation adds what its rounding can do
/// and passes on what those before it did. Where a wrong last digit could turn
/// the result into something else, as at a number that may be zero, it says `?`.
const TERMS: &str = r#"
import sys
from decimal import *
setcontext(Context(prec=130, Emin=MIN_EMIN, Emax=MAX_EMAX, traps=[InvalidOperation, DivisionByZero, Overflow]))
kept = Context(prec=50, rounding=ROUND_HALF_EVEN, Emin=MIN_EMIN, Emax=MAX_EMAX)
class Problem(Exception): pass
def check(ok, what):
    if not ok: raise Problem(what)
def N(value, error=0):
    value, error = Decimal(value), Decimal(error)
    if value:
        check(value.adjusted() < 10000, 'TooLarge')
        check(value.adjusted() > -10000, 'TooSmall')
    if error or kept.plus(value) != value: error += abs(value) * Decimal('1e-49')
    return Number(value, error)
class Number:
    def __init__(self, value, error): self.value, self.error = value, error
    def sure(self): check(not self.error or abs(self.value) > self.error * 10 ** 6, '?')
    def __neg__(self): return Number(-self.value, self.error)
    def __pos__(self): return self
    def __add__(self, other):
        value, error = self.value + other.value, self.error + other.error
        if error and abs(value) < max(abs(self.value), abs(other.value)) * Decimal('1e-45'): error += abs(value)
        return N(value, error)
    def __sub__(self, other): return self + -other
    def __mul__(self, other):
        return N(self.value * other.value, abs(self.value) * other.error + abs(other.value) * self.error + self.error * other.error)
    def __truediv__(self, other):
        other.sure()
        check(other.value, 'DivisionByZero')
        value = self.value / other.value
        return N(value, (self.error + abs(value) * other.error) / abs(other.value) * 2)
    def __mod__(self, other):
        other.sure()
        check(other.value, 'DivisionByZero')
        times = abs(self.value / other.value)
        if not self.error and not other.error:
            with localcontext() as context:
                context.prec = 25000
                value = self.value % other.value
            return N(value)
        error = (self.error + (times + 1) * other.error) * 2
        value = self.value % other.value if times < Decimal('1e40') else Decimal(0)
        check(error * 10 ** 6 < abs(value) and error * 10 ** 6 < abs(other.value) - abs(value), '?')
        return N(value, error)
    def __pow__(self, other):
        other.sure()
        whole = other.value == other.value.to_integral_value()
        if not other.value: return N(1)
        self.sure()
        if not self.value:
            check(other.value > 0, 'DivisionByZero')
            return N(0)
        if self.value < 0:
            check(not other.error, '?')
            check(whole, 'NoResult')
        size = abs(self.value).ln() * other.value
        check(size < 24000, 'TooLarge')
        check(size > -24000, 'TooSmall')
        value = self.value ** other.value
        # What the exponent, the base and the logarithm on the way are off.
        off = abs(size / other.value) * other.error + abs(other.value / self.value) * self.error + abs(size) * Decimal('1e-49')
        off += one(abs(self.value), self.error) * abs(other.value)
        error = abs(value) * off * 2
        exact = whole and not self.error and not other.error and kept.plus(value) == value
        return N(value, 0 if exact else error)
def one(value, error):
    # A rounded number that near to 1 counts as 1. How far it is off.
    off = abs(value - 1)
    return off if error and off < Decimal('1e-45') else 0
def ten(a):
    # The same for the powers of ten, for a logarithm.
    first = a.value.scaleb(-a.value.adjusted())
    return one(first, a.error) + one(first / 10, a.error)
def sqrt(a):
    a.sure()
    check(a.value >= 0, 'NoResult')
    value = a.value.sqrt()
    return N(value, a.error / value if a.error else 0)
def ln(a):
    a.sure()
    check(a.value > 0, 'NoResult')
    return N(a.value.ln(), (a.error / a.value + ten(a)) * 2)
def log(a):
    a.sure()
    check(a.value > 0, 'NoResult')
    return N(a.value.log10(), a.error / a.value + ten(a))
def exp(a):
    check(a.value < 24000, 'TooLarge')
    check(a.value > -24000, 'TooSmall')
    value = a.value.exp()
    return N(value, value * a.error * 2)
lines = sys.stdin.read().splitlines()
for line in lines:
    try:
        result = eval(line)
        print(result.value, result.error)
    except Problem as problem: print(problem)
"#;

/// Works out terms of whole numbers with 64 bits.
const WHOLE_TERMS: &str = r#"
import sys
class Problem(Exception): pass
class N:
    def __init__(self, value): self.value = (value + 2 ** 63) % 2 ** 64 - 2 ** 63
    def __neg__(self): return N(-self.value)
    def __pos__(self): return self
    def __invert__(self): return N(~self.value)
    def __add__(self, other): return N(self.value + other.value)
    def __sub__(self, other): return N(self.value - other.value)
    def __mul__(self, other): return N(self.value * other.value)
    def __and__(self, other): return N(self.value & other.value)
    def __xor__(self, other): return N(self.value ^ other.value)
    def __or__(self, other): return N(self.value | other.value)
    def __truediv__(self, other):
        if not other.value: raise Problem('DivisionByZero')
        size = abs(self.value) // abs(other.value)
        return N(size if (self.value < 0) == (other.value < 0) else -size)
    def __mod__(self, other): return self - self / other * other
    def __lshift__(self, other):
        if other.value < 0: raise Problem('NoResult')
        return N(self.value << min(other.value, 100))
    def __rshift__(self, other):
        if other.value < 0: raise Problem('NoResult')
        return N(self.value >> min(other.value, 100))
lines = sys.stdin.read().splitlines()
for line in lines:
    try: print(eval(line).value)
    except Problem as problem: print(problem)
"#;

/// What a program makes of a text, line by line. `None` without the program.
fn output_of(program: &str, arguments: &[&str], input: &str) -> Option<Vec<String>> {
    let child = Command::new(program)
        .args(arguments)
        .env("BC_LINE_LENGTH", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        eprintln!("{program} is not here, so nothing was compared with it");
        return None;
    };
    let (mut stdin, mut stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let mut output = String::new();
    std::thread::scope(|scope| {
        // From another thread, or both would wait for each other as soon as the
        // pipes are full.
        scope.spawn(move || stdin.write_all(input.as_bytes()).unwrap());
        stdout.read_to_string(&mut output).unwrap();
    });
    assert!(child.wait().unwrap().success(), "{program} failed");
    Some(output.lines().map(str::to_owned).collect())
}

/// Numbers that look random and are the same in each run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let value = (self.0 ^ self.0 >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let value = (value ^ value >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ value >> 31
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len() as u64) as usize]
    }

    /// So many digits, the first of which is not zero.
    fn digits(&mut self, count: u64) -> String {
        (0..count).map(|index| char::from(b'0' + if index == 0 { 1 + self.below(9) } else { self.below(10) } as u8)).collect()
    }

    /// A number of up to fifty digits, whose first one counts a power of ten
    /// from `-range` to `range`.
    fn number(&mut self, range: i64) -> String {
        let count = if self.below(2) == 0 { 1 + self.below(6) } else { 1 + self.below(50) };
        let magnitude = self.below(2 * range as u64 + 1) as i64 - range;
        format!("{}e{}", self.digits(count), magnitude - count as i64 + 1)
    }
}

/// Reads a number of the other program, sign and all, rounded to fifty digits.
fn read(text: &str) -> Decimal {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |digits| (true, digits));
    let (number, length) = text::read(digits).unwrap();
    assert_eq!(length, digits.len(), "{text}");
    if negative { number.negated() } else { number }
}

/// All the digits of a result, or the name of the problem.
fn all_digits(result: Result<Decimal, Problem>) -> String {
    match result {
        Ok(number) => {
            let value = number.wide();
            let digits: String = (0..value.digits()).rev().map(|place| char::from(b'0' + value.digit(place))).collect();
            format!("{}{digits}e{}", if number.negative { "-" } else { "" }, number.exponent)
        }
        Err(problem) => format!("{problem:?}"),
    }
}

fn compare_operations(count: usize, seed: u64) {
    let mut random = Random(seed);
    let mut lines = Vec::new();
    while lines.len() < count {
        let name = random.pick(&["add", "subtract", "multiply", "divide", "remainder", "power", "sqrt", "ln", "log", "exp"]);
        let mut a = random.number(if name == "exp" { 4 } else { 60 });
        let mut b = random.number(60);
        match name {
            // Neighbours, of whose difference only the last digits are left.
            "subtract" | "add" | "ln" | "log" if random.below(4) == 0 => {
                let digits = random.digits(30);
                (a, b) = (format!("1.{digits}7"), format!("1.{digits}"));
                if name.starts_with('l') {
                    let zeros = random.below(40) as usize;
                    a = format!("1.{}{}", "0".repeat(zeros), random.digits(5));
                }
            }
            "power" if random.below(3) == 0 => {
                a = random.number(3);
                b = format!("{}", random.below(3000));
            }
            "power" => {
                a = random.number(10);
                b = random.number(3);
            }
            "sqrt" if random.below(4) == 0 => {
                let root = read(&random.number(20));
                a = all_digits(root.times(root));
            }
            _ => {}
        }
        if random.below(3) == 0 && !matches!(name, "sqrt" | "ln" | "log" | "power") {
            a.insert(0, '-');
        }
        if random.below(3) == 0 {
            b.insert(0, '-');
        }
        lines.push(format!("{name} {a} {b}"));
    }
    let Some(expected) = output_of("python3", &["-I", "-c", OPERATIONS], &(lines.join("\n") + "\n")) else { return };
    assert_eq!(expected.len(), count);
    for (line, expected) in lines.iter().zip(expected) {
        let mut words = line.split(' ');
        let name = words.next().unwrap();
        let [a, b] = [words.next().unwrap(), words.next().unwrap()].map(read);
        let result = match name {
            "add" => a.plus(b),
            "subtract" => a.minus(b),
            "multiply" => a.times(b),
            "divide" => a.over(b),
            "remainder" => a.remainder(b),
            "power" => functions::power(a, b),
            "sqrt" => functions::sqrt(a),
            "ln" => functions::ln(a),
            "log" => functions::log(a),
            _ => functions::exp(a),
        };
        let result = result.and_then(Decimal::in_range);
        let expected = if expected.starts_with("Too") { expected } else { all_digits(Ok(read(&expected))) };
        assert_eq!(all_digits(result), expected, "{line}");
    }
}

#[test]
fn each_operation_has_the_fifty_digits_that_python_has() {
    compare_operations(20_000, 1);
}

#[test]
#[ignore = "runs for some minutes"]
fn each_operation_has_the_fifty_digits_that_python_has_for_a_long_time() {
    compare_operations(1_000_000, 2);
}

fn compare_angles(count: usize, seed: u64) {
    let mut random = Random(seed);
    let mut input = String::from("scale = 130\n");
    let mut questions = Vec::new();
    for _ in 0..count {
        let name = random.pick(&["sin", "cos", "tan", "atan", "asin", "acos"]);
        let count = 1 + random.below(40);
        let digits = random.digits(count);
        let number = if name.starts_with('a') && name != "atan" || random.below(3) == 0 {
            format!("0.{}{digits}", "0".repeat(random.below(6) as usize))
        } else if random.below(10) == 0 {
            // As near to a corner of the circle as fifty digits can be, and the
            // corner far away: the reduction has to know pi for both.
            let count = 1 + random.below(19);
            let quarters = read(&random.digits(count));
            let corner = functions::PI.times_to(&quarters, MOST).over_to(&Decimal::small(2), KEPT);
            let digits = all_digits(Ok(corner));
            let (digits, _) = digits.split_once('e').unwrap();
            let (whole, behind) = digits.split_at(corner.magnitude() as usize + 1);
            format!("{whole}.{behind}")
        } else {
            let whole = random.below(5000);
            format!("{whole}.{digits}")
        };
        let sign = if random.below(2) == 0 { "-" } else { "" };
        // What bc does not have is made of what it has. The arc cosine is what
        // the arc sine leaves of a quarter of the circle.
        let (x, sine) = (format!("({sign}{number})"), format!("a({sign}{number}/sqrt(1-{number}^2))"));
        let term = match name {
            "sin" => format!("s{x}"),
            "cos" => format!("c{x}"),
            "tan" => format!("s{x}/c{x}"),
            "atan" => format!("a{x}"),
            "asin" => sine,
            _ => format!("2*a(1)-{sine}"),
        };
        writeln!(input, "{term}").unwrap();
        questions.push((name, format!("{sign}{number}")));
    }
    let Some(expected) = output_of("bc", &["-l"], &input) else { return };
    assert_eq!(expected.len(), count);
    for ((name, number), expected) in questions.iter().zip(expected) {
        let value = read(number);
        let function = match *name {
            "sin" => functions::sin,
            "cos" => functions::cos,
            "tan" => functions::tan,
            "asin" => functions::asin,
            "acos" => functions::acos,
            _ => functions::atan,
        };
        assert_eq!(all_digits(function(value, Angle::Radians)), all_digits(Ok(read(&expected))), "{name}({number})");
    }
}

#[test]
fn angles_have_the_fifty_digits_that_bc_has() {
    compare_angles(3_000, 3);
}

#[test]
#[ignore = "runs for some minutes"]
fn angles_have_the_fifty_digits_that_bc_has_for_a_long_time() {
    compare_angles(100_000, 4);
}

/// A term of so many numbers, once as people type it and once for Python.
/// Brackets are only there where chance wants them, so that the two have to
/// agree on what is worked out first.
fn random_term(random: &mut Random, numbers: u64, ours: &mut String, theirs: &mut String) {
    fn both(ours: &mut String, theirs: &mut String, text: &str) {
        ours.push_str(text);
        theirs.push_str(text);
    }
    if random.below(8) == 0 {
        both(ours, theirs, random.pick(&["-", "- ", "+"]));
    }
    if numbers == 1 {
        let number = match random.below(6) {
            0 => random.digits(1),
            1 => format!("0.{}", random.digits(2)),
            2 => {
                let count = 1 + random.below(40);
                format!("{}.{}", random.digits(3), random.digits(count))
            }
            3 => format!("{}e{}", random.digits(2), random.below(20) as i64 - 10),
            4 => String::from("0"),
            _ => {
                let count = 1 + random.below(5);
                random.digits(count)
            }
        };
        // Both decimal signs are read.
        ours.push_str(&if random.below(2) == 0 { number.replace('.', ",") } else { number.clone() });
        write!(theirs, "N('{number}')").unwrap();
        return;
    }
    match random.below(10) {
        0 => {
            both(ours, theirs, random.pick(&["sqrt(", "ln(", "log(", "exp("]));
            random_term(random, numbers - 1, ours, theirs);
            both(ours, theirs, ")");
        }
        1 | 2 => {
            both(ours, theirs, "(");
            random_term(random, numbers - 1, ours, theirs);
            both(ours, theirs, ")");
        }
        3 => {
            random_term(random, numbers - 1, ours, theirs);
            ours.push('^');
            theirs.push_str("**");
            let exponent = random.pick(&["2", "3", "-1", "0.5", "10", "-2", "1.5"]);
            ours.push_str(exponent);
            let (sign, digits) = exponent.strip_prefix('-').map_or(("", exponent), |digits| ("-", digits));
            write!(theirs, "{sign}N('{digits}')").unwrap();
        }
        _ => {
            let left = 1 + random.below(numbers - 1);
            random_term(random, left, ours, theirs);
            let operator = random.pick(&["+", "-", "*", "/", " + ", " - ", " * ", " / ", " mod "]);
            ours.push_str(operator);
            theirs.push_str(&operator.replace("mod", "%"));
            random_term(random, numbers - left, ours, theirs);
        }
    }
}

fn compare_terms(count: usize, seed: u64) {
    let mut random = Random(seed);
    let (mut terms, mut input) = (Vec::new(), String::new());
    for _ in 0..count {
        let numbers = 1 + random.below(12);
        let mut ours = String::new();
        random_term(&mut random, numbers, &mut ours, &mut input);
        input.push('\n');
        terms.push(ours);
    }
    let Some(expected) = output_of("python3", &["-I", "-c", TERMS], &input) else { return };
    assert_eq!(expected.len(), count);
    let (mut exact, mut near, mut problems, mut unsure) = (0, 0, 0, 0);
    for (term, expected) in terms.iter().zip(expected) {
        let result = eval(term, &State::default());
        if expected == "?" {
            unsure += 1;
        } else if let Some((value, error)) = expected.split_once(' ') {
            let result = result.unwrap_or_else(|error| panic!("{term}: {error:?} in place of {value}"));
            let (value, error) = (read(value), read(error));
            if error.is_zero() {
                assert_eq!(all_digits(Ok(result)), all_digits(Ok(value)), "{term}");
                exact += 1;
            } else {
                let apart = result.plus_to(&value.negated(), MOST);
                assert_ne!(apart.compare_sizes(&error), std::cmp::Ordering::Greater, "{term}: {result} in place of {value}");
                near += 1;
            }
        } else {
            assert_eq!(result.map(|value| value.to_string()).map_err(|error| format!("{:?}", error.what)), Err(expected), "{term}");
            problems += 1;
        }
    }
    println!("{exact} exact, {near} rounded, {problems} without a result, {unsure} that say nothing");
    assert!(unsure * 20 < count && exact * 10 > count && near * 10 > count, "the terms are not of all kinds");
}

#[test]
fn terms_come_to_what_python_makes_of_them() {
    compare_terms(10_000, 5);
}

#[test]
#[ignore = "runs for some minutes"]
fn terms_come_to_what_python_makes_of_them_for_a_long_time() {
    compare_terms(500_000, 6);
}

/// The same for whole numbers in a base.
fn random_whole_term(random: &mut Random, base: Base, numbers: u64, ours: &mut String, theirs: &mut String) {
    match random.below(8) {
        0 => {
            ours.push_str("not ");
            theirs.push('~');
        }
        1 => {
            ours.push('-');
            theirs.push('-');
        }
        _ => {}
    }
    if numbers == 1 {
        // As many bits as chance wants, and none too often.
        let value = random.next().checked_shr(random.below(65) as u32).unwrap_or(0);
        let value = if base == Base::Decimal { value >> 1 } else { value };
        ours.push_str(&base.written(value.cast_signed()));
        write!(theirs, "N({value})").unwrap();
        return;
    }
    if random.below(4) == 0 {
        for text in [&mut *ours, &mut *theirs] {
            text.push('(');
        }
        random_whole_term(random, base, numbers - 1, ours, theirs);
        for text in [&mut *ours, &mut *theirs] {
            text.push(')');
        }
        return;
    }
    let left = 1 + random.below(numbers - 1);
    random_whole_term(random, base, left, ours, theirs);
    let our_operator = random.pick(&["+", "-", "*", "/", "%", " mod ", "<<", ">>", " and ", " xor ", " or "]);
    let their_operator = match our_operator {
        " mod " => "%",
        " and " => "&",
        " xor " => "^",
        " or " => "|",
        same => same,
    };
    ours.push_str(our_operator);
    theirs.push_str(their_operator);
    if our_operator == "<<" || our_operator == ">>" {
        // Any other number would be too many bits nearly always.
        let count = random.below(70);
        ours.push_str(&base.written(count.cast_signed()));
        write!(theirs, "N({count})").unwrap();
    } else {
        random_whole_term(random, base, numbers - left, ours, theirs);
    }
}

#[test]
fn whole_terms_come_to_what_python_makes_of_them() {
    let mut random = Random(7);
    let (mut terms, mut input) = (Vec::new(), String::new());
    for index in 0..20_000 {
        let base = Base::ALL[index % 4];
        let numbers = 1 + random.below(10);
        let mut ours = String::new();
        random_whole_term(&mut random, base, numbers, &mut ours, &mut input);
        input.push('\n');
        terms.push((base, ours));
    }
    let Some(expected) = output_of("python3", &["-I", "-c", WHOLE_TERMS], &input) else { return };
    assert_eq!(expected.len(), terms.len());
    let mut problems = 0;
    for ((base, term), expected) in terms.iter().zip(expected) {
        let result = match programmer::eval(term, *base, 0) {
            Ok(value) => value.to_string(),
            Err(error) => format!("{:?}", error.what),
        };
        assert_eq!(result, expected, "{term} in {base:?}");
        problems += usize::from(result.starts_with(char::is_alphabetic));
    }
    assert!(problems * 10 < terms.len(), "too many terms have no result");
}
