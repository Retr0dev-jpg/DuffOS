//! Terms as people type them.
//!
//! ```text
//! 1 + 2.5   1,5 * 2   6 / 4      numbers with . or , and what they are joined by
//! 2^3^2     -2^2                 powers, from the right: 512, and -4
//! 7 % 4     7 mod 4              what a division leaves, if a number follows
//! 200 + 10%                      a part of a hundred: 220
//! 1.5e-7    2e3                  powers of ten
//! pi  e  ans  mem                numbers with a name: ans is the last result, and
//!                                mem what the memory of the calculator holds
//! sqrt(2)   root(27; 3)          functions; ; stands between two numbers
//! ```
//!
//! `×`, `÷` and `−` are what they look like. Words may be written in large
//! letters.
//!
//! [`Parser::term`] calls itself for each bracket that is open. The arithmetic
//! needs some hundred bytes of the stack, and as a part of that function it
//! would need them again for every bracket. So what works something out is a
//! function that stays one.

use crate::decimal::{Decimal, KEPT};
use crate::functions::{self, E, PI};
use crate::text;
use crate::{Angle, CalcError, Problem, State};

/// How deep brackets, signs and powers may be inside each other. Every one of
/// them needs some of the stack.
pub const MAX_DEPTH: usize = 100;
/// The longest term.
pub const MAX_TEXT_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Token<'a> {
    Number(Decimal),
    Word(&'a str),
    Sign(char),
    End,
}

/// What stands between two numbers.
#[derive(Clone, Copy, PartialEq)]
enum Operator {
    Plus,
    Minus,
    Times,
    Over,
    Remainder,
    Power,
}

impl Operator {
    /// How tight it holds. What holds tighter is worked out first.
    fn hold(self) -> u8 {
        match self {
            Operator::Plus | Operator::Minus => 1,
            Operator::Times | Operator::Over | Operator::Remainder => 2,
            Operator::Power => POWER,
        }
    }
}

/// How tight a power holds, and with it the sign in front of one: -2^2 is -4.
const POWER: u8 = 3;

/// A number on the way to the result.
#[derive(Clone, Copy)]
struct Value {
    number: Decimal,
    /// It is a number of hundredths, and nothing but a sign was put to it. Added
    /// to another number, it is a part of that.
    percent: bool,
}

struct Parser<'a> {
    text: &'a str,
    state: &'a State,
    /// What comes next, and the bytes it begins and ends at.
    token: Token<'a>,
    from: usize,
    to: usize,
    depth: usize,
}

/// Works out a term.
///
/// The result is exact as long as fifty digits are enough for it, and rounded to
/// them where they are not. What is left between two rounded numbers that should
/// be the same is nothing: `1/3*3 - 1` and `sin(pi)` are 0.
pub fn eval(text: &str, state: &State) -> Result<Decimal, CalcError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(CalcError { at: text.floor_char_boundary(MAX_TEXT_BYTES), what: Problem::TooLong });
    }
    let mut parser = Parser { text, state, token: Token::End, from: 0, to: 0, depth: 0 };
    parser.step()?;
    if parser.token == Token::End {
        return Err(parser.error(Problem::Empty));
    }
    let value = parser.term(0)?;
    match parser.token {
        Token::End => Ok(value.number),
        Token::Sign(')') => Err(parser.error(Problem::BracketTooMany)),
        Token::Sign(';') => Err(parser.error(Problem::NumberCount)),
        _ => Err(parser.error(Problem::OperatorMissing)),
    }
}

impl<'a> Parser<'a> {
    /// A problem with what comes next.
    fn error(&self, what: Problem) -> CalcError {
        CalcError { at: self.from, what }
    }

