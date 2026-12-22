//! The generators of random numbers that a processor can have built in.
//!
//! `RDSEED` hands out what the circuit behind it collects; `RDRAND`, which is
//! older, what a generator makes that starts anew from the same circuit from
//! time to time. Both can come back with nothing, when others have just
//! taken what there was, and are asked again then.

use core::arch::x86_64::{_rdrand64_step, _rdseed64_step};

use super::cpu;

/// How often a generator is asked for one number before it counts as broken.
/// Ten times is what the maker of the processor asks for with `RDRAND`;
/// `RDSEED` can be without a number for longer than that, and nothing is lost
/// by asking on.
const TRIES: usize = 100;
/// Leaf 1 of CPUID, register ECX: the processor has `RDRAND`.
const HAS_RDRAND: u32 = 1 << 30;
/// Leaf 7 of CPUID, register EBX: the processor has `RDSEED`.
const HAS_RDSEED: u32 = 1 << 18;

/// A generator of the processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generator {
    RdSeed,
    RdRand,
}

/// One number of `RDSEED`, if there is one.
#[target_feature(enable = "rdseed")]
fn rdseed(number: &mut u64) -> bool {
    _rdseed64_step(number) == 1
}

/// One number of `RDRAND`, if there is one.
#[target_feature(enable = "rdrand")]
fn rdrand(number: &mut u64) -> bool {
    _rdrand64_step(number) == 1
}

impl Generator {
    /// Both, the better one first.
    pub const ALL: [Generator; 2] = [Generator::RdSeed, Generator::RdRand];

    /// What the instruction is called.
    pub fn name(self) -> &'static str {
        match self {
            Generator::RdSeed => "RDSEED",
            Generator::RdRand => "RDRAND",
        }
    }

    /// Whether this processor has it.
    pub fn is_there(self) -> bool {
        match self {
            Generator::RdSeed => cpu::cpuid(0, 0).eax >= 7 && cpu::cpuid(7, 0).ebx & HAS_RDSEED != 0,
            Generator::RdRand => cpu::cpuid(1, 0).ecx & HAS_RDRAND != 0,
        }
    }

    /// Eight numbers. `None` if the processor does not have the generator, or
    /// if it had no number however often it was asked.
    pub fn numbers(self) -> Option<[u64; 8]> {
        if !self.is_there() {
            return None;
        }
        let step = |number: &mut u64| match self {
            // SAFETY: the processor says that it has the instruction, which
            // is all it needs; it writes one register and the flags.
            Generator::RdSeed => unsafe { rdseed(number) },
            // SAFETY: as above.
            Generator::RdRand => unsafe { rdrand(number) },
        };
        let mut numbers = [0; 8];
        for number in &mut numbers {
            let had_one = (0..TRIES).any(|_| {
                step(number) || {
                    cpu::pause();
                    false
                }
            });
            if !had_one {
                return None;
            }
        }
        Some(numbers)
    }
}
