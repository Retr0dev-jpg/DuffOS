//! Terms: what stands between `$((` and `))`.
//!
//! Whole numbers of 64 bits with the signs of the language C, which
//! includes comparing (`1` for yes, `0` for no), `? :` and storing in a
//! variable (`x = x + 1`, `x += 1`). A sum that is too large begins again at
//! the smallest number, as it does in every shell.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say};

use crate::stack::{Stack, TOO_DEEP};
use crate::vars::{TooLong, Variables};

/// Why a term has no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SumError {
    DivisionByZero,
    /// The value of a variable, or something in the term.
    NoNumber(String),
    /// What stands where nothing like it is expected.
    Unexpected(String),
    Unfinished,
    TooDeep,
    NoRoom(TooLong),
}

impl Say for SumError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            SumError::DivisionByZero => say!(to, "a number cannot be divided by zero"),
            SumError::NoNumber(text) => say!(to, "\"{text}\" is no number", text = Plain(text)),
            SumError::Unexpected(text) => say!(to, "\"{text}\" is not expected here", text = Plain(text)),
            SumError::Unfinished => say!(to, "the term is not finished"),
            SumError::TooDeep => TOO_DEEP.say(to),
            SumError::NoRoom(error) => error.say(to),
        }
    }
}

/// Works out a term. An empty one is zero.
pub(crate) fn work_out(term: &str, variables: &mut Variables, stack: Stack) -> Result<i64, SumError> {
    let mut sum = Sum {
        rest: term.trim_ascii_start(),
        variables,
        stack,
    };
    if sum.rest.is_empty() {
        return Ok(0);
    }
    let value = sum.assignment(true)?;
    if sum.rest.is_empty() { Ok(value) } else { Err(sum.unexpected()) }
}

/// A number as it can stand in a term or in a variable: decimal, with `0x`
/// in front hexadecimal, with a `0` in front octal.
pub(crate) fn number(text: &str) -> Option<i64> {
    let (minus, digits) = match text.strip_prefix(['-', '+']) {
        Some(digits) => (text.starts_with('-'), digits),
        None => (false, text),
    };
    let (digits, base) = if let Some(digits) = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        (digits, 16)
    } else if digits.len() > 1 && digits.starts_with('0') {
        (&digits[1..], 8)
    } else {
        (digits, 10)
    };
    if digits.starts_with(['-', '+']) {
        return None;
    }
    // The smallest number has no counterpart above zero.
    let value = i128::from_str_radix(digits, base).ok()?;
    i64::try_from(if minus { -value } else { value }).ok()
}

/// The signs that stand between two numbers, from those that hold least
/// together to those that hold most. Of two signs that begin alike the
/// longer one comes first.
const LEVELS: [&[&str]; 10] = [
    &["||"],
    &["&&"],
    &["|"],
    &["^"],
    &["&"],
    &["==", "!="],
    &["<=", ">=", "<", ">"],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "%"],
];
/// Every sign, the longer ones first.
const SIGNS: [&str; 30] = [
    "<<=", ">>=", "||", "&&", "==", "!=", "<=", ">=", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "=", "|",
    "^", "&", "<", ">", "+", "-", "*", "/", "%", "?",
];

struct Sum<'a, 'v> {
    rest: &'a str,
    variables: &'v mut Variables,
    stack: Stack,
}

