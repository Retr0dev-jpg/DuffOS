//! Long transfers: a chain of TRBs that describe one buffer together.

use super::{BcdVersion, Trb, completion};

/// The most that one TRB describes, and the boundary that its part of the buffer
/// must not cross (section 6.4.1).
const PART_BYTES: u64 = 64 * 1024;
/// The longest transfer there can be in one go.
pub const MAX_TRANSFER_BYTES: usize = 1024 * 1024;
/// The most TRBs such a transfer takes: one for each 64 KiB, and one more if the
/// buffer begins between two boundaries.
pub const MAX_CHAIN: usize = MAX_TRANSFER_BYTES / PART_BYTES as usize + 1;

/// A transfer to or from one buffer, and how it is divided among TRBs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chain {
    buffer: u64,
    length: u32,
    max_packet: u16,
}

impl Chain {
    /// A transfer of `length` bytes to or from the memory at `buffer`, on an
    /// endpoint with packets of up to `max_packet` bytes. `None` if it is too long,
    /// or if a packet would lie on both sides of a boundary: a buffer that begins
    /// at a multiple of the packet size has none of those.
    pub fn new(buffer: u64, length: usize, max_packet: u16) -> Option<Self> {
        if length > MAX_TRANSFER_BYTES {
            return None;
        }
        let chain = Self {
            buffer,
            length: length as u32,
            // Zero is what a device says that makes no sense.
            max_packet: max_packet.max(1),
        };
        let whole = |index| chain.end_of(index).is_multiple_of(chain.max_packet as u32);
        (0..chain.count() - 1).all(whole).then_some(chain)
    }

    /// How many TRBs it takes, one at least: a transfer of no bytes is one as
    /// well.
    pub fn count(&self) -> usize {
        let before = self.buffer % PART_BYTES;
        (before + self.length as u64).div_ceil(PART_BYTES).max(1) as usize
    }

    /// Where in the transfer the TRB with the number `index` ends.
    fn end_of(&self, index: usize) -> u32 {
        let before = self.buffer % PART_BYTES;
        ((index as u64 + 1) * PART_BYTES - before).min(self.length as u64) as u32
    }

    /// Where it begins.
    fn start_of(&self, index: usize) -> u32 {
        index.checked_sub(1).map_or(0, |before| self.end_of(before))
    }

    /// The TRBs, for a controller of this version.
    pub fn trbs(self, version: BcdVersion) -> impl ExactSizeIterator<Item = Trb> {
        (0..self.count()).map(move |index| {
            let (start, end) = (self.start_of(index), self.end_of(index));
            let trb = Trb::normal(self.buffer + start as u64, end - start);
            if index + 1 == self.count() {
                return trb;
            }
            // What is left is counted in packets, from behind this TRB (section
            // 4.11.2.4). Before the first edition it was counted in units of 1024
            // bytes, and this TRB was a part of it.
            trb.with_more_to_come(if version.is_before_1_0() {
                (self.length - start) >> 10
            } else {
                (self.length - end).div_ceil(self.max_packet as u32)
            })
        })
    }

    /// How many bytes were moved, if the transfer has ended in the TRB with the
    /// number `index` and that one has `residual` bytes left.
    pub fn moved(&self, index: usize, residual: u32) -> usize {
        let (start, end) = (self.start_of(index), self.end_of(index));
        (end.saturating_sub(residual)).max(start) as usize
    }

