//! Whole numbers of 64 bits, for programmers.
//!
//! ```text
//! FF + 1     377     1010        numbers in the base that is chosen
//! 0xFF       0o377   0b1010      in the base they name, whatever is chosen
//! + - * / %  mod                 % is what a division leaves
//! << >>                          moves the bits; to the right the sign stays
//! and or xor not                 bit by bit
//! ans                            the last result
//! ```
//!
//! `×`, `÷` and `−` are what they look like, as in the other terms.
//!
//! What holds tighter is worked out first: `not` and the sign, then `*`, `+`,
//! `<<`, `and`, `xor`, `or`. That is the order of Rust and Python; C has the
//! same.
//!
//! A number is what the processor has in a register: `7FFFFFFFFFFFFFFF + 1` is
//! `8000000000000000`, which as a decimal number is the lowest one there is.

use alloc::format;
use alloc::string::String;

use crate::line::{self, Kind};
use crate::{CalcError, MAX_DEPTH, MAX_TEXT_BYTES, Problem};

/// What the digits of a number count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Base {
    Hexadecimal,
    #[default]
    Decimal,
    Octal,
    Binary,
}

impl Base {
    pub const ALL: [Base; 4] = [Base::Hexadecimal, Base::Decimal, Base::Octal, Base::Binary];

    fn radix(self) -> u32 {
        match self {
            Base::Hexadecimal => 16,
            Base::Decimal => 10,
            Base::Octal => 8,
            Base::Binary => 2,
        }
    }

    /// Whether a number in this base can have this digit.
    pub fn has_digit(self, digit: char) -> bool {
        digit.is_digit(self.radix())
    }

    /// The number as it is written in this base. Only a decimal one has a sign;
    /// the others show the bits.
    pub fn written(self, value: i64) -> String {
        match self {
            Base::Hexadecimal => format!("{value:X}"),
            Base::Decimal => format!("{value}"),
            Base::Octal => format!("{value:o}"),
            Base::Binary => format!("{value:b}"),
        }
    }

    /// The number as [`Self::written`], for reading only: with a blank between
    /// groups of digits. Binary groups are whole, because their digits are
    /// counted.
    pub fn grouped(self, value: i64) -> String {
        let written = self.written(value);
        let (sign, digits) = written.split_at(written.len() - written.trim_start_matches('-').len());
        let size = if matches!(self, Base::Hexadecimal | Base::Binary) { 4 } else { 3 };
        let missing = if self == Base::Binary { digits.len().next_multiple_of(size) - digits.len() } else { 0 };
        let mut grouped = String::from(sign);
        let count = missing + digits.len();
        for (index, digit) in core::iter::repeat_n('0', missing).chain(digits.chars()).enumerate() {
            if index > 0 && (count - index).is_multiple_of(size) {
                grouped.push(' ');
            }
            grouped.push(digit);
        }
        grouped
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Token {
    Number(i64),
    /// The decimal number that is one more than the highest there is. With a
    /// sign it is the lowest one, and without one it is too large.
    Lowest,
    Not,
    Operator(Operator),
    Open,
    Close,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operator {
    Or,
    Xor,
    And,
    Left,
    Right,
    Plus,
    Minus,
    Times,
    Over,
    Remainder,
}

impl Operator {
    /// How tight it holds.
    fn hold(self) -> u8 {
        match self {
            Operator::Or => 1,
            Operator::Xor => 2,
            Operator::And => 3,
            Operator::Left | Operator::Right => 4,
            Operator::Plus | Operator::Minus => 5,
            Operator::Times | Operator::Over | Operator::Remainder => 6,
        }
    }

    fn join(self, left: i64, right: i64) -> Result<i64, Problem> {
        Ok(match self {
            Operator::Or => left | right,
            Operator::Xor => left ^ right,
            Operator::And => left & right,
            Operator::Left | Operator::Right if right < 0 => return Err(Problem::NoResult),
            // A processor looks at six bits of the count and would move by one
            // where 65 is meant.
            Operator::Left => u32::try_from(right).ok().and_then(|count| left.checked_shl(count)).unwrap_or(0),
            Operator::Right => left >> right.min(63),
            Operator::Plus => left.wrapping_add(right),
            Operator::Minus => left.wrapping_sub(right),
            Operator::Times => left.wrapping_mul(right),
            Operator::Over | Operator::Remainder if right == 0 => return Err(Problem::DivisionByZero),
            Operator::Over => left.wrapping_div(right),
            Operator::Remainder => left.wrapping_rem(right),
        })
    }
}

/// How tight `not` and a sign hold.
const PREFIX: u8 = 7;

struct Parser<'a> {
    text: &'a str,
    base: Base,
    ans: i64,
    token: Token,
    /// The bytes it begins and ends at.
    from: usize,
    to: usize,
    depth: usize,
}

/// Works out a term. `ans` is the last result.
pub fn eval(text: &str, base: Base, ans: i64) -> Result<i64, CalcError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(CalcError { at: text.floor_char_boundary(MAX_TEXT_BYTES), what: Problem::TooLong });
    }
    let mut parser = Parser { text, base, ans, token: Token::End, from: 0, to: 0, depth: 0 };
    parser.step()?;
    if parser.token == Token::End {
        return Err(parser.error(Problem::Empty));
    }
    let value = parser.term(0)?;
    match parser.token {
        Token::End => Ok(value),
        Token::Close => Err(parser.error(Problem::BracketTooMany)),
        _ => Err(parser.error(Problem::OperatorMissing)),
    }
}

