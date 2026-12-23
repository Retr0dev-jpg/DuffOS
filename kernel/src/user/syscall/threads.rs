//! Calls 144 to 159: the threads of a program, and how they wait for each other.

use duffos_abi::{Error, call};

use super::Outcome;
use crate::user::access::unused;
use crate::user::{Thread, futex, thread as threads};

pub(super) fn call(thread: &Thread, number: u64, a: [u64; 6]) -> Outcome {
    // Whatever a call does not look at is zero.
    let only = |count: usize| unused(&a[count..]);
    let result = match number {
        call::THREAD_START => only(2).and_then(|()| threads::start(thread, a[0], a[1])),
        call::THREAD_EXIT => match only(1).and_then(|()| u32::try_from(a[0]).map_err(|_| Error::BadArgument)) {
            Ok(value) => return Outcome::Leave(value),
            Err(error) => Err(error),
        },
        call::THREAD_JOIN => only(2).and_then(|()| threads::join(thread, a[0], a[1])),
        call::THREAD_DETACH => only(1).and_then(|()| threads::detach(thread, a[0])),
        call::THREAD_BASE => only(1).and_then(|()| threads::set_base(a[0])),
        call::THREAD_LEVEL => only(2).and_then(|()| threads::set_level(thread, a[0], a[1])),
        call::FUTEX_WAIT => only(3).and_then(|()| futex::wait(&thread.process, a[0], a[1], a[2])),
        call::FUTEX_WAKE => only(2).and_then(|()| futex::wake(&thread.process, a[0], a[1])),
        _ => Err(Error::BadCall),
    };
    result.into()
}