impl<'a> Sum<'a, '_> {
    fn unexpected(&self) -> SumError {
        match self.rest.split_ascii_whitespace().next() {
            Some(text) => SumError::Unexpected(text.chars().take(20).collect()),
            None => SumError::Unfinished,
        }
    }

    /// The sign that comes next, which is the longest one that fits.
    fn sign(&self) -> &'static str {
        SIGNS.into_iter().find(|sign| self.rest.starts_with(sign)).unwrap_or("")
    }

    fn pass(&mut self, bytes: usize) {
        self.rest = self.rest[bytes..].trim_ascii_start();
    }

    fn take(&mut self, sign: &str) -> bool {
        let there = self.rest.starts_with(sign);
        if there {
            self.pass(sign.len());
        }
        there
    }

    /// The name or number that comes next.
    fn word(&self) -> &'a str {
        let length = self
            .rest
            .find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
            .unwrap_or(self.rest.len());
        &self.rest[..length]
    }

    /// To be asked before a term inside of the one that is read.
    fn deeper(&self) -> Result<(), SumError> {
        if self.stack.is_full() { Err(SumError::TooDeep) } else { Ok(()) }
    }

    fn value_of(&self, name: &str) -> Result<i64, SumError> {
        match self.variables.get(name).map(str::trim) {
            None | Some("") => Ok(0),
            Some(value) => number(value).ok_or_else(|| SumError::NoNumber(value.chars().take(40).collect())),
        }
    }

    /// A term that may store its value. Without `live` it is only read: it
    /// is the side of a `&&`, `||` or `? :` that does not count.
    fn assignment(&mut self, live: bool) -> Result<i64, SumError> {
        self.deeper()?;
        let name = self.word();
        let before = self.rest;
        let mut value = None;
        if crate::lex::is_name(name) {
            self.pass(name.len());
            let sign = self.sign();
            if let Some(operator) = sign.strip_suffix('=').filter(|_| !matches!(sign, "==" | "!=" | "<=" | ">=")) {
                self.pass(sign.len());
                let mut new = self.assignment(live)?;
                if live {
                    if !operator.is_empty() {
                        new = calculate(operator, self.value_of(name)?, new)?;
                    }
                    self.variables.set(name, format!("{new}")).map_err(SumError::NoRoom)?;
                }
                value = Some(new);
            } else {
                self.rest = before;
            }
        }
        match value {
            Some(value) => Ok(value),
            None => self.choice(live),
        }
    }

    /// `a ? b : c`
    fn choice(&mut self, live: bool) -> Result<i64, SumError> {
        let condition = self.between(0, live)?;
        if !self.take("?") {
            return Ok(condition);
        }
        let yes = self.assignment(live && condition != 0)?;
        if !self.take(":") {
            return Err(self.unexpected());
        }
        let no = self.assignment(live && condition == 0)?;
        Ok(if condition != 0 { yes } else { no })
    }

    /// Numbers with signs of this level or a higher one between them.
    fn between(&mut self, level: usize, live: bool) -> Result<i64, SumError> {
        let mut left = self.single(live)?;
        loop {
            let sign = self.sign();
            let Some(found) = LEVELS.iter().position(|signs| signs.contains(&sign)).filter(|&found| found >= level) else {
                return Ok(left);
            };
            self.pass(sign.len());
            left = match sign {
                "&&" => (self.between(found + 1, live && left != 0)? != 0 && left != 0) as i64,
                "||" => (self.between(found + 1, live && left == 0)? != 0 || left != 0) as i64,
                sign => {
                    let right = self.between(found + 1, live)?;
                    // Nobody asks for the value of what does not count,
                    // and a division by zero in it is none.
                    if live { calculate(sign, left, right)? } else { 0 }
                }
            };
        }
    }

    /// One number, name or bracket, with the signs in front of it.
    fn single(&mut self, live: bool) -> Result<i64, SumError> {
        self.deeper()?;
        Ok(if self.take("-") {
            self.single(live)?.wrapping_neg()
        } else if self.take("+") {
            self.single(live)?
        } else if self.take("!") {
            (self.single(live)? == 0) as i64
        } else if self.take("~") {
            !self.single(live)?
        } else if self.take("(") {
            let value = self.assignment(live)?;
            if !self.take(")") {
                return Err(self.unexpected());
            }
            value
        } else {
            let word = self.word();
            let value = if word.is_empty() {
                return Err(self.unexpected());
            } else if crate::lex::is_name(word) {
                // What does not count need not be a number either.
                if live { self.value_of(word)? } else { 0 }
            } else {
                number(word).ok_or_else(|| SumError::NoNumber(word.chars().take(40).collect()))?
            };
            self.pass(word.len());
            value
        })
    }
}