    /// How many bytes were moved, if the controller was told to stop and was in the
    /// TRB with the number `index` then. `code` and `length` are what its event says
    /// (section 4.6.9): what is left of that TRB, or all that was moved since the
    /// beginning of the transfer, or nothing that counts, because it had only just
    /// come to that TRB.
    pub fn moved_when_stopped(&self, index: usize, code: u8, length: u32) -> usize {
        match code {
            completion::STOPPED => self.moved(index, length),
            completion::STOPPED_SHORT_PACKET => length.min(self.length) as usize,
            _ => self.start_of(index) as usize,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: BcdVersion = BcdVersion(0x0110);
    const OLD: BcdVersion = BcdVersion(0x0096);
    const CHAINED: u32 = 1 << 4;
    const REPORTED: u32 = 1 << 5;

    /// The parts of a transfer: where each begins and how long it is.
    fn parts(chain: Chain) -> Vec<(u64, u32)> {
        chain.trbs(NEW).map(|trb| (trb.parameter, trb.status & 0x1_FFFF)).collect()
    }

    #[test]
    fn what_fits_into_one_is_one() {
        let chain = Chain::new(0x5040, 13, 512).unwrap();
        assert_eq!(chain.trbs(NEW).collect::<Vec<_>>(), [Trb::normal(0x5040, 13)]);
        assert_eq!((chain.moved(0, 0), chain.moved(0, 13), chain.moved(0, 5)), (13, 0, 8));
        // No bytes at all: an empty packet.
        assert_eq!(parts(Chain::new(0x5000, 0, 512).unwrap()), [(0x5000, 0)]);
        assert_eq!(parts(Chain::new(0x3_0000, 65536, 512).unwrap()), [(0x3_0000, 65536)]);
    }

    #[test]
    fn a_long_one_is_a_chain() {
        let chain = Chain::new(0x10_0000, MAX_TRANSFER_BYTES, 1024).unwrap();
        assert_eq!(chain.count(), 16);
        let trbs: Vec<Trb> = chain.trbs(NEW).collect();
        assert_eq!(trbs.len(), 16);
        for (index, trb) in trbs.iter().enumerate() {
            assert_eq!(trb.parameter, 0x10_0000 + index as u64 * 65536);
            assert_eq!(trb.status & 0x1_FFFF, 65536);
            // All but the last go on in the next, and only the last is reported.
            let is_last = index == 15;
            assert_eq!(trb.control & CHAINED == 0, is_last);
            assert_eq!(trb.control & REPORTED != 0, is_last);
            // At first more packets are left than can be said.
            let left = (15 - index as u32) * 64;
            assert_eq!(trb.status >> 17, left.min(31));
        }
        // An old controller is told the same in another way.
        let left: Vec<u32> = chain.trbs(OLD).map(|trb| trb.status >> 17).collect();
        assert_eq!(left[15], 0);
        assert!(left[..15].iter().all(|&left| left == 31));
        let short = Chain::new(0x1_F000, 8192, 512).unwrap();
        assert_eq!(short.trbs(OLD).map(|trb| trb.status >> 17).collect::<Vec<_>>(), [8, 0]);
        assert_eq!(short.trbs(NEW).map(|trb| trb.status >> 17).collect::<Vec<_>>(), [8, 0]);
        assert_eq!(short.moved(1, 4096), 4096);
        assert_eq!(short.moved(0, 4000), 96);
    }

    #[test]
    fn a_buffer_between_two_boundaries_takes_one_more() {
        let chain = Chain::new(0x10_8000, MAX_TRANSFER_BYTES, 1024).unwrap();
        assert_eq!(chain.count(), MAX_CHAIN);
        let parts = parts(chain);
        assert_eq!((parts[0], parts[1], parts[16]), ((0x10_8000, 0x8000), (0x11_0000, 65536), (0x20_0000, 0x8000)));
        // A boundary in the middle of a packet, one that does not matter, and too
        // much.
        assert_eq!(Chain::new(0x10_8100, 65536, 1024), None);
        assert!(Chain::new(0x10_8100, 1024, 1024).is_some());
        assert_eq!(Chain::new(0x10_0000, 65536 + 48, 48), None);
        assert_eq!(Chain::new(0x10_0000, MAX_TRANSFER_BYTES + 1, 1024), None);
        assert_eq!(Chain::new(0x10_0000, 10, 0).map(|chain| chain.count()), Some(1));
    }

    #[test]
    fn a_transfer_that_was_stopped_says_how_far_it_came() {
        let chain = Chain::new(0x10_0000, 3 * 65536, 512).unwrap();
        assert_eq!(chain.moved_when_stopped(1, completion::STOPPED, 65536 - 1024), 65536 + 1024);
        assert_eq!(chain.moved_when_stopped(0, completion::STOPPED, 65536), 0);
        assert_eq!(chain.moved_when_stopped(1, completion::STOPPED_LENGTH_INVALID, 77), 65536);
        assert_eq!(chain.moved_when_stopped(1, completion::STOPPED_SHORT_PACKET, 70_000), 70_000);
        // More than there was cannot be.
        assert_eq!(chain.moved_when_stopped(2, completion::STOPPED_SHORT_PACKET, u32::MAX), 3 * 65536);
        assert_eq!(chain.moved_when_stopped(2, completion::STOPPED, u32::MAX), 2 * 65536);
    }

    #[test]
    fn the_parts_are_the_whole() {
        for buffer in [0u64, 512, 0x3000, 0xFE00, 0x1_0000, 0x7_F000] {
            for length in [1usize, 511, 512, 4096, 65535, 65536, 65537, 200_000, MAX_TRANSFER_BYTES] {
                let chain = Chain::new(buffer, length, 512).unwrap();
                let mut at = buffer;
                for (index, (start, bytes)) in parts(chain).into_iter().enumerate() {
                    assert_eq!(start, at);
                    assert!(bytes > 0 && start / PART_BYTES == (start + bytes as u64 - 1) / PART_BYTES);
                    // It ends in this one, with all of it, a part, or nothing.
                    let before = (start - buffer) as usize;
                    assert_eq!(chain.moved(index, 0), before + bytes as usize);
                    assert_eq!(chain.moved(index, 1), before + bytes as usize - 1);
                    assert_eq!(chain.moved(index, bytes), before);
                    // A controller that says more is left than there was.
                    assert_eq!(chain.moved(index, bytes + 9), before);
                    at += bytes as u64;
                }
                assert_eq!(at, buffer + length as u64);
            }
        }
    }
}
