//! Random numbers that nobody can guess.

use duffos_abi::{Error, call, random::MAX_BYTES};

use crate::sys;

/// Fills `out` with random numbers: good enough for a key, or for a name that
/// must not be found out.
///
/// Soon after the start of the system this can take a moment, on a computer
/// without a generator of its own. If there still is not enough after three
/// seconds to make them from, the answer is [`Error::TimedOut`], and what is
/// in `out` is not to be used. That is to be told to the user, not to be
/// passed over with numbers from somewhere else.
pub fn fill(out: &mut [u8]) -> Result<(), Error> {
    for piece in out.chunks_mut(MAX_BYTES) {
        let (address, length) = sys::span_mut(piece);
        // SAFETY: the kernel writes `length` bytes to the address, which are
        // those of the piece.
        unsafe { sys::ask(call::RANDOM, [address, length, 0, 0, 0, 0]) }?;
    }
    Ok(())
}
