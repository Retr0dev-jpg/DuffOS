//! Calls 272 to 287: sound, which is looked after in [`crate::user::sound`].

use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
use crate::user::{Process, sound};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::SOUND_OPEN => sound::open(process, a[0], a[1]),
        call::SOUND_WRITE => sound::write(process, a[0], a[1], a[2], a[3]),
        call::SOUND_CONTROL => sound::control(process, a[0], a[1], a[2]),
        call::SOUND_STATE => sound::state(process, a[0], a[1], a[2]),
        call::SOUND_LIST => sound::list(process, a[0], a[1]),
        call::SOUND_CLOSE => sound::close(process, a[0]),
        _ => Err(Error::BadCall),
    };
    result.into()
}