    /// Goes on to the next token.
    fn step(&mut self) -> Result<(), CalcError> {
        let trimmed = self.text[self.to..].trim_start();
        self.from = self.text.len() - trimmed.len();
        self.to = self.from;
        let Some(first) = trimmed.chars().next() else {
            self.token = Token::End;
            return Ok(());
        };
        let length;
        (self.token, length) = match first {
            '0'..='9' | '.' | ',' => {
                let (number, length) = text::read(trimmed).map_err(|what| self.error(what))?;
                (Token::Number(number), length)
            }
            _ if first.is_alphabetic() => {
                let length = trimmed.find(|ch: char| !ch.is_alphanumeric()).unwrap_or(trimmed.len());
                (Token::Word(&trimmed[..length]), length)
            }
            '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')' | ';' => (Token::Sign(first), 1),
            '\u{d7}' => (Token::Sign('*'), first.len_utf8()),
            '\u{f7}' => (Token::Sign('/'), first.len_utf8()),
            '\u{2212}' => (Token::Sign('-'), first.len_utf8()),
            _ => return Err(self.error(Problem::UnknownSign)),
        };
        self.to += length;
        Ok(())
    }

    /// Whether a number or something that comes to one stands behind the next
    /// token. Behind a `%` that decides what it means; a sign does not count,
    /// because `10% - 3` is meant as it looks.
    fn number_follows(&self) -> bool {
        let next = self.text[self.to..].trim_start();
        let is_operator = next.get(..3).is_some_and(|word| word.eq_ignore_ascii_case("mod"));
        next.starts_with(|ch: char| ch.is_alphanumeric() || matches!(ch, '.' | ',' | '(')) && !is_operator
    }

    /// The operator that comes next, if it is one between two numbers.
    fn operator(&self) -> Option<Operator> {
        Some(match self.token {
            Token::Sign('+') => Operator::Plus,
            Token::Sign('-') => Operator::Minus,
            Token::Sign('*') => Operator::Times,
            Token::Sign('/') => Operator::Over,
            Token::Sign('^') => Operator::Power,
            Token::Sign('%') if self.number_follows() => Operator::Remainder,
            Token::Word(word) if word.eq_ignore_ascii_case("mod") => Operator::Remainder,
            _ => return None,
        })
    }

    /// Works out what comes next, up to an operator that holds less tight than
    /// `least`.
    fn term(&mut self, least: u8) -> Result<Value, CalcError> {
        if self.depth == MAX_DEPTH {
            return Err(self.error(Problem::TooDeep));
        }
        self.depth += 1;
        let mut left = self.operand()?;
        loop {
            let at = self.from;
            if let Some(operator) = self.operator() {
                if operator.hold() < least {
                    break;
                }
                self.step()?;
                // From the left, but for powers.
                let right = self.term(if operator == Operator::Power { POWER } else { operator.hold() + 1 })?;
                let number = join(operator, left.number, right).map_err(|what| CalcError { at, what })?;
                left = Value { number, percent: false };
            } else if self.token == Token::Sign('%') {
                let number = left.number.shifted(-2).in_range().map_err(|what| self.error(what))?;
                left = Value { number, percent: true };
                self.step()?;
            } else {
                break;
            }
        }
        self.depth -= 1;
        Ok(left)
    }

    /// A number, whatever it is written as: with a sign, by a name, in brackets
    /// or as the result of a function.
    fn operand(&mut self) -> Result<Value, CalcError> {
        let (token, from) = (self.token, self.from);
        let number = match token {
            Token::Number(number) => {
                let number = number.in_range().map_err(|what| self.error(what))?;
                self.step()?;
                number
            }
            Token::Sign(sign @ ('-' | '+')) => {
                self.step()?;
                let value = self.term(POWER)?;
                return Ok(if sign == '-' { Value { number: value.number.negated(), ..value } } else { value });
            }
            Token::Sign('(') => {
                let (number, None) = self.brackets()? else {
                    return Err(CalcError { at: from, what: Problem::NumberCount });
                };
                number
            }
            Token::Word(word) if self.operator().is_none() => {
                self.step()?;
                self.word(word, from)?
            }
            _ => return Err(self.error(Problem::NumberMissing)),
        };
        Ok(Value { number, percent: false })
    }

    /// Reads one or two numbers in brackets.
    fn brackets(&mut self) -> Result<(Decimal, Option<Decimal>), CalcError> {
        self.step()?;
        let first = self.term(0)?.number;
        let second = if self.token == Token::Sign(';') {
            self.step()?;
            Some(self.term(0)?.number)
        } else {
            None
        };
        match self.token {
            Token::Sign(')') => self.step()?,
            Token::End => return Err(self.error(Problem::BracketMissing)),
            Token::Sign(';') => return Err(self.error(Problem::NumberCount)),
            _ => return Err(self.error(Problem::OperatorMissing)),
        }
        Ok((first, second))
    }

    /// What a word stands for that began at `from`.
    fn word(&mut self, word: &str, from: usize) -> Result<Decimal, CalcError> {
        if let Some(number) = named(word, self.state) {
            return Ok(number);
        }
        let Some(function) = function(word) else {
            return Err(CalcError { at: from, what: Problem::UnknownName });
        };
        if self.token != Token::Sign('(') {
            return Err(self.error(Problem::BracketMissing));
        }
        let (first, second) = self.brackets()?;
        function.of(first, second, self.state.angle).map_err(|what| CalcError { at: from, what })
    }
}

