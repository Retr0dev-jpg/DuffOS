//! What a calculator works out.
//!
//! * [`Decimal`]: a number with fifty decimal digits. 0.1 and 0.2 are 0.3,
//!   because a tenth is a tenth here and not a sum of halves, quarters and
//!   eighths as in the numbers of a processor. Up to 34 digits are shown.
//! * [`eval`]: works out a term as people type it: `(1 + 2) * sqrt(9)`.
//! * [`programmer`]: the same for whole numbers of 64 bits, in the four bases
//!   and with the operators programmers want.
//! * [`pad`]: what the keys of a calculator do to the term that is being typed,
//!   its memory, and the terms that were worked out before.
//!
//! ```
//! use duffos_calc::{State, eval};
//!
//! let state = State::default();
//! assert_eq!(eval("0.1 + 0.2", &state).unwrap().to_string(), "0.3");
//! assert_eq!(eval("200 + 10%", &state).unwrap().to_string(), "220");
//! assert_eq!(eval("2^0.5", &state).unwrap().to_string(), "1.414213562373095048801688724209698");
//!
//! let error = eval("5 / (2 - 2)", &state).unwrap_err();
//! assert_eq!((error.at, error.what.text()), (2, "Division by zero"));
//! ```
//!
//! There is no floating point in it, so a program that uses it needs none. What
//! is typed can be anything: a term that would take forever, or the whole
//! memory, is an error, and so is one with too many brackets.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod decimal;
mod eval;
mod functions;
mod line;
pub mod pad;
pub mod programmer;
#[cfg(all(test, target_os = "linux"))]
mod second_source;
mod text;
mod wide;

use core::fmt;

use duffos_lang::t;

pub use decimal::Decimal;
pub use eval::{MAX_DEPTH, MAX_TEXT_BYTES, eval};
pub use text::SHOWN;

/// What angles are measured in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Angle {
    /// A circle has twice pi of them.
    #[default]
    Radians,
    /// A circle has 360 of them.
    Degrees,
}

/// What a term can refer to that is not in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The last result, which is called `ans`.
    pub ans: Decimal,
    /// What the memory of the calculator holds, which is called `mem`.
    pub mem: Decimal,
    pub angle: Angle,
}

/// Why there is no result, and where in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalcError {
    /// The byte of the text at which it was seen; its length if something is
    /// missing at the end. A character always begins there.
    pub at: usize,
    pub what: Problem,
}

/// What is wrong with a term.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// There is nothing to work out.
    Empty,
    /// A character that means nothing here.
    UnknownSign,
    /// A word that is no function, no number and no operator.
    UnknownName,
    /// A number that is written in no way there is: two decimal signs, or a
    /// digit that the base does not have.
    BadNumber,
    /// A number, a function or a bracket should stand here.
    NumberMissing,
    /// Two numbers follow each other with nothing between them.
    OperatorMissing,
    /// A bracket is not closed, or a function has none.
    BracketMissing,
    /// A bracket is closed that was not opened.
    BracketTooMany,
    /// A function got another count of numbers than it takes.
    NumberCount,
    /// More than [`MAX_DEPTH`] brackets, signs or powers are inside each other.
    TooDeep,
    /// The text is longer than [`MAX_TEXT_BYTES`].
    TooLong,
    DivisionByZero,
    /// The root of a negative number, and what else has no result.
    NoResult,
    /// Beyond what the calculator counts up to.
    TooLarge,
    /// So near to zero that the calculator has no number for it.
    TooSmall,
    /// An angle so large that its digits do not say where on the circle it is.
    AngleTooLarge,
}

impl Problem {
    /// What stands in the place of the result. It is marked for translation:
    /// whoever shows it hands it to `duffos_lang::tr`.
    pub fn text(self) -> &'static str {
        match self {
            Problem::Empty => t!("Nothing to calculate"),
            Problem::UnknownSign => t!("Unknown sign"),
            Problem::UnknownName => t!("Unknown word"),
            Problem::BadNumber => t!("This is not a number"),
            Problem::NumberMissing => t!("A number is missing"),
            Problem::OperatorMissing => t!("An operator is missing"),
            Problem::BracketMissing => t!("A bracket is missing"),
            Problem::BracketTooMany => t!("One bracket too many"),
            Problem::NumberCount => t!("Wrong number of values"),
            Problem::TooDeep => t!("Too many brackets"),
            Problem::TooLong => t!("Too long"),
            Problem::DivisionByZero => t!("Division by zero"),
            Problem::NoResult => t!("No result"),
            Problem::TooLarge => t!("The result is too large"),
            Problem::TooSmall => t!("The result is too small"),
            Problem::AngleTooLarge => t!("The angle is too large"),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}
