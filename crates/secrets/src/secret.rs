//! Where secrets lie while something is done with them, and how nothing of them
//! is left behind.

use alloc::boxed::Box;
use core::fmt;
use core::ops::{Deref, DerefMut};

use zeroize::{Zeroize, zeroize_stack};

/// Bytes that nobody may see: a key, or what a key is made of.
///
/// They are wiped from memory when they go. They lie in a box, so that handing
/// them on moves an address, and no copy of them stays behind on the stack.
pub struct Secret<const LENGTH: usize>(Box<[u8; LENGTH]>);

impl<const LENGTH: usize> Secret<LENGTH> {
    /// All zeros, to be filled where they lie.
    pub fn empty() -> Self {
        Self(Box::new([0; LENGTH]))
    }
}

impl<const LENGTH: usize> Drop for Secret<LENGTH> {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl<const LENGTH: usize> Deref for Secret<LENGTH> {
    type Target = [u8; LENGTH];

    fn deref(&self) -> &[u8; LENGTH] {
        &self.0
    }
}

impl<const LENGTH: usize> DerefMut for Secret<LENGTH> {
    fn deref_mut(&mut self) -> &mut [u8; LENGTH] {
        &mut self.0
    }
}

/// Says nothing about them, so that no log and no panic ever shows a key.
impl<const LENGTH: usize> fmt::Debug for Secret<LENGTH> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// How much of the stack is wiped by [`leaving_nothing`]. Argon2 takes most of
/// it, a little less than 11 KiB in an optimised build as well as in one for
/// tests.
const STACK_BYTES: usize = 16 * 1024;

/// Does something with a secret, and wipes what the functions of the outside
/// crates leave on the stack: parts of a password, of a hash, of a key.
pub(crate) fn leaving_nothing<T>(work: impl FnOnce() -> T) -> T {
    /// A function of its own that stays one: only what lies below the stack of
    /// `leaving_nothing` is wiped there.
    #[inline(never)]
    fn apart<T>(work: impl FnOnce() -> T) -> T {
        work()
    }
    let result = apart(work);
    zeroize_stack::<STACK_BYTES>();
    result
}
