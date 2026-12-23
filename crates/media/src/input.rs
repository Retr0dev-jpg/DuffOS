//! The bytes of a file, of which a piece is in memory.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::{Bytes, MediaError, grow};

/// So many bytes are fetched in one go.
pub const PIECE: usize = 64 * 1024;
/// So many are looked at by whoever goes on by a little each time and searches. If it were
/// all of a piece, every step would fetch the few bytes that are missing at its end.
pub const WINDOW: usize = PIECE / 2;

pub struct Input {
    bytes: Box<dyn Bytes>,
    size: u64,
    /// The piece that is in memory, and where it begins in the file.
    held: Vec<u8>,
    from: u64,
}

impl Input {
    pub fn new(bytes: Box<dyn Bytes>) -> Self {
        let size = bytes.size();
        Self { bytes, size, held: Vec::new(), from: 0 }
    }

    /// How long the file is. This becomes less if it turns out to be shorter than it was
    /// said to be.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The bytes from `at` on: `count` of them, or fewer where the file ends.
    ///
    /// Whoever goes through a file from its front to its back asks for the next bytes
    /// again and again; it is fetched in large pieces all the same. The piece grows if
    /// more than [`PIECE`] is asked for.
    pub fn look(&mut self, at: u64, count: usize) -> Result<&[u8], MediaError> {
        let there = self.held_from(at).len();
        if there < count && at.saturating_add(there as u64) < self.size {
            self.fetch(at, count)?;
        }
        let held = self.held_from(at);
        Ok(&held[..held.len().min(count)])
    }

    /// What is in memory of the bytes from `at` on.
    fn held_from(&self, at: u64) -> &[u8] {
        let skipped = at.checked_sub(self.from).and_then(|skipped| usize::try_from(skipped).ok());
        skipped.and_then(|skipped| self.held.get(skipped..)).unwrap_or_default()
    }

    fn fetch(&mut self, at: u64, count: usize) -> Result<(), MediaError> {
        // What is there already goes to the front.
        let kept = self.held_from(at).len();
        let len = self.held.len();
        self.held.copy_within(len - kept.., 0);
        self.held.truncate(kept);
        self.from = at;

        let rest = usize::try_from(self.size - at).unwrap_or(usize::MAX);
        let wanted = count.max(PIECE).min(rest);
        grow(&mut self.held, wanted - kept, 0)?;
        let mut there = kept;
        // A device that hands out little at a time is asked again until there is enough,
        // but no longer.
        while there < count.min(wanted) {
            let buffer = &mut self.held[there..];
            match self.bytes.read_at(at + there as u64, buffer) {
                Ok(0) => {
                    self.size = at + there as u64;
                    break;
                }
                Ok(read) => there += read.min(buffer.len()),
                Err(stop) => {
                    self.held.truncate(there);
                    return Err(stop.into());
                }
            }
        }
        self.held.truncate(there);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::Stop;

    /// A device that is slow, counts, and does not have all it says.
    struct Slow {
        claims: u64,
        has: u64,
        at_once: usize,
        times: Arc<AtomicUsize>,
    }

    impl Bytes for Slow {
        fn size(&self) -> u64 {
            self.claims
        }

        fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
            self.times.fetch_add(1, Ordering::Relaxed);
            let count = buffer.len().min(self.at_once).min(self.has.saturating_sub(at) as usize);
            for (index, byte) in buffer[..count].iter_mut().enumerate() {
                *byte = of(at + index as u64);
            }
            Ok(count)
        }
    }

    fn of(at: u64) -> u8 {
        (at * 7 + at / 251) as u8
    }

    fn check(input: &mut Input, at: u64, count: usize, there: usize) {
        let bytes = input.look(at, count).unwrap();
        assert_eq!(bytes.len(), there, "{at}, {count}");
        assert!(bytes.iter().enumerate().all(|(index, &byte)| byte == of(at + index as u64)), "{at}, {count}");
    }

    #[test]
    fn every_place_can_be_looked_at() {
        let times = Arc::new(AtomicUsize::new(0));
        let slow = |at_once, claims| Input::new(Box::new(Slow { claims, has: 300_000, at_once, times: times.clone() }));
        for at_once in [1000, usize::MAX] {
            let mut input = slow(at_once, 300_000);
            check(&mut input, 0, 10, 10);
            check(&mut input, 5, 70_000, 70_000);
            check(&mut input, 70_000, 100, 100);
            check(&mut input, 69_000, 3000, 3000);
            check(&mut input, 3, 5, 5);
            check(&mut input, 299_990, 100, 10);
            check(&mut input, 300_000, 1, 0);
            check(&mut input, u64::MAX, 1, 0);
        }

        // Going through a file takes as many requests as it has pieces.
        times.store(0, Ordering::Relaxed);
        let mut input = slow(usize::MAX, 300_000);
        for at in (0..300_000).step_by(100) {
            check(&mut input, at, 100, 100);
        }
        assert_eq!(times.swap(0, Ordering::Relaxed), 5);
        // And so does searching it from one place to the next.
        for at in (0..300_000).step_by(100) {
            check(&mut input, at, WINDOW, WINDOW.min(300_000 - at as usize));
        }
        assert!(times.load(Ordering::Relaxed) <= 10);
    }

    #[test]
    fn a_file_may_be_shorter_than_it_says() {
        let mut input = Input::new(Box::new(Slow { claims: u64::MAX, has: 1000, at_once: 7, times: Arc::default() }));
        check(&mut input, 990, 100, 10);
        assert_eq!(input.size(), 1000);
        check(&mut input, 0, 100, 100);
        check(&mut input, u64::MAX - 1, 100, 0);
    }
}
