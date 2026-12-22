//! Random numbers that nobody can guess.
//!
//! A computer does as it is told, so it cannot think of a number. What it can
//! do is to collect small things that nobody outside knows, such as the moment
//! an interrupt came to the last tick of a counter, or what a part of the
//! processor made for the purpose says, and to make numbers from them that
//! show nothing of where they came from. That is what this crate is for; the
//! kernel only brings what is collected (`kernel/src/random.rs`). There is one
//! source of random numbers in the system, and everything takes them from it:
//! the kernel, the network, and the programs with a system call.
//!
//! * [`Pool`] stirs together whatever comes, and keeps count of how much of it
//!   could not have been known. It gives a *seed*: 32 bytes.
//! * [`Timing`] says whether the moment of an event could have been told before.
//! * [`Generator`] makes any amount of random numbers from a seed.
//! * [`Numbers`] is the two together: when the generator gets a seed, and when
//!   the next one.
//!
//! # What is counted, and why
//!
//! Stirring something into the pool never does harm, even if somebody else
//! has chosen it: what was there stays as unknown as it was. The danger is to
//! take the pool for ready too early. So each source is counted with what it
//! is worth and not with its length: the clock and the address of the network
//! adapter tell two computers apart and are no secret, so they are stirred in
//! and counted as nothing.
//!
//! A pool is ready with [`READY_BITS`] bits: whoever wants to guess what comes
//! out then has as many possibilities to try as there are keys of 256 bits.

#![cfg_attr(not(test), no_std)]

mod generator;
mod numbers;
mod pool;
mod timing;

pub use generator::Generator;
pub use numbers::{Event, Numbers, RENEW_AFTER_BYTES, RENEW_AFTER_MS};
pub use pool::{Pool, READY_BITS, SEED_BYTES, Seed, Source, next_seed, repeats};
pub use timing::Timing;
