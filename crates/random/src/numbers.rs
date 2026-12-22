//! The pool and the generator together: when the generator gets a seed.

use crate::generator::Generator;
use crate::pool::{Pool, SEED_BYTES, Source};
use crate::timing::{STAMPS_PER_BIT, Timing};

/// After so many bytes the generator goes on from a new seed.
pub const RENEW_AFTER_BYTES: u64 = 1024 * 1024;
/// After so long it does, in milliseconds.
pub const RENEW_AFTER_MS: u64 = 5 * 60 * 1000;

/// So many time stamps go into the pool in one piece.
const STAMPS_AT_ONCE: usize = 64;

/// What happens in a computer by itself, at moments that tell something. The
/// stamps of each kind are looked at by themselves: a clock that ticks evenly
/// and a mouse that moves evenly look like nothing regular when they are mixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The clock of the system has made a step.
    Tick,
    /// A key was pressed, or the mouse was moved.
    Input,
    /// A frame came from the network.
    Frame,
}

impl Event {
    /// All of them, each at the place that its number says.
    pub const ALL: [Event; 3] = [Event::Tick, Event::Input, Event::Frame];
}

/// What the generator was started from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seeded {
    /// Nothing yet.
    Never,
    /// What there was when somebody could not wait.
    Early,
    /// A pool that was ready.
    Ready,
}

/// The one source of random numbers of a system.
///
/// It always answers, because the kernel cannot wait for the number of its
/// first port. Whoever needs a number that nobody can guess asks
/// [`Numbers::is_ready`] first.
///
/// A new seed is only taken from a pool that is ready: whoever has found out
/// the state of the generator could follow it through seeds of little worth,
/// trying the few possibilities each time, but not through one of 256 bits. A
/// pool that is not ready goes on collecting until it is, however long ago the
/// last seed was. The one exception is the first number, if it is asked for
/// before the pool is ready.
pub struct Numbers {
    pool: Pool,
    /// What the moments of each kind of [`Event`] looked like so far.
    events: [Timing; Event::ALL.len()],
    /// Stamps that told something since the last whole bit.
    telling: u32,
    generator: Generator,
    seeded: Seeded,
    /// Something is in the pool that the next number is to be made from.
    renew: bool,
    /// Bytes handed out since the last seed.
    given: u64,
    /// When the last seed was taken, in milliseconds.
    seeded_ms: u64,
}

impl Default for Numbers {
    fn default() -> Self {
        Self::new()
    }
}

impl Numbers {
    pub const fn new() -> Self {
        Self {
            pool: Pool::new(),
            events: [const { Timing::new() }; Event::ALL.len()],
            telling: 0,
            generator: Generator::new([0; SEED_BYTES]),
            seeded: Seeded::Never,
            renew: false,
            given: 0,
            seeded_ms: 0,
        }
    }

    /// Stirs something in; see [`Pool::add`].
    pub fn add(&mut self, source: Source, bytes: &[u8], bits: u32) {
        self.pool.add(source, bytes, bits);
    }

    /// Has the generator go on from a new seed as soon as the pool is ready,
    /// however long ago the last one was. For what comes late and is worth
    /// much, such as the seed of the last run, which is read when there is a
    /// volume: what is handed out from now on is to depend on it.
    pub fn renew(&mut self) {
        self.renew = true;
    }

    /// Stirs in the moments at which `event` happened, counted with what
    /// [`Timing`] says about them.
    pub fn add_stamps(&mut self, event: Event, stamps: &[u64]) {
        // The place of an event in the list is its number.
        look_at(&mut self.pool, &mut self.telling, &mut self.events[event as usize], stamps);
    }

    /// Stirs in the moments at which something answered that was asked over
    /// and over, with nothing in between. Each row is looked at by itself: the
    /// pause between two of them would look like something that happened. So
    /// the longer a row, the more it is worth.
    pub fn add_row(&mut self, stamps: &[u64]) {
        look_at(&mut self.pool, &mut self.telling, &mut Timing::new(), stamps);
    }

    /// Whether nobody can guess what [`Numbers::fill`] gives. Once that is so
    /// it stays so.
    pub fn is_ready(&self) -> bool {
        self.seeded == Seeded::Ready || self.pool.is_ready()
    }

