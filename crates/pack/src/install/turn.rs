//! Whose turn it is to install.
//!
//! Two programs install packages, the Installer and the one that updates, and the
//! folders they work in are there once ([`super::WORK`]). A program that finds an
//! unfinished installation at its start undoes it ([`super::recover`]), which must not
//! happen to one that another program is in the middle of. So whoever installs has the
//! turn: a file with the number of the program, there for as long as it is at it.
//!
//! A program that ended without giving its turn back does not keep it: whether the
//! number is that of a program that still runs is asked every time. At the start of the
//! system nobody has it ([`super::tidy`]), for the numbers begin anew then.

use alloc::format;
use alloc::string::ToString;

use super::{Failure, System, WORK, ensure_folder, remove_tree};

/// The file with the number of the program whose turn it is.
pub(super) const TURN: &str = "/System/Installer/at work.txt";
/// What the name of that file begins with, and of those that are to become it.
const NAME: &str = "at work";

/// Whether another program than `own` is installing something. `runs` says whether there
/// is a program with a number.
pub fn is_at_work(system: &mut impl System, own: u32, runs: impl Fn(u32) -> bool) -> Result<bool, Failure> {
    if system.find(TURN)? != Some(false) {
        return Ok(false);
    }
    let bytes = system.read(TURN)?;
    let number = core::str::from_utf8(&bytes).ok().and_then(|text| text.trim().parse().ok());
    Ok(number.is_some_and(|number| number != own && runs(number)))
}

/// Takes the turn for the program with the number `own`. `false` if another one has it.
pub fn take_turn(system: &mut impl System, own: u32, runs: impl Fn(u32) -> bool) -> Result<bool, Failure> {
    ensure_folder(system, WORK)?;
    if is_at_work(system, own, runs)? {
        return Ok(false);
    }
    // What is there belongs to a program that has ended.
    remove_tree(system, TURN, 0)?;
    // The file gets its name when the number is in it, and only one can get it: whoever
    // reads it finds a whole number, and two at once do not both have the turn.
    let beside = format!("{WORK}/{NAME} {own}.txt");
    system.write(&beside, own.to_string().as_bytes(), false)?;
    let Err(why) = system.rename(&beside, TURN) else { return Ok(true) };
    system.remove(&beside)?;
    if system.find(TURN)?.is_some() { Ok(false) } else { Err(why) }
}

/// Gives the turn back.
pub fn give_turn_back(system: &mut impl System) -> Result<(), Failure> {
    remove_tree(system, TURN, 0)
}

/// Nobody has the turn, and nobody is about to take it.
pub(super) fn forget(system: &mut impl System) -> Result<(), Failure> {
    if system.find(WORK)? != Some(true) {
        return Ok(());
    }
    for entry in system.list(WORK)? {
        if entry.name.starts_with(NAME) {
            remove_tree(system, &format!("{WORK}/{}", entry.name), 0)?;
        }
    }
    Ok(())
}