/// Reads a number that is written in `base`, or in the one it names.
fn number(word: &str, base: Base) -> Result<Token, Problem> {
    let named = word.get(..2).and_then(|front| match front {
        "0x" | "0X" => Some(Base::Hexadecimal),
        "0o" | "0O" => Some(Base::Octal),
        // Two digits of a hexadecimal number.
        "0b" | "0B" if base != Base::Hexadecimal => Some(Base::Binary),
        _ => None,
    });
    let (digits, base) = named.map_or((word, base), |named| (&word[2..], named));
    if digits.is_empty() || !digits.chars().all(|ch| base.has_digit(ch)) {
        // A name that nobody knows, or a digit too large.
        let is_word = word.starts_with(|ch: char| !ch.is_ascii_digit()) && base != Base::Hexadecimal;
        return Err(if is_word { Problem::UnknownName } else { Problem::BadNumber });
    }
    let value = u64::from_str_radix(digits, base.radix()).map_err(|_| Problem::TooLarge)?;
    match (i64::try_from(value), base) {
        (Ok(value), _) => Ok(Token::Number(value)),
        (_, Base::Decimal) if value == 1 << 63 => Ok(Token::Lowest),
        (_, Base::Decimal) => Err(Problem::TooLarge),
        // All bits can be written, and the highest is the sign.
        _ => Ok(Token::Number(value.cast_signed())),
    }
}

/// The same term with its numbers in another base. What names its base itself
/// stays, and so does what is no number.
pub(crate) fn rewritten(term: &str, from: Base, to: Base) -> String {
    let mut written = String::with_capacity(term.len());
    let mut done = 0;
    for piece in line::pieces(term, true).iter().filter(|piece| piece.kind == Kind::Number) {
        let word = &term[piece.from..piece.to];
        let value = match number(word, from) {
            Ok(Token::Number(value)) if number(word, to) != Ok(Token::Number(value)) => value,
            Ok(Token::Lowest) => i64::MIN,
            _ => continue,
        };
        written.push_str(&term[done..piece.from]);
        written.push_str(&to.written(value));
        done = piece.to;
    }
    written.push_str(&term[done..]);
    written
}

