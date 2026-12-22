//! Calls 192 to 207: what the desktop has for programs beyond their one window.
//! So far that is how things are to look; the other calls of the group are
//! given out in `duffos-abi` and not built.

use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
use crate::settings;
use crate::user::Process;
use crate::user::access::record_out;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::APPEARANCE => {
            if let Some(window) = process.window() {
                window.draws_by_theme();
            }
            record_out(process, &settings::appearance(), a[0], a[1])
        }
        _ => Err(Error::BadCall),
    };
    result.into()
}