/// The numbers that have a name.
#[inline(never)]
fn named(word: &str, state: &State) -> Option<Decimal> {
    let numbers = [("pi", PI), ("e", E), ("ans", state.ans), ("mem", state.mem)];
    let (_, number) = numbers.into_iter().find(|(name, _)| word.eq_ignore_ascii_case(name))?;
    // Those without an end have more digits here than others.
    Some(number.rounded(KEPT))
}

/// A function by the kind of what it is given.
enum Function {
    Of(fn(Decimal) -> Result<Decimal, Problem>),
    Angle(fn(Decimal, Angle) -> Result<Decimal, Problem>),
    OfTwo(fn(Decimal, Decimal) -> Result<Decimal, Problem>),
}

impl Function {
    #[inline(never)]
    fn of(&self, first: Decimal, second: Option<Decimal>, angle: Angle) -> Result<Decimal, Problem> {
        let result = match (self, second) {
            (Function::Of(function), None) => function(first),
            (Function::Angle(function), None) => function(first, angle),
            (Function::OfTwo(function), Some(second)) => function(first, second),
            _ => Err(Problem::NumberCount),
        };
        result?.in_range()
    }
}

static FUNCTIONS: [(&str, Function); 12] = [
    ("sqrt", Function::Of(functions::sqrt)),
    ("cbrt", Function::Of(|value| functions::root(value, Decimal::small(3)))),
    ("root", Function::OfTwo(functions::root)),
    ("exp", Function::Of(functions::exp)),
    ("ln", Function::Of(functions::ln)),
    ("log", Function::Of(functions::log)),
    ("sin", Function::Angle(functions::sin)),
    ("cos", Function::Angle(functions::cos)),
    ("tan", Function::Angle(functions::tan)),
    ("asin", Function::Angle(functions::asin)),
    ("acos", Function::Angle(functions::acos)),
    ("atan", Function::Angle(functions::atan)),
];

/// The function with this name.
fn function(word: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|(name, _)| word.eq_ignore_ascii_case(name)).map(|(_, function)| function)
}

/// Whether a word is the name of a function.
pub(crate) fn is_function(word: &str) -> bool {
    function(word).is_some()
}

/// Joins two numbers.
#[inline(never)]
fn join(operator: Operator, left: Decimal, right: Value) -> Result<Decimal, Problem> {
    let number = right.number;
    match operator {
        // 200 + 10% is a tenth more than 200.
        Operator::Plus if right.percent => left.plus(left.times(number)?),
        Operator::Minus if right.percent => left.minus(left.times(number)?),
        Operator::Plus => left.plus(number),
        Operator::Minus => left.minus(number),
        Operator::Times => left.times(number),
        Operator::Over => left.over(number),
        Operator::Remainder => left.remainder(number),
        Operator::Power => functions::power(left, number)?.in_range(),
    }
}
