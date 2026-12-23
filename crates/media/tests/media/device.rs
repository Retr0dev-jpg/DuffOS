//! Files whose bytes come from something that counts, fails or lies.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use duffos_media::{Bytes, Stop};

#[derive(Clone, Default)]
pub struct Counters {
    /// The bytes that were fetched so far.
    pub fetched: Arc<AtomicU64>,
    /// How often it was asked for some.
    pub requests: Arc<AtomicU64>,
    /// After so many requests one fails. None does at 0.
    pub fails_after: Arc<AtomicU64>,
    /// Somebody has cut the file off here since it was opened. Nobody has at 0.
    pub cut_at: Arc<AtomicU64>,
}

pub struct Device {
    pub bytes: Vec<u8>,
    /// The length it says it has.
    pub size: u64,
    /// So much it hands out at a time.
    pub at_once: usize,
    pub counters: Counters,
}

impl Device {
    pub fn new(bytes: &[u8]) -> Self {
        Self { size: bytes.len() as u64, bytes: bytes.to_vec(), at_once: usize::MAX, counters: Counters::default() }
    }
}

impl Bytes for Device {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        if self.counters.fails_after.load(Ordering::Relaxed) > 0 && self.counters.fails_after.fetch_sub(1, Ordering::Relaxed) == 1 {
            return Err(Stop);
        }
        self.counters.requests.fetch_add(1, Ordering::Relaxed);
        let left = match self.counters.cut_at.load(Ordering::Relaxed) {
            0 => usize::MAX,
            end => end.saturating_sub(at) as usize,
        };
        let count = buffer.len().min(self.at_once).min(left);
        let read = self.bytes.read_at(at, &mut buffer[..count])?;
        self.counters.fetched.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}