impl Parser<'_> {
    fn error(&self, what: Problem) -> CalcError {
        CalcError { at: self.from, what }
    }

    fn step(&mut self) -> Result<(), CalcError> {
        let trimmed = self.text[self.to..].trim_start();
        self.from = self.text.len() - trimmed.len();
        let length;
        (self.token, length) = match trimmed.as_bytes() {
            [] => (Token::End, 0),
            [b'+', ..] => (Token::Operator(Operator::Plus), 1),
            [b'-', ..] => (Token::Operator(Operator::Minus), 1),
            [b'*', ..] => (Token::Operator(Operator::Times), 1),
            [b'/', ..] => (Token::Operator(Operator::Over), 1),
            [b'%', ..] => (Token::Operator(Operator::Remainder), 1),
            [b'<', b'<', ..] => (Token::Operator(Operator::Left), 2),
            [b'>', b'>', ..] => (Token::Operator(Operator::Right), 2),
            [b'(', ..] => (Token::Open, 1),
            [b')', ..] => (Token::Close, 1),
            _ if trimmed.starts_with('\u{d7}') => (Token::Operator(Operator::Times), '\u{d7}'.len_utf8()),
            _ if trimmed.starts_with('\u{f7}') => (Token::Operator(Operator::Over), '\u{f7}'.len_utf8()),
            _ if trimmed.starts_with('\u{2212}') => (Token::Operator(Operator::Minus), '\u{2212}'.len_utf8()),
            _ => {
                let length = trimmed.find(|ch: char| !ch.is_alphanumeric()).unwrap_or(trimmed.len());
                if length == 0 {
                    return Err(self.error(Problem::UnknownSign));
                }
                (self.word(&trimmed[..length]).map_err(|what| self.error(what))?, length)
            }
        };
        self.to = self.from + length;
        Ok(())
    }

    /// An operator that is a word, or a number. None of these words has only
    /// letters that are digits somewhere.
    fn word(&self, word: &str) -> Result<Token, Problem> {
        let operators = [("and", Operator::And), ("or", Operator::Or), ("xor", Operator::Xor), ("mod", Operator::Remainder)];
        if let Some((_, operator)) = operators.into_iter().find(|(name, _)| word.eq_ignore_ascii_case(name)) {
            return Ok(Token::Operator(operator));
        }
        if word.eq_ignore_ascii_case("not") {
            return Ok(Token::Not);
        }
        if word.eq_ignore_ascii_case("ans") {
            return Ok(Token::Number(self.ans));
        }
        number(word, self.base)
    }

    /// Works out what comes next, up to an operator that holds less tight than
    /// `least`.
    fn term(&mut self, least: u8) -> Result<i64, CalcError> {
        if self.depth == MAX_DEPTH {
            return Err(self.error(Problem::TooDeep));
        }
        self.depth += 1;
        let mut left = self.operand()?;
        while let Token::Operator(operator) = self.token
            && operator.hold() >= least
        {
            let at = self.from;
            self.step()?;
            let right = self.term(operator.hold() + 1)?;
            left = operator.join(left, right).map_err(|what| CalcError { at, what })?;
        }
        self.depth -= 1;
        Ok(left)
    }

    fn operand(&mut self) -> Result<i64, CalcError> {
        match self.token {
            Token::Number(value) => {
                self.step()?;
                Ok(value)
            }
            Token::Not => {
                self.step()?;
                Ok(!self.term(PREFIX)?)
            }
            Token::Lowest => Err(self.error(Problem::TooLarge)),
            Token::Operator(Operator::Minus) => {
                self.step()?;
                if self.token == Token::Lowest {
                    self.step()?;
                    return Ok(i64::MIN);
                }
                Ok(self.term(PREFIX)?.wrapping_neg())
            }
            Token::Operator(Operator::Plus) => {
                self.step()?;
                self.term(PREFIX)
            }
            Token::Open => {
                self.step()?;
                let value = self.term(0)?;
                match self.token {
                    Token::Close => self.step()?,
                    Token::End => return Err(self.error(Problem::BracketMissing)),
                    _ => return Err(self.error(Problem::OperatorMissing)),
                }
                Ok(value)
            }
            _ => Err(self.error(Problem::NumberMissing)),
        }
    }
}