fn calculate(sign: &str, left: i64, right: i64) -> Result<i64, SumError> {
    if right == 0 && matches!(sign, "/" | "%") {
        return Err(SumError::DivisionByZero);
    }
    Ok(match sign {
        "|" => left | right,
        "^" => left ^ right,
        "&" => left & right,
        "==" => (left == right) as i64,
        "!=" => (left != right) as i64,
        "<=" => (left <= right) as i64,
        ">=" => (left >= right) as i64,
        "<" => (left < right) as i64,
        ">" => (left > right) as i64,
        "<<" => left.wrapping_shl(right as u32),
        ">>" => left.wrapping_shr(right as u32),
        "+" => left.wrapping_add(right),
        "-" => left.wrapping_sub(right),
        "*" => left.wrapping_mul(right),
        "/" => left.wrapping_div(right),
        _ => left.wrapping_rem(right),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Memory;

    fn value(term: &str) -> Result<i64, SumError> {
        let mut variables = Variables::new(&Memory::new());
        for (name, value) in [("x", "7"), ("y", " -3 "), ("word", "abc"), ("empty", ""), ("hex", "0x1F")] {
            variables.set(name, value.into()).unwrap();
        }
        work_out(term, &mut variables, Stack::new())
    }

    #[test]
    fn terms() {
        for (term, result) in [
            ("", 0),
            ("  ", 0),
            ("1", 1),
            (" 1 + 2 * 3 ", 7),
            ("(1+2)*3", 9),
            ("10-2-3", 5),
            ("100/7/2", 7),
            ("-7/2", -3),
            ("-7%3", -1),
            ("2+-3", -1),
            ("- - 3", 3),
            ("!0+!5", 1),
            ("~0", -1),
            ("1<2", 1),
            ("2<=1", 0),
            ("3>2>1", 0),
            ("1==1!=0", 1),
            ("1<<4>>1", 8),
            ("6&3|8^1", 11),
            ("1||0&&0", 1),
            ("0&&1||1", 1),
            ("1?2:3", 2),
            ("0?2:0?3:4", 4),
            ("0x10+010", 24),
            ("x*x+y", 46),
            ("nothing+1", 1),
            ("empty+1", 1),
            ("hex", 31),
            ("x=3,", 3),
        ] {
            if term.ends_with(',') {
                assert_eq!(value(term), Err(SumError::Unexpected(",".into())));
            } else {
                assert_eq!(value(term), Ok(result), "{term}");
            }
        }
    }

    #[test]
    fn variables_can_be_stored() {
        let mut variables = Variables::new(&Memory::new());
        for (term, result, x) in [
            ("x=5", 5, "5"),
            ("x+=2*3", 11, "11"),
            ("x = y = 4", 4, "4"),
            ("x-=1", 3, "3"),
            ("x*=7", 21, "21"),
            ("x/=2", 10, "10"),
            ("x%=4", 2, "2"),
            ("x<<=3", 16, "16"),
            ("x>>=1", 8, "8"),
            ("x|=3", 11, "11"),
            ("x&=6", 2, "2"),
            ("x^=1", 3, "3"),
            ("(x=9)+x", 18, "9"),
            // The side that does not count is only read.
            ("0&&(x=1)", 0, "9"),
            ("1||(x=1)", 1, "9"),
            ("1?2:(x=1)", 2, "9"),
            ("x==9", 1, "9"),
            ("x!=9", 0, "9"),
            ("x<=9", 1, "9"),
        ] {
            assert_eq!(work_out(term, &mut variables, Stack::new()), Ok(result), "{term}");
            assert_eq!(variables.get("x"), Some(x), "{term}");
        }
    }

    #[test]
    fn mistakes() {
        for (term, error) in [
            ("1/0", SumError::DivisionByZero),
            ("1%(2-2)", SumError::DivisionByZero),
            ("1+", SumError::Unfinished),
            ("(1", SumError::Unfinished),
            ("1 2", SumError::Unexpected("2".into())),
            ("1)", SumError::Unexpected(")".into())),
            ("*2", SumError::Unexpected("*2".into())),
            ("1?2", SumError::Unfinished),
            ("2=3", SumError::Unexpected("=3".into())),
            ("word+1", SumError::NoNumber("abc".into())),
            ("12ab", SumError::NoNumber("12ab".into())),
            ("09", SumError::NoNumber("09".into())),
            ("0x", SumError::NoNumber("0x".into())),
            ("9223372036854775808", SumError::NoNumber("9223372036854775808".into())),
            ("1.5", SumError::Unexpected(".5".into())),
        ] {
            assert_eq!(value(term), Err(error), "{term}");
        }
        assert_eq!(value("0&&1/0"), Ok(0));
        assert_eq!(value("1||1/0"), Ok(1));
        assert_eq!(value("0&&word"), Ok(0));
        assert_eq!(value("1?2:word%3"), Ok(2));
        assert_eq!(value("0?word+(y=1):y"), Ok(-3));
    }

    #[test]
    fn the_largest_numbers() {
        assert_eq!(value("9223372036854775807+1"), Ok(i64::MIN));
        assert_eq!(value("(-9223372036854775807-1)/-1"), Ok(i64::MIN));
        assert_eq!(value("(-9223372036854775807-1)%-1"), Ok(0));
        assert_eq!(value("-(-9223372036854775807-1)"), Ok(i64::MIN));
        assert_eq!(value("1<<64"), Ok(1));
        assert_eq!(value("1<<-1"), Ok(i64::MIN));
        assert_eq!(number("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(number("--5"), None);
        assert_eq!(number("0x-5"), None);
        assert_eq!(number(""), None);
        assert_eq!(number("-"), None);
    }

    #[test]
    fn deep_and_long_terms() {
        for deep in ["(".repeat(20_000), "-".repeat(20_000), "1?".repeat(20_000), "x=".repeat(20_000)] {
            assert_eq!(value(&deep), Err(SumError::TooDeep));
        }
        let long = format!("{}1", "1+".repeat(100_000));
        assert_eq!(value(&long), Ok(100_001));
        // Brackets side by side are not inside of each other.
        assert_eq!(value(&format!("{}0", "(1)+".repeat(1000))), Ok(1000));
    }
}
