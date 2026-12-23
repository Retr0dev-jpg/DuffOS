//! Calls 208 to 223: what is about the start of the computer. For programs of the
//! system only.
//!
//! So far these are the variables of the firmware that say what is started. The
//! rest of the group is given out in `duffos-abi`.

use duffos_abi::{Error, call};
use duffos_boot::variables;
use duffos_lang::shown;

use super::Outcome;
use crate::firmware::{self, Failure};
use crate::user::Process;
use crate::user::access::{bytes_in, copy_out, text_in, unused};

pub(super) fn call(process: &Process, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FIRMWARE_READ => unused(&a[4..]).and_then(|()| read(process, a)),
        call::FIRMWARE_WRITE => unused(&a[4..]).and_then(|()| write(process, a)),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// The error for the program. What the firmware said goes with it, for
/// [`call::ERROR_DETAIL`], in the language of the user.
fn failed(process: &Process, failure: &Failure) -> Error {
    process.set_detail(format_args!("{}", shown(failure)));
    match failure {
        Failure::NotOffered | Failure::Spoiled(_) => Error::NotOffered,
        Failure::NoRoom | Failure::TooLong | Failure::Said { .. } => Error::FirmwareError,
    }
}

fn read(process: &Process, [name, name_len, buffer, buffer_len, ..]: [u64; 6]) -> Result<u64, Error> {
    let name = text_in(process, name, name_len)?;
    if !process.is_system() || !variables::may_read(&name) {
        return Err(Error::NotAllowed);
    }
    let value = firmware::read(&name).map_err(|failure| failed(process, &failure))?.ok_or(Error::NotFound)?;
    if !value.is_empty() && value.len() as u64 <= buffer_len {
        copy_out(process, buffer, &value)?;
    }
    Ok(value.len() as u64)
}

fn write(process: &Process, [name, name_len, data, data_len, ..]: [u64; 6]) -> Result<u64, Error> {
    let name = text_in(process, name, name_len)?;
    if !process.is_system() || !variables::may_write(&name) {
        return Err(Error::NotAllowed);
    }
    let data = bytes_in(process, data, data_len, variables::MAX_BYTES)?;
    if !variables::fits(&name, &data) {
        return Err(Error::BadArgument);
    }
    firmware::write(&name, &data).map_err(|failure| failed(process, &failure))?;
    Ok(0)
}
