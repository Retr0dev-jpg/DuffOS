//! What the tests make archives with that no program would make.

use crate::{Bytes, Stop};

/// Numbers that look like chance and are the same every time.
pub(crate) struct Numbers(u64);

impl Numbers {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed * 2 + 1)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub(crate) fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    /// Bytes of which some can be packed and some cannot.
    pub(crate) fn data(&mut self, length: usize) -> Vec<u8> {
        let mut data = Vec::with_capacity(length + 300);
        while data.len() < length {
            let run = 1 + self.below(300);
            match self.below(3) {
                0 => data.extend((0..run).map(|_| self.next() as u8)),
                1 => data.extend(std::iter::repeat_n(self.next() as u8, run)),
                _ => {
                    let from = data.len().saturating_sub(1 + self.below(40_000));
                    data.extend_from_within(from..data.len().min(from + run));
                    data.push(0);
                }
            }
        }
        data.truncate(length);
        data
    }
}

/// Hands out bytes that are in memory, for a function that packs them.
pub(crate) fn from(mut data: &[u8]) -> impl FnMut(&mut [u8]) -> Result<usize, Stop> {
    move |buffer| {
        let count = data.len().min(buffer.len());
        buffer[..count].copy_from_slice(&data[..count]);
        data = &data[count..];
        Ok(count)
    }
}

/// An archive that begins far behind the front of a file, with nothing before
/// it.
pub(crate) struct FarBehind<'a> {
    pub(crate) front: u64,
    pub(crate) data: &'a [u8],
}

impl Bytes for FarBehind<'_> {
    fn size(&self) -> u64 {
        self.front + self.data.len() as u64
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        match at.checked_sub(self.front) {
            Some(at) => self.data.read_at(at, buffer),
            None => {
                let count = (self.front - at).min(buffer.len() as u64) as usize;
                buffer[..count].fill(0);
                Ok(count)
            }
        }
    }
}
