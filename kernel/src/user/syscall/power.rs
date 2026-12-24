//! Calls 240 to 255: the batteries, the plug, the temperature and the
//! brightness of the screen. What is asked is answered from what the kernel
//! has read last ([`crate::acpi::devices`]).

use alloc::sync::Arc;

use duffos_abi::{Error, call, power_control};

use super::Outcome;
use crate::acpi::devices;
use crate::arch::cpu;
use crate::user::Process;
use crate::user::access::{record_out, unused};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::POWER_INFO => unused(&a[2..]).and_then(|()| record_out(process, &devices::info(), a[0], a[1])),
        call::BATTERY_INFO => battery(process, a),
        call::POWER_CONTROL => control(process, a),
        _ => Err(Error::BadCall),
    };
    result.into()
}

fn battery(process: &Arc<Process>, a: [u64; 6]) -> Result<u64, Error> {
    unused(&a[3..])?;
    let count = u64::from(devices::info().batteries);
    let number = Some(a[0]).filter(|&number| number < count).ok_or(Error::NotFound)?;
    // The program has chosen the number, and it is a place in a list.
    cpu::speculation_barrier();
    let battery = devices::battery(number as usize).ok_or(Error::NotFound)?;
    record_out(process, &battery, a[1], a[2])
}

fn control(process: &Arc<Process>, a: [u64; 6]) -> Result<u64, Error> {
    let [what, value, ..] = a;
    unused(&a[2..])?;
    if !process.is_system() {
        return Err(Error::NotAllowed);
    }
    let is_given_up: &dyn Fn() -> bool = &|| process.is_killed();
    let without_value = |done: &dyn Fn() -> Result<(), Error>| if value == 0 { done() } else { Err(Error::BadArgument) };
    match what {
        power_control::BRIGHTNESS => {
            let percent = u8::try_from(value).ok().filter(|&percent| percent <= 100).ok_or(Error::BadArgument)?;
            devices::set_brightness(percent, is_given_up)
        }
        power_control::BRIGHTER => without_value(&|| devices::step_brightness(true, is_given_up)),
        power_control::DARKER => without_value(&|| devices::step_brightness(false, is_given_up)),
        power_control::READ_NOW => without_value(&|| devices::read_now(is_given_up)),
        _ => Err(Error::BadArgument),
    }?;
    Ok(0)
}