    /// Whether it is time for a new seed. If a source is there that can be
    /// asked at any moment, this is the moment to ask it.
    pub fn wants_a_seed(&self, now_ms: u64) -> bool {
        self.seeded != Seeded::Ready
            || self.renew
            || self.given >= RENEW_AFTER_BYTES
            || now_ms.saturating_sub(self.seeded_ms) >= RENEW_AFTER_MS
    }

    /// Fills `out` with random numbers. `now_ms` is the time, in milliseconds
    /// since any moment that stays the same.
    pub fn fill(&mut self, out: &mut [u8], now_ms: u64) {
        if self.pool.is_ready() && self.wants_a_seed(now_ms) {
            self.seed(Seeded::Ready, now_ms);
        } else if self.seeded == Seeded::Never {
            self.seed(Seeded::Early, now_ms);
        }
        self.generator.fill(out);
        self.given = self.given.saturating_add(out.len() as u64);
    }

    fn seed(&mut self, seeded: Seeded, now_ms: u64) {
        let seed = self.pool.draw();
        self.generator.reseed(&seed);
        self.seeded = seeded;
        self.renew = false;
        self.given = 0;
        self.seeded_ms = now_ms;
    }

    /// A random number.
    pub fn number(&mut self, now_ms: u64) -> u64 {
        let mut bytes = [0; 8];
        self.fill(&mut bytes, now_ms);
        u64::from_le_bytes(bytes)
    }

    /// A random number below `limit`, each as likely as the others; zero if
    /// there is none below it.
    pub fn below(&mut self, limit: u64, now_ms: u64) -> u64 {
        loop {
            if let Some(number) = fold(self.number(now_ms), limit) {
                return number;
            }
        }
    }
}

/// Stirs time stamps into the pool, counted with what `timing` says about them.
/// `telling` is how many told something and did not make up a whole bit yet.
fn look_at(pool: &mut Pool, telling: &mut u32, timing: &mut Timing, stamps: &[u64]) {
    for piece in stamps.chunks(STAMPS_AT_ONCE) {
        let mut bytes = [0; 8 * STAMPS_AT_ONCE];
        for (room, stamp) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(piece) {
            *room = stamp.to_le_bytes();
            *telling += timing.look(*stamp) as u32;
        }
        pool.add(Source::Timing, &bytes[..8 * piece.len()], *telling / STAMPS_PER_BIT);
        *telling %= STAMPS_PER_BIT;
    }
}

