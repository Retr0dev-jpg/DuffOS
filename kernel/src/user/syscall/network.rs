//! Calls 96 to 111: the two calls of test builds, and the state of the
//! network. What is asked of the network is answered in [`crate::user::net`].

#[cfg(feature = "test-mirror")]
use alloc::string::String;
use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
#[cfg(feature = "test-mirror")]
use crate::user::access::text_in;
#[cfg(feature = "crash-test")]
use crate::user::crash_test;
use crate::user::{Process, net};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        #[cfg(feature = "test-mirror")]
        call::TEST_LINE => test_line(process, a[0], a[1]),
        #[cfg(feature = "crash-test")]
        call::TEST_KERNEL => crash_test::call(process, a[0], a[1], a[2]),
        call::NET_INFO => net::info(process, a[0]),
        call::NET_CONTROL => net::control(process, a[0]),
        call::NET_RESOLVE => net::resolve(process, a[0], a[1], a[2], a[3], a[4]),
        call::NET_PING => net::ping(process, a[0], a[1], a[2], a[3]),
        call::NET_NEIGHBOURS => net::neighbours(process, a[0], a[1]),
        call::NET_SOCKETS => net::all_sockets(process, a[0], a[1]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// Test builds only: a line for the serial port, where the automated tests
/// read what a program shows.
#[cfg(feature = "test-mirror")]
fn test_line(process: &Process, line: u64, line_len: u64) -> Result<u64, Error> {
    let line = text_in(process, line, line_len)?;
    let line: String = line.chars().filter(|character| !character.is_control()).collect();
    crate::drivers::serial::write_line(&line);
    Ok(0)
}
