//! The pool: collects, and says how much it is worth.

use duffos_pack::Sha256;

/// With this many bits the pool is ready.
pub const READY_BITS: u32 = 256;
/// The length of a seed in bytes.
pub const SEED_BYTES: usize = 32;

/// What a generator starts from.
pub type Seed = [u8; SEED_BYTES];

/// Where something in the pool came from. The pool is told, so that the same
/// bytes from two sources are two things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Source {
    /// The generator that is built into the processor.
    Processor = 1,
    /// The generator the firmware offers.
    Firmware = 2,
    /// The seed that the last run of the system left on the volume.
    SeedFile = 3,
    /// The moments at which something happened.
    Timing = 4,
    /// What tells this computer from others and this moment from others, and
    /// is no secret.
    Machine = 5,
}

/// The sum of several pieces, one behind the other.
fn sum_of(pieces: &[&[u8]]) -> Seed {
    let mut sum = Sha256::new();
    for piece in pieces {
        sum.update(piece);
    }
    sum.finish()
}

/// Collects, and keeps count of how much of it nobody else knows.
///
/// What is in the pool is a sum (SHA-256) of everything that was ever stirred
/// in. From the sum nobody finds the way back to what it is of.
#[derive(Clone)]
pub struct Pool {
    state: Seed,
    bits: u32,
}

impl Default for Pool {
    fn default() -> Self {
        Self::new()
    }
}

impl Pool {
    pub const fn new() -> Self {
        Self {
            state: [0; SEED_BYTES],
            bits: 0,
        }
    }

    /// Stirs `bytes` in. `bits` is how much of them nobody else can know; it
    /// is never taken for more than there are bits in the bytes.
    pub fn add(&mut self, source: Source, bytes: &[u8], bits: u32) {
        let length = bytes.len() as u64;
        self.state = sum_of(&[&self.state, &[source as u8], &length.to_le_bytes(), bytes]);
        let most = u32::try_from(length.saturating_mul(8)).unwrap_or(u32::MAX);
        self.bits = self.bits.saturating_add(bits.min(most)).min(READY_BITS);
    }

    /// How much the pool is worth now, [`READY_BITS`] at most.
    pub fn bits(&self) -> u32 {
        self.bits
    }

    /// Whether nobody can guess what comes out.
    pub fn is_ready(&self) -> bool {
        self.bits >= READY_BITS
    }

    /// Takes a seed out. What the pool was worth goes with it: whoever sees
    /// something that was made from the seed may have found out what was in
    /// the pool until now, if that was little, so the count begins anew. What
    /// was stirred in stays in all the same.
    pub fn draw(&mut self) -> Seed {
        // Two sums of the same state, told apart by what follows it: neither
        // says anything about the other. (What `add` makes a sum of is longer
        // than either.)
        let seed = sum_of(&[&self.state, b"seed"]);
        self.state = sum_of(&[&self.state, b"next"]);
        self.bits = 0;
        seed
    }
}

/// The seed that takes the place of `old` on the volume. `fresh` comes from
/// the generator. Neither can be told from the result, and the result is as
/// hard to guess as the better one of the two: if nothing good was collected
/// yet, what the old seed was worth is handed on.
pub fn next_seed(old: &Seed, fresh: &Seed) -> Seed {
    sum_of(&[b"the seed for the next start", old, fresh])
}

/// Whether numbers that are said to be random are not: one of them is all
/// zeros or all ones, or came twice. Some processors answer like that after
/// they have slept, and say that it is a random number. Out of 64 bits that
/// happens by chance once in more tries than anybody makes.
pub fn repeats(numbers: &[u64]) -> bool {
    numbers.iter().enumerate().any(|(index, number)| *number == 0 || *number == u64::MAX || numbers[..index].contains(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_is_ready_when_enough_was_collected_and_not_before() {
        let mut pool = Pool::new();
        assert!(!pool.is_ready());
        pool.add(Source::Timing, &[7; 64], 255);
        assert!(!pool.is_ready());
        assert_eq!(pool.bits(), 255);
        pool.add(Source::Timing, &[7; 64], 1);
        assert!(pool.is_ready());
        // More is not counted: a seed cannot be better than its length.
        pool.add(Source::Processor, &[9; 64], 256);
        assert_eq!(pool.bits(), READY_BITS);
    }

    #[test]
    fn nothing_is_worth_more_than_its_length_and_what_everybody_knows_is_worth_nothing() {
        let mut pool = Pool::new();
        pool.add(Source::Firmware, &[1, 2, 3], 256);
        assert_eq!(pool.bits(), 24);
        pool.add(Source::Processor, &[], 256);
        assert_eq!(pool.bits(), 24);
        pool.add(Source::Machine, &[0x52, 0x54, 0, 0x12, 0x34, 0x56], 0);
        assert_eq!(pool.bits(), 24);
    }

    #[test]
    fn whatever_is_stirred_in_changes_what_comes_out() {
        let seed_of = |things: &[(Source, &[u8])]| {
            let mut pool = Pool::new();
            for (source, bytes) in things {
                pool.add(*source, bytes, 0);
            }
            pool.draw()
        };
        let seeds = [
            seed_of(&[]),
            seed_of(&[(Source::Machine, b"ab")]),
            seed_of(&[(Source::Machine, b"ba")]),
            // The same bytes from somewhere else, in other pieces, in another
            // order, and none at all.
            seed_of(&[(Source::Timing, b"ab")]),
            seed_of(&[(Source::Machine, b"a"), (Source::Machine, b"b")]),
            seed_of(&[(Source::Machine, b"b"), (Source::Machine, b"a")]),
            seed_of(&[(Source::Machine, b"")]),
        ];
        for (index, seed) in seeds.iter().enumerate() {
            assert!(!seeds[..index].contains(seed), "seed {index}");
        }
        assert_eq!(seed_of(&[(Source::Machine, b"ab")]), seeds[1]);
    }

    #[test]
    fn two_draws_differ_and_the_count_begins_anew() {
        let mut pool = Pool::new();
        pool.add(Source::Processor, &[0xA5; 64], 256);
        let mut other = pool.clone();
        let first = pool.draw();
        assert!(!pool.is_ready());
        assert_eq!(pool.bits(), 0);
        let second = pool.draw();
        assert_ne!(first, second);
        // What was stirred in before the first draw still counts in the
        // second: another pool with the same thing after its draw differs.
        let mut empty = Pool::new();
        empty.draw();
        assert_ne!(empty.draw(), second);
        // A pool gives what was stirred into it, and nothing by itself.
        assert_eq!(other.draw(), first);
        assert_eq!(other.draw(), second);
    }

    #[test]
    fn the_seed_for_the_next_start_depends_on_both() {
        let (old, fresh) = ([1; 32], [2; 32]);
        let next = next_seed(&old, &fresh);
        assert_ne!(next, old);
        assert_ne!(next, fresh);
        assert_ne!(next, next_seed(&fresh, &old));
        assert_ne!(next, next_seed(&old, &[3; 32]));
        assert_ne!(next, next_seed(&[3; 32], &fresh));
    }

    #[test]
    fn a_generator_that_says_the_same_again_is_noticed() {
        assert!(!repeats(&[]));
        assert!(!repeats(&[1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(repeats(&[1, 2, 3, 4, 5, 6, 7, 1]));
        assert!(repeats(&[1, 2, 2, 4]));
        assert!(repeats(&[1, u64::MAX, 3]));
        assert!(repeats(&[1, 2, 0]));
    }
}
