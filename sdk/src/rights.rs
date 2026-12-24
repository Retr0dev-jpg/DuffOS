//! What a program of the system may do that concerns more than its user.

use duffos_abi::Error;
use duffos_lang::Say;

/// Asks whether the program may change what belongs to everybody who uses this
/// computer: the programs that are installed, say, or whose packages are trusted.
/// `reason` says what it is about to do, for the one who is asked, as in "Install
/// Clock 1.0.0". The error is [`Error::Cancelled`] if they would rather not.
///
/// A program asks here before it begins, and not when the first change is refused.
/// Today the answer is yes without a question, for this computer has no users and
/// whoever sits in front of it is its administrator.
pub fn as_administrator(_reason: &dyn Say) -> Result<(), Error> {
    Ok(())
}
