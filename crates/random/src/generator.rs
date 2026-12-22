//! The generator: any amount of random numbers from one seed.

use chacha20::ChaCha20Rng;
use chacha20::rand_core::{Rng, SeedableRng};
use duffos_pack::Sha256;

use crate::pool::Seed;

/// Makes random numbers from a seed: the cipher ChaCha20 (RFC 8439) with the
/// seed for its key, run on nothing but its counter.
///
/// Every answer begins with a new key for the next one, which is kept and not
/// handed out ("fast key erasure"). So whoever gets to read the memory of the
/// kernel one day finds the key of what will come next, and nothing in here
/// that leads back to a number that was handed out before. (What the functions
/// leave on a stack is only gone once others have used the same place.)
pub struct Generator {
    key: Seed,
}

impl Generator {
    pub const fn new(seed: Seed) -> Self {
        Self { key: seed }
    }

    /// Goes on from a new seed. What the generator had stays in: a seed that
    /// somebody has guessed makes it no worse than it was.
    pub fn reseed(&mut self, seed: &Seed) {
        let mut sum = Sha256::new();
        sum.update(&self.key);
        sum.update(seed);
        self.key = sum.finish();
    }

    /// Fills `out` with random numbers.
    pub fn fill(&mut self, out: &mut [u8]) {
        let mut row = ChaCha20Rng::from_seed(self.key);
        row.fill_bytes(&mut self.key);
        row.fill_bytes(out);
        // `row` wipes itself from memory when it goes.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let hex: Vec<u8> = hex.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect();
        hex.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
    }

    /// The key streams of RFC 8439, appendix A.1, test vectors 1 and 2 (the
    /// key of zeros, blocks 0 and 1) and 3 (the key that ends in 1, block 1).
    const ZERO_KEY_BLOCK_0: &str = "76b8e0ada0f13d90405d6ae55386bd28bdd219b8a08ded1aa836efcc8b770dc7
        da41597c5157488d7724e03fb8d84a376a43b8f41518a11cc387b669b2ee6586";
    const ZERO_KEY_BLOCK_1: &str = "9f07e7be5551387a98ba977c732d080dcb0f29a048e3656912c6533e32ee7aed
        29b721769ce64e43d57133b074d839d531ed1f28510afb45ace10a1f4b794d6f";
    const KEY_1_BLOCK_1: &str = "3aeb5224ecf849929b9d828db1ced4dd832025e8018b8160b82284f3c949aa5a
        8eca00bbb4a73bdad192b5c42f73f2fd4e273644c8b36125a64addeb006c13a0";

    #[test]
    fn it_gives_the_key_stream_of_the_standard() {
        // The first 32 bytes are the next key; what follows is handed out.
        let mut generator = Generator::new([0; 32]);
        let mut out = [0; 96];
        generator.fill(&mut out);
        let (block_0, block_1) = (bytes(ZERO_KEY_BLOCK_0), bytes(ZERO_KEY_BLOCK_1));
        assert_eq!(out[..32], block_0[32..]);
        assert_eq!(out[32..], block_1[..]);
        assert_eq!(generator.key[..], block_0[..32]);

        let mut key = [0; 32];
        key[31] = 1;
        let mut out = [0; 96];
        Generator::new(key).fill(&mut out);
        assert_eq!(out[32..], bytes(KEY_1_BLOCK_1)[..]);
    }

    #[test]
    fn what_was_handed_out_does_not_come_again() {
        let mut generator = Generator::new([5; 32]);
        let mut answers = Vec::new();
        for _ in 0..100 {
            let mut out = [0; 32];
            generator.fill(&mut out);
            // Nor is the key among it that the next answer is made with.
            assert_ne!(out, generator.key);
            assert!(!answers.contains(&out));
            answers.push(out);
        }
    }

    #[test]
    fn an_answer_of_nothing_makes_a_new_key_as_well() {
        let mut generator = Generator::new([5; 32]);
        generator.fill(&mut []);
        assert_ne!(generator.key, [5; 32]);
    }

    #[test]
    fn a_new_seed_changes_everything_and_forgets_nothing() {
        let next = |start: Seed, seed: &Seed| {
            let mut generator = Generator::new(start);
            generator.reseed(seed);
            let mut out = [0; 16];
            generator.fill(&mut out);
            out
        };
        let one = next([1; 32], &[7; 32]);
        assert_ne!(one, next([1; 32], &[8; 32]));
        // The same seed for two generators does not make them the same one.
        assert_ne!(one, next([2; 32], &[7; 32]));
        assert_eq!(one, next([1; 32], &[7; 32]));
    }

    #[test]
    fn long_answers_have_as_many_ones_as_zeros() {
        // No proof of anything; it would show an answer that is not filled.
        let mut out = vec![0u8; 1 << 16];
        Generator::new([9; 32]).fill(&mut out);
        let ones: u32 = out.iter().map(|byte| byte.count_ones()).sum();
        let half = (out.len() * 4) as u32;
        assert!(ones.abs_diff(half) < 2_000, "{ones} of {}", half * 2);
        assert!(out.chunks(32).all(|piece| piece.iter().any(|byte| *byte != 0)));
    }
}
