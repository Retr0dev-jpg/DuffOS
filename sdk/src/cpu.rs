//! What the processor has beyond what every 64-bit one has, for a program that
//! wants to use it.
//!
//! A program is built for every processor, so the compiler uses only the
//! instructions that all of them have. A function that would gain from more is
//! written for them with `#[target_feature(enable = "...")]`, and called where
//! [`has`] says that they are there; elsewhere a plain one does the same work:
//!
//! ```ignore
//! #[target_feature(enable = "avx2")]
//! fn mix_avx2(waves: &[Wave], into: &mut [f64]) { mix(waves, into) }
//!
//! if cpu::has(Feature::Avx2) {
//!     // SAFETY: the processor has the instructions.
//!     unsafe { mix_avx2(&waves, &mut into) }
//! } else {
//!     mix(&waves, &mut into)
//! }
//! ```
//!
//! For vectors it is not enough that the processor has the instructions: the
//! system has to keep their registers apart for each program. DuffOS keeps all
//! those that are named here, wherever the processor lets it.

use core::arch::asm;
use core::arch::x86_64::__cpuid_count;

/// Something a processor may have or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// Vectors of 128 bits: whole numbers of every size, rounding (`sse4.1`).
    Sse41,
    /// Comparing texts, and the sum CRC-32C (`sse4.2`).
    Sse42,
    /// Counting the bits that are set (`popcnt`).
    Popcnt,
    /// Shifting and picking out bits (`bmi2`).
    Bmi2,
    /// Vectors of 256 bits with floating-point numbers in them (`avx`).
    Avx,
    /// The same with whole numbers in them (`avx2`).
    Avx2,
    /// A product and a sum in one step, rounded once (`fma`).
    Fma,
    /// Vectors of 512 bits (`avx512f`).
    Avx512F,
}

/// The registers behind a feature, by their bits in XCR0, the register in which
/// the system says what it keeps.
mod kept {
    /// Registers of whole numbers, or SSE, which every system for 64 bits keeps.
    pub const ALWAYS: u64 = 0;
    /// SSE and AVX.
    pub const AVX: u64 = 0b110;
    /// Those, and the three parts of AVX-512.
    pub const AVX_512: u64 = 0b1110_0110;
}

/// The registers `cpuid` answers in.
#[derive(Clone, Copy)]
enum Answer {
    Ebx,
    Ecx,
}

impl Feature {
    /// The question for `cpuid`, where the answer is, and what the system has to
    /// keep.
    const fn place(self) -> (u32, Answer, u32, u64) {
        match self {
            Self::Sse41 => (1, Answer::Ecx, 19, kept::ALWAYS),
            Self::Sse42 => (1, Answer::Ecx, 20, kept::ALWAYS),
            Self::Popcnt => (1, Answer::Ecx, 23, kept::ALWAYS),
            Self::Avx => (1, Answer::Ecx, 28, kept::AVX),
            Self::Fma => (1, Answer::Ecx, 12, kept::AVX),
            Self::Avx2 => (7, Answer::Ebx, 5, kept::AVX),
            Self::Bmi2 => (7, Answer::Ebx, 8, kept::ALWAYS),
            Self::Avx512F => (7, Answer::Ebx, 16, kept::AVX_512),
        }
    }

    /// Whether it can be used, by what `cpuid` answers (EAX, EBX and ECX) and by
    /// what the system keeps.
    fn is_in(self, cpuid: impl Fn(u32) -> [u32; 3], kept: u64) -> bool {
        let (question, answer, bit, needed) = self.place();
        // A processor that is asked beyond its last question answers something
        // that means nothing.
        let [last, ..] = cpuid(0);
        if question > last || kept & needed != needed {
            return false;
        }
        let [_, ebx, ecx] = cpuid(question);
        let register = match answer {
            Answer::Ebx => ebx,
            Answer::Ecx => ecx,
        };
        register & 1 << bit != 0
    }
}

/// Whether a program can use this feature here.
///
/// In a virtual machine the question costs the time of some thousand
/// calculations. Whoever needs the answer often asks once and keeps it.
pub fn has(feature: Feature) -> bool {
    feature.is_in(ask, kept())
}

/// Asks the processor.
fn ask(question: u32) -> [u32; 3] {
    let answer = __cpuid_count(question, 0);
    [answer.eax, answer.ebx, answer.ecx]
}

/// The registers the system keeps apart, by their bits in XCR0. None beyond SSE
/// if it has not switched on the instruction that tells.
fn kept() -> u64 {
    let [_, _, features] = ask(1);
    if features & 1 << 27 == 0 {
        return 0;
    }
    let (low, high): (u32, u32);
    // SAFETY: the bit says that the instruction is there for programs. It reads
    // a register and changes nothing else.
    unsafe {
        asm!("xgetbv", in("ecx") 0, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags));
    }
    u64::from(high) << 32 | u64::from(low)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Feature; 8] = [
        Feature::Sse41,
        Feature::Sse42,
        Feature::Popcnt,
        Feature::Bmi2,
        Feature::Avx,
        Feature::Avx2,
        Feature::Fma,
        Feature::Avx512F,
    ];

    /// A processor that has everything.
    fn everything(question: u32) -> [u32; 3] {
        if question == 0 { [7, 0, 0] } else { [0, u32::MAX, u32::MAX] }
    }

    #[test]
    fn a_vector_needs_the_processor_and_the_system() {
        for feature in ALL {
            assert!(feature.is_in(everything, 0b1110_0111), "{feature:?}");
            // The system keeps AVX and not AVX-512.
            assert_eq!(feature.is_in(everything, 0b111), feature != Feature::Avx512F, "{feature:?}");
            // It keeps nothing but SSE, or does not say.
            let whole = matches!(feature, Feature::Sse41 | Feature::Sse42 | Feature::Popcnt | Feature::Bmi2);
            assert_eq!(feature.is_in(everything, 0b011), whole, "{feature:?}");
            assert_eq!(feature.is_in(everything, 0), whole, "{feature:?}");
            // The processor has nothing.
            assert!(!feature.is_in(|question| [if question == 0 { 7 } else { 0 }, 0, 0], u64::MAX), "{feature:?}");
        }
    }

    #[test]
    fn a_processor_is_not_asked_beyond_its_last_question() {
        let old = |question| if question == 0 { [1, 0, 0] } else { [0, u32::MAX, u32::MAX] };
        assert!(Feature::Fma.is_in(old, u64::MAX));
        assert!(!Feature::Avx2.is_in(old, u64::MAX));
        assert!(!Feature::Bmi2.is_in(old, u64::MAX));
    }

    /// The names in the head comments of the features are those of the compiler,
    /// which asks this processor in its own way.
    #[test]
    fn the_answer_is_the_one_of_the_standard_library() {
        extern crate std;
        assert_eq!(has(Feature::Sse41), std::is_x86_feature_detected!("sse4.1"));
        assert_eq!(has(Feature::Sse42), std::is_x86_feature_detected!("sse4.2"));
        assert_eq!(has(Feature::Popcnt), std::is_x86_feature_detected!("popcnt"));
        assert_eq!(has(Feature::Bmi2), std::is_x86_feature_detected!("bmi2"));
        assert_eq!(has(Feature::Avx), std::is_x86_feature_detected!("avx"));
        assert_eq!(has(Feature::Avx2), std::is_x86_feature_detected!("avx2"));
        assert_eq!(has(Feature::Fma), std::is_x86_feature_detected!("fma"));
        assert_eq!(has(Feature::Avx512F), std::is_x86_feature_detected!("avx512f"));
    }
}