/// Brings a random number below `limit`. `None` for the few that would make
/// the lower ones more likely: 2^64 is not a multiple of every limit, and what
/// is left over is not used. Less than half of all numbers are left over,
/// whatever the limit.
fn fold(number: u64, limit: u64) -> Option<u64> {
    if limit == 0 {
        return Some(0);
    }
    // 2^64 modulo the limit, without a number that has no room.
    let left_over = limit.wrapping_neg() % limit;
    (number >= left_over).then(|| number % limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::READY_BITS;
    use crate::timing::tests::uneven_time;

    fn collected(bits: u32) -> Numbers {
        let mut numbers = Numbers::new();
        numbers.add(Source::Timing, &[1, 2, 3, 4, 5, 6, 7, 8].repeat(8), bits);
        numbers
    }

    fn some(numbers: &mut Numbers, now_ms: u64) -> [u8; 32] {
        let mut out = [0; 32];
        numbers.fill(&mut out, now_ms);
        out
    }

    #[test]
    fn it_answers_before_it_is_ready_and_says_that_it_is_not() {
        let mut numbers = collected(100);
        assert!(!numbers.is_ready());
        let (first, second) = (some(&mut numbers, 0), some(&mut numbers, 0));
        assert_ne!(first, second);
        assert!(!numbers.is_ready());
        assert_eq!(numbers.seeded, Seeded::Early);
        // What was collected until the first answer may have been found out by
        // it: 156 bits more would have been enough before, and are not now.
        numbers.add(Source::Timing, &[9; 64], 200);
        assert!(!numbers.is_ready());
        some(&mut numbers, 0);
        // The answers in between have not taken what was collected since.
        assert_eq!(numbers.pool.bits(), 200);
        numbers.add(Source::Timing, &[9; 64], 56);
        assert!(numbers.is_ready());
        some(&mut numbers, 0);
        assert_eq!(numbers.seeded, Seeded::Ready);
        assert!(numbers.is_ready());
    }

    #[test]
    fn once_it_is_ready_it_stays_ready() {
        let mut numbers = collected(256);
        assert!(numbers.is_ready());
        for _ in 0..3 {
            some(&mut numbers, 0);
            assert!(numbers.is_ready());
        }
    }

    #[test]
    fn a_new_seed_is_wanted_after_a_time_and_after_an_amount() {
        let mut numbers = collected(256);
        assert!(numbers.wants_a_seed(1000));
        some(&mut numbers, 1000);
        assert!(!numbers.wants_a_seed(1000));
        assert!(!numbers.wants_a_seed(1000 + RENEW_AFTER_MS - 1));
        assert!(numbers.wants_a_seed(1000 + RENEW_AFTER_MS));
        // A clock that goes back is no reason.
        assert!(!numbers.wants_a_seed(0));
        let mut large = vec![0; RENEW_AFTER_BYTES as usize - 32];
        numbers.fill(&mut large, 1000);
        assert!(numbers.wants_a_seed(1000));
    }

    #[test]
    fn a_new_seed_is_only_taken_from_a_pool_that_is_ready() {
        let mut numbers = collected(256);
        some(&mut numbers, 0);
        let later = 3 * RENEW_AFTER_MS;
        numbers.add(Source::Timing, &[3; 64], 255);
        some(&mut numbers, later);
        assert_eq!(numbers.pool.bits(), 255);
        assert!(numbers.wants_a_seed(later));
        numbers.add(Source::Timing, &[4; 64], 1);
        some(&mut numbers, later);
        assert_eq!(numbers.pool.bits(), 0);
        assert!(!numbers.wants_a_seed(later));
    }

    #[test]
    fn two_that_collected_something_else_answer_something_else() {
        let (mut one, mut other) = (collected(256), collected(256));
        assert_eq!(some(&mut one, 0), some(&mut other, 0));
        one.add(Source::Machine, b"one", 0);
        // It is in the pool, and counts from the next seed on.
        assert_eq!(some(&mut one, 0), some(&mut other, 0));
        for numbers in [&mut one, &mut other] {
            numbers.add(Source::Processor, &[6; 64], 256);
        }
        assert_ne!(some(&mut one, RENEW_AFTER_MS), some(&mut other, RENEW_AFTER_MS));
    }

    #[test]
    fn what_comes_late_counts_for_the_next_number() {
        // The order in which the kernel does it: a number for the next start,
        // then the seed of the last run. Both were ready before.
        let next = |old: &[u8; 32], renew: bool| {
            let mut numbers = collected(256);
            some(&mut numbers, 100);
            numbers.add(Source::SeedFile, old, 256);
            if renew {
                numbers.renew();
                assert!(numbers.wants_a_seed(100));
            }
            let next = some(&mut numbers, 100);
            assert!(!numbers.wants_a_seed(100));
            next
        };
        assert_eq!(next(&[1; 32], false), next(&[2; 32], false));
        assert_ne!(next(&[1; 32], true), next(&[2; 32], true));

        // A pool that is not ready is not used for it, but once it is.
        let mut numbers = collected(256);
        some(&mut numbers, 100);
        numbers.add(Source::SeedFile, &[1; 32], 0);
        numbers.renew();
        some(&mut numbers, 100);
        assert!(numbers.wants_a_seed(100));
        numbers.add(Source::Timing, &[1; 64], 256);
        some(&mut numbers, 100);
        assert!(!numbers.wants_a_seed(100));
    }

    /// Stamps with nothing regular about them, `count` of them.
    fn uneven_stamps(count: u64) -> Vec<u64> {
        let mut stamp = 1_000_000;
        (0..count)
            .map(|index| {
                stamp += uneven_time(index);
                stamp
            })
            .collect()
    }

    #[test]
    fn time_stamps_make_it_ready_if_they_tell_something() {
        let stamps = uneven_stamps(1400);
        let mut numbers = Numbers::new();
        numbers.add_stamps(Event::Input, &stamps[..1024]);
        assert!(!numbers.is_ready());
        assert!(numbers.pool.bits() > 200, "{}", numbers.pool.bits());
        // In whatever pieces they come, they are worth the same.
        let mut in_pieces = Numbers::new();
        for piece in stamps[..1024].chunks(7) {
            in_pieces.add_stamps(Event::Input, piece);
        }
        assert_eq!(in_pieces.pool.bits(), numbers.pool.bits());
        numbers.add_stamps(Event::Input, &stamps[1024..]);
        assert!(numbers.is_ready());

        let mut even = Numbers::new();
        even.add_stamps(Event::Tick, &(1..10_000).map(|index| index * 2_000).collect::<Vec<u64>>());
        even.add_stamps(Event::Tick, &[]);
        assert_eq!(even.pool.bits(), 0);
    }

    #[test]
    fn events_that_are_regular_by_themselves_are_worth_nothing_together() {
        // A clock, the mouse and the network, each perfectly even, and in
        // between rows of a board that answers evenly: no machine is further
        // from random than one like this, and nothing about it may count.
        let mut numbers = Numbers::new();
        let mut all_together = Timing::new();
        let mut telling = 0;
        for step in 1..5_000u64 {
            let now = step * 1_000_000;
            for (event, late) in [(Event::Tick, 0), (Event::Input, 300), (Event::Frame, 7_000)] {
                numbers.add_stamps(event, &[now + late]);
                telling += all_together.look(now + late * (step % 7)) as u32;
            }
            let row: Vec<u64> = (0..64).map(|index| now + 20_000 + index * 230).collect();
            numbers.add_row(&row);
        }
        assert_eq!(numbers.pool.bits(), 0);
        // Looked at as one row, they would have been taken for uneven.
        assert!(telling / STAMPS_PER_BIT > READY_BITS, "{telling}");
    }

    #[test]
    fn a_row_is_looked_at_by_itself() {
        // A board that answers in a pattern, and pauses of any length between
        // the rows. However many there are, they tell nothing.
        let mut stamp = 1_000_000;
        let mut numbers = Numbers::new();
        for row in 0..256 {
            stamp += uneven_time(row) * 50;
            let stamps: Vec<u64> = (0..256)
                .map(|index| {
                    stamp += [3_000, 3_090, 3_010][index % 3];
                    stamp
                })
                .collect();
            numbers.add_row(&stamps);
        }
        assert_eq!(numbers.pool.bits(), 0);

        // One that does not is worth a bit for four stamps, but for the first.
        let mut numbers = Numbers::new();
        for row in uneven_stamps(1024).chunks(256) {
            numbers.add_row(row);
        }
        assert!((200..=224).contains(&numbers.pool.bits()), "{}", numbers.pool.bits());
    }

    #[test]
    fn every_event_has_its_place() {
        for (index, event) in Event::ALL.into_iter().enumerate() {
            assert_eq!(event as usize, index);
        }
    }

    #[test]
    fn numbers_below_a_limit_are_as_likely_as_each_other() {
        assert_eq!(fold(77, 0), Some(0));
        assert_eq!(fold(u64::MAX, 1), Some(0));
        // 2^64 is a multiple of a power of two: every number is used.
        assert_eq!(fold(0, 8), Some(0));
        assert_eq!(fold(u64::MAX, 1 << 63), Some((1 << 63) - 1));
        // 2^64 = 6 * 3074457345618258602 + 4: four numbers are left over.
        assert_eq!((fold(0, 6), fold(3, 6), fold(4, 6), fold(5, 6)), (None, None, Some(4), Some(5)));
        assert_eq!(fold(u64::MAX, 6), Some(3));
        // Just above the half, close to half of all are left over.
        let limit = (1 << 63) + 1;
        assert_eq!(fold(limit - 3, limit), None);
        assert_eq!(fold(limit - 2, limit), Some(limit - 2));
        assert_eq!(fold(limit, limit), Some(0));

        let mut numbers = collected(256);
        let mut seen = [0u32; 6];
        for _ in 0..6000 {
            seen[numbers.below(6, 0) as usize] += 1;
        }
        assert!(seen.iter().all(|count| (850..1150).contains(count)), "{seen:?}");
    }
}
