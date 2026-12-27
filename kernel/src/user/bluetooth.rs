//! Bluetooth, for the programs of the system: how it stands, which devices there are, and what the
//! user wants done with them. All of it is in [`crate::bluetooth`]; here is who may ask.
//!
//! Which devices are near says who is there, and a number that is to be compared is for the eyes of
//! the user. So no other program is told anything. A paired device works for everybody who uses
//! the computer, and before anybody does: to pair one or to forget it takes an administrator where there are
//! accounts. To have one connected or not that is paired already does not.

use duffos_abi::bluetooth::{CONFIRM, FORGET, PAIR};
use duffos_abi::Error;

use super::Process;
use super::access::{copy_out, records_out};
use crate::{bluetooth, rights};

fn of_the_system(process: &Process) -> Result<(), Error> {
    if process.is_system() { Ok(()) } else { Err(Error::NotAllowed) }
}

pub(super) fn info(process: &Process, address: u64) -> Result<u64, Error> {
    of_the_system(process)?;
    copy_out(process, address, duffos_abi::bytes_of(&bluetooth::info()))?;
    Ok(0)
}

pub(super) fn list(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    of_the_system(process)?;
    records_out(process, &bluetooth::list(), buffer, buffer_len)
}

pub(super) fn control(process: &Process, what: u64, address: u64) -> Result<u64, Error> {
    of_the_system(process)?;
    if matches!(what, PAIR | CONFIRM | FORGET) {
        rights::administrator(process)?;
    }
    bluetooth::ask(what, address)?;
    Ok(0)
}
